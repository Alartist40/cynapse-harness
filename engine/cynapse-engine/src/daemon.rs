//! Managed llama-server child daemon lifecycle.
//!
//! Supervises an in-process child process running `llama-server` on `127.0.0.1:38265`.
//! Automatically locates `llama-server` binary, tunes hardware flags (`--parallel 2`,
//! `--flash-attn auto`, `--cache-type-k q8_0`, `-ngl -1`), monitors health probes,
//! and ensures clean process termination on drop.

use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};
use anyhow::{bail, Result};

pub const DEFAULT_DAEMON_PORT: u16 = 38265;

static ACTIVE_DAEMON: std::sync::OnceLock<std::sync::Mutex<Option<LlamaServerDaemon>>> = std::sync::OnceLock::new();
static ACTIVE_MODEL_PATH: std::sync::OnceLock<std::sync::Mutex<Option<PathBuf>>> = std::sync::OnceLock::new();
static SPAWN_COOLDOWN: std::sync::OnceLock<std::sync::Mutex<(usize, Option<Instant>)>> = std::sync::OnceLock::new();

fn search_dirs(subdirs: &[&str]) -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Ok(cwd) = std::env::current_dir() {
        for s in subdirs {
            dirs.push(cwd.join(s));
        }
    }
    if let Ok(home) = std::env::var("HOME") {
        let base = PathBuf::from(home).join(".cynapse");
        for s in subdirs {
            dirs.push(base.join(s));
        }
    }
    dirs.push(PathBuf::from("/usr/local/lib/ollama"));
    dirs.push(PathBuf::from("/usr/local/lib/ollama/vulkan"));
    dirs.push(PathBuf::from("/usr/local/lib"));
    dirs.push(PathBuf::from("/usr/local/bin"));
    dirs.push(PathBuf::from("/usr/bin"));
    dirs.push(PathBuf::from("/opt/homebrew/bin"));
    dirs
}

/// On heterogeneous ARM big.LITTLE CPUs (e.g. Cortex-A720 + A520), returns indices of
/// performance cores (>= 85% of peak frequency) so inference threads avoid slow little cores.
fn fast_cpu_cores() -> Option<Vec<usize>> {
    #[cfg(target_os = "linux")]
    {
        let freqs: Vec<(usize, u64)> = (0..128)
            .filter_map(|cpu| {
                std::fs::read_to_string(format!("/sys/devices/system/cpu/cpu{cpu}/cpufreq/cpuinfo_max_freq"))
                    .ok()?
                    .trim()
                    .parse::<u64>()
                    .ok()
                    .map(|f| (cpu, f))
            })
            .collect();
        let max_f = freqs.iter().map(|&(_, f)| f).max().unwrap_or(0);
        let min_f = freqs.iter().map(|&(_, f)| f).min().unwrap_or(0);
        if freqs.len() >= 4 && max_f > 0 && min_f * 100 < max_f * 85 {
            let fast: Vec<usize> = freqs.into_iter().filter(|&(_, f)| f * 100 >= max_f * 85).map(|(c, _)| c).collect();
            if fast.len() >= 2 {
                return Some(fast);
            }
        }
    }
    None
}

/// Discovers the highest-tier ARM64 CPU ggml backend (`armv9.2_2` > `armv8.6_2` > `armv8.2_2`).
fn find_arm_cpu_backend() -> Option<PathBuf> {
    let names = [
        "libggml-cpu-armv9.2_2.so",
        "libggml-cpu-armv9.2_1.so",
        "libggml-cpu-armv8.6_2.so",
        "libggml-cpu-armv8.2_2.so",
    ];
    for dir in search_dirs(&["bin", "lib"]) {
        if let Some(p) = names.iter().map(|n| dir.join(n)).find(|p| p.is_file()) {
            return Some(p);
        }
    }
    None
}

/// Auto-detected GGUF model architecture profile for optimal hardware dispatch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModelProfile {
    /// Ternary / 1.58-bit (`PTQ1_0`, `I2_S`, `Bonsai`, `BitNet`): CPU-optimal, sealed disk prefix resume.
    TernaryCpu,
    /// Mixture-of-Experts (`_exps.` or `expert_count > 1`): GPU attention + `--cpu-moe` when VRAM/RAM tight.
    MoE,
    /// Small dense model (`<= 2.5 GiB`, e.g., `Ecliptic-1B/2B`): fast `q8_0` KV + speculative drafting.
    TinyDense,
    /// Standard dense model (`> 2.5 GiB`).
    StandardDense,
}

/// Inspect GGUF header metadata and filename to select the optimal execution profile automatically.
pub fn detect_model_profile(model_path: &Path) -> ModelProfile {
    let lower = model_path.file_name().and_then(|n| n.to_str()).unwrap_or("").to_lowercase();
    let size_mb = std::fs::metadata(model_path).map(|m| m.len() / (1024 * 1024)).unwrap_or(0);
    if lower.contains("bonsai") || lower.contains("ternary") || lower.contains("ptq1") || lower.contains("bitnet") || lower.contains("i2_s") {
        return ModelProfile::TernaryCpu;
    }
    if let Ok(g) = leafcutter::model::gguf::GGUFile::open(model_path) {
        let is_moe = g.tensors.iter().any(|t| t.name.contains("_exps."))
            || g.metadata.iter().any(|(k, v)| {
                k.ends_with(".expert_count")
                    && matches!(v, leafcutter::model::gguf::GGUFValue::U32(n) if *n > 1)
            });
        if is_moe {
            return ModelProfile::MoE;
        }
        // Check for ternary/1-bit quantization file types (IQ1_S / IQ1_M / TQ1_0 / TQ2_0 / I2_S)
        let is_ternary = g.tensors.iter().any(|t| matches!(t.typ, 19 | 29 | 34 | 35 | 36));
        if is_ternary {
            return ModelProfile::TernaryCpu;
        }
    }
    if size_mb > 0 && size_mb <= 2560 {
        ModelProfile::TinyDense
    } else if lower.contains("-moe") || lower.contains("_moe") || lower.contains("-a3b") {
        ModelProfile::MoE
    } else if size_mb == 0 && (lower.contains("-1b") || lower.contains("-2b") || lower.contains("-3b") || lower.contains("0.5b")) {
        ModelProfile::TinyDense
    } else {
        ModelProfile::StandardDense
    }
}

/// Verify draft model shares tokenizer family and vocab size with target GGUF.
fn is_draft_compatible(target: &Path, draft: &Path) -> bool {
    use leafcutter::model::gguf::{GGUFile, GGUFValue};
    let Ok(t_gguf) = GGUFile::open(target) else { return false; };
    let Ok(d_gguf) = GGUFile::open(draft) else { return false; };
    let tok_kind = |g: &GGUFile| match g.metadata.get("tokenizer.ggml.model") {
        Some(GGUFValue::String(s)) => Some(s.clone()),
        _ => None,
    };
    let vocab_len = |g: &GGUFile| match g.metadata.get("tokenizer.ggml.tokens") {
        Some(GGUFValue::Array(a)) => Some(a.len()),
        _ => None,
    };
    let (tk_t, tk_d) = (tok_kind(&t_gguf), tok_kind(&d_gguf));
    let (vl_t, vl_d) = (vocab_len(&t_gguf), vocab_len(&d_gguf));
    tk_t.is_some() && tk_t == tk_d && vl_t.is_some() && vl_t == vl_d
}

pub struct LlamaServerDaemon {
    child: Option<Child>,
    pub port: u16,
    pub model_path: PathBuf,
}

impl LlamaServerDaemon {
    /// Discovers `llama-server` executable in local workspace bin/, system PATH, or fallback locations.
    pub fn find_binary() -> Option<PathBuf> {
        for dir in search_dirs(&["bin"]) {
            let p = dir.join("llama-server");
            if p.is_file() {
                return Some(p);
            }
        }
        std::env::var("PATH").ok().and_then(|path_env| {
            std::env::split_paths(&path_env).map(|d| d.join("llama-server")).find(|p| p.is_file())
        })
    }

    /// Discovers `libggml-vulkan.so` for GPU offloading via `GGML_BACKEND_PATH`.
    pub fn find_vulkan_backend() -> Option<PathBuf> {
        search_dirs(&["lib", "bin"])
            .into_iter()
            .map(|d| d.join("libggml-vulkan.so"))
            .find(|p| p.is_file())
    }

    /// Checks if a daemon is actively ready (HTTP /health returns 200 OK, not 503 Loading).
    pub fn is_healthy(port: u16) -> bool {
        use std::io::{Read, Write};
        let addr_str = format!("127.0.0.1:{}", port);
        let Ok(addr) = addr_str.parse() else { return false; };
        let Ok(mut stream) = TcpStream::connect_timeout(&addr, Duration::from_millis(250)) else {
            return false;
        };
        let _ = stream.set_read_timeout(Some(Duration::from_millis(250)));
        let _ = stream.set_write_timeout(Some(Duration::from_millis(250)));
        if stream.write_all(b"GET /health HTTP/1.0\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n").is_err() {
            return false;
        }
        let mut buf = [0u8; 64];
        match stream.read(&mut buf) {
            Ok(n) if n > 0 => {
                let head = String::from_utf8_lossy(&buf[..n]);
                head.starts_with("HTTP/1.1 200") || head.starts_with("HTTP/1.0 200")
            }
            _ => false,
        }
    }

    /// Spawns a supervised `llama-server` child process.
    pub fn spawn(model_path: &Path, port: u16) -> Result<Self> {
        let bin = match Self::find_binary() {
            Some(b) => b,
            None => bail!("`llama-server` binary not found in ~/.cynapse/bin/ or PATH"),
        };

        if !model_path.exists() {
            bail!("Model file not found: {}", model_path.display());
        }

        let log_dir = if let Ok(home) = std::env::var("HOME") {
            PathBuf::from(home).join(".cynapse").join("logs")
        } else {
            PathBuf::from("./logs")
        };
        let _ = std::fs::create_dir_all(&log_dir);
        let log_path = log_dir.join("llama-server.log");
        let (out_stdio, err_stdio) = if let Ok(f) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&log_path)
        {
            let err_f = f.try_clone().map(Stdio::from).unwrap_or_else(|_| Stdio::null());
            (Stdio::from(f), err_f)
        } else {
            (Stdio::null(), Stdio::null())
        };

        let avail_mb = crate::available_ram_mb();
        let model_mb = std::fs::metadata(model_path).map(|m| m.len() / (1024 * 1024)).unwrap_or(0);
        let vulkan_backend = Self::find_vulkan_backend();
        let arm_cpu_backend = find_arm_cpu_backend();
        let fast_cores = fast_cpu_cores();
        let profile = detect_model_profile(model_path);
        let dedicated_vram = crate::detect_vram_free_mb().unwrap_or(0);
        let uma_safe_mb = leafcutter::detect::uma_vulkan_safe_budget_mb(
            leafcutter::detect::probe_hardware().ram_total_mb,
            avail_mb,
            dedicated_vram,
        );
        let moe_cpu_split = vulkan_backend.is_some() && profile == ModelProfile::MoE && model_mb > uma_safe_mb;
        let ngl = if let Some(custom_ngl) = crate::gpu_layers() {
            custom_ngl.to_string()
        } else if profile == ModelProfile::TernaryCpu {
            // Ternary / PTQ1_0 models (e.g. Bonsai-27B) run fastest on dedicated CPU kernels without GPU offload.
            "0".to_string()
        } else if vulkan_backend.is_some() && (model_mb <= uma_safe_mb || moe_cpu_split) {
            // Offload full dense models only within Magnitude UMA safe heap ceiling, or attention+routers on MoE with `--cpu-moe`.
            "99".to_string()
        } else {
            "0".to_string()
        };
        let bpw = if profile == ModelProfile::TernaryCpu { 2.0 } else { 4.5 };
        let is_uma_low = dedicated_vram == 0 && avail_mb < 9000;
        let threads = if std::env::var("CYNAPSE_THREADS").is_ok() {
            crate::physical_core_count().to_string()
        } else if let Some(ref cores) = fast_cores {
            leafcutter::detect::select_decode_threads(cores.len(), bpw, is_uma_low).to_string()
        } else {
            leafcutter::detect::select_decode_threads(crate::physical_core_count(), bpw, is_uma_low).to_string()
        };
        let ctx_val = crate::engine_ctx_size();
        let ctx_size = ctx_val.to_string();

        let kv_dir = if let Ok(home) = std::env::var("HOME") {
            PathBuf::from(home).join(".cynapse").join("kv_snapshots")
        } else {
            PathBuf::from("./data/kv_snapshots")
        };
        let _ = std::fs::create_dir_all(&kv_dir);

        let mut cmd = if let Some(ref cores) = fast_cores {
            let csv: Vec<String> = cores.iter().map(|c| c.to_string()).collect();
            let mut c = Command::new("taskset");
            c.arg("-c").arg(csv.join(",")).arg(&bin);
            c
        } else {
            Command::new(&bin)
        };
        cmd.arg("-m")
            .arg(model_path)
            .arg("--port")
            .arg(port.to_string())
            .arg("--host")
            .arg("127.0.0.1")
            .arg("-ngl")
            .arg(&ngl)
            .arg("-t")
            .arg(&threads)
            .arg("-tb")
            .arg(&threads)
            .arg("-b")
            .arg("512")
            .arg("-ub")
            .arg("256")
            .arg("--flash-attn")
            .arg("auto")
            .arg("--cache-type-k")
            .arg("q8_0")
            .arg("--cache-type-v")
            .arg("q8_0")
            .arg("--parallel")
            .arg("1")
            .arg("--ctx-size")
            .arg(&ctx_size)
            .arg("--no-webui")
            .arg("--jinja")
            .stdout(out_stdio)
            .stderr(err_stdio);
        if moe_cpu_split {
            cmd.arg("--cpu-moe");
        }
        if profile == ModelProfile::TernaryCpu || ctx_val >= 8192 || std::env::var("CYNAPSE_KV_DISK").as_deref() == Ok("1") {
            cmd.arg("--slot-save-path").arg(&kv_dir);
        }
        if let Ok(cvec) = std::env::var("CYNAPSE_CONTROL_VECTOR") {
            let cvec_path = PathBuf::from(&cvec);
            if cvec_path.is_file() {
                cmd.arg("--control-vector").arg(cvec_path);
            }
        }

        // Set LD_LIBRARY_PATH to ensure Cynapse libraries and acceleration backends resolve
        let mut ld_dirs = Vec::new();
        if let Ok(cwd) = std::env::current_dir() {
            ld_dirs.push(cwd.join("lib").to_string_lossy().to_string());
        }
        ld_dirs.push("./lib".to_string());
        if let Ok(home) = std::env::var("HOME") {
            ld_dirs.push(format!("{}/.cynapse/lib", home));
            ld_dirs.push(format!("{}/.cynapse/bin", home));
        }
        if let Ok(existing_ld) = std::env::var("LD_LIBRARY_PATH") {
            if !existing_ld.is_empty() {
                ld_dirs.push(existing_ld);
            }
        }
        cmd.env("LD_LIBRARY_PATH", ld_dirs.join(":"));
        if ngl != "0" {
            if let Some(ref vk_path) = vulkan_backend {
                cmd.env("GGML_BACKEND_PATH", vk_path);
            } else if let Some(ref cpu_path) = arm_cpu_backend {
                cmd.env("GGML_BACKEND_PATH", cpu_path);
            }
        } else if let Some(ref cpu_path) = arm_cpu_backend {
            cmd.env("GGML_BACKEND_PATH", cpu_path);
        }

        // Check for speculative decoding draft model with matching tokenizer & vocab size
        let mut draft_found = false;
        if let Some(parent) = model_path.parent() {
            if let Ok(entries) = std::fs::read_dir(parent) {
                for entry in entries.flatten() {
                    let p = entry.path();
                    let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("").to_lowercase();
                    let draft_size = std::fs::metadata(&p).map(|m| m.len()).unwrap_or(u64::MAX);
                    let target_size = std::fs::metadata(model_path).map(|m| m.len()).unwrap_or(0);
                    if (name.contains("needle") || name.contains("draft") || name.contains("qwen2.5-0.5b") || name.contains("ecliptic-1b") || name.contains("minicpm5-1b"))
                        && name.ends_with(".gguf")
                        && !name.ends_with(".cvec.gguf")
                        && p != model_path
                        && draft_size * 2 <= target_size
                        && is_draft_compatible(model_path, &p)
                    {
                        cmd.arg("--spec-draft-model").arg(&p);
                        cmd.arg("--spec-draft-n-max").arg("4");
                        draft_found = true;
                        break;
                    }
                }
            }
        }
        if !draft_found && std::env::var("CYNAPSE_SPEC_NGRAM").as_deref() != Ok("0") {
            // Strata-style prompt-lookup speculative drafting when no draft GGUF is paired (wins on RAG/code edits).
            cmd.arg("--spec-type").arg("ngram-simple");
        }

        let child = cmd.spawn()?;

        let mut daemon = Self {
            child: Some(child),
            port,
            model_path: model_path.to_path_buf(),
        };

        // Poll HTTP /health == 200 OK for up to 30 seconds (9B GGUF takes ~10-20s to load)
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(30) {
            if let Some(ref mut c) = daemon.child {
                if let Ok(Some(status)) = c.try_wait() {
                    bail!("`llama-server` exited prematurely with status {}. Check logs at {}", status, log_path.display());
                }
            }
            if Self::is_healthy(port) {
                return Ok(daemon);
            }
            std::thread::sleep(Duration::from_millis(250));
        }

        daemon.shutdown();
        bail!("`llama-server` did not become healthy within 30 seconds. Check logs at {}", log_path.display());
    }

    /// Returns the disk size in bytes of the model currently loaded by `LlamaServerDaemon` (0 if none).
    pub fn active_model_bytes() -> u64 {
        let Some(lock) = ACTIVE_MODEL_PATH.get() else { return 0; };
        let Ok(guard) = lock.lock() else { return 0; };
        guard
            .as_deref()
            .and_then(|p| std::fs::metadata(p).ok().map(|m| m.len()))
            .unwrap_or(0)
    }

    /// Stops any active `LlamaServerDaemon` and reclaims its RAM immediately.
    pub fn stop_active(port: u16) {
        if let Some(mutex) = ACTIVE_DAEMON.get() {
            if let Ok(mut guard) = mutex.lock() {
                if let Some(mut old) = guard.take() {
                    old.shutdown();
                }
            }
        }
        if let Some(model_lock) = ACTIVE_MODEL_PATH.get() {
            if let Ok(mut ml) = model_lock.lock() {
                *ml = None;
            }
        }
        if Self::is_healthy(port) {
            let _ = Command::new("pkill")
                .args(["-f", &format!("llama-server.*--port {}", port)])
                .status();
            std::thread::sleep(Duration::from_millis(250));
        }
    }

    /// Singleton daemon spawner: checks health, respects failure cooldown, and spawns if binary and model exist.
    pub fn get_or_spawn_daemon(model_path: &Path, port: u16) -> bool {
        let model_lock = ACTIVE_MODEL_PATH.get_or_init(|| std::sync::Mutex::new(None));
        let same_model = model_lock
            .lock()
            .map(|g| g.as_deref() == Some(model_path))
            .unwrap_or(false);

        if same_model && Self::is_healthy(port) {
            return true;
        }

        let cd_lock = SPAWN_COOLDOWN.get_or_init(|| std::sync::Mutex::new((0, None)));
        if same_model {
            if let Ok(cd) = cd_lock.lock() {
                if let Some(until) = cd.1 {
                    if Instant::now() < until {
                        return false;
                    }
                }
            }
        }

        let mutex = ACTIVE_DAEMON.get_or_init(|| std::sync::Mutex::new(None));
        let mut guard = match mutex.lock() {
            Ok(g) => g,
            Err(_) => return false,
        };

        // If switching models or an orphan llama-server is holding RAM on this port, offload it first!
        if !same_model {
            if let Some(mut old) = guard.take() {
                old.shutdown();
            }
            if let Ok(mut ml) = model_lock.lock() {
                *ml = None;
            }
            if Self::is_healthy(port) {
                let _ = Command::new("pkill")
                    .args(["-f", &format!("llama-server.*--port {}", port)])
                    .status();
                std::thread::sleep(Duration::from_millis(350));
            }
        } else if Self::is_healthy(port) {
            return true;
        }

        match Self::spawn(model_path, port) {
            Ok(d) => {
                if let Ok(mut cd) = cd_lock.lock() {
                    *cd = (0, None);
                }
                if let Ok(mut ml) = model_lock.lock() {
                    *ml = Some(model_path.to_path_buf());
                }
                *guard = Some(d);
                true
            }
            Err(_) => {
                if let Ok(mut cd) = cd_lock.lock() {
                    cd.0 += 1;
                    let backoff_secs = match cd.0 {
                        1 => 30,
                        2 => 60,
                        _ => 300,
                    };
                    cd.1 = Some(Instant::now() + Duration::from_secs(backoff_secs));
                }
                false
            }
        }
    }

    /// Graceful shutdown of the child process.
    pub fn shutdown(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

impl Drop for LlamaServerDaemon {
    fn drop(&mut self) {
        self.shutdown();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_daemon_health_check_offline() {
        // High random unassigned port should report not healthy
        assert!(!LlamaServerDaemon::is_healthy(59991));
        assert_eq!(detect_model_profile(Path::new("/nonexistent/model.gguf")), ModelProfile::StandardDense);
    }

    #[test]
    fn test_detect_model_profile_families() {
        assert_eq!(detect_model_profile(Path::new("/models/Ternary-Bonsai-2-27B.gguf")), ModelProfile::TernaryCpu);
        assert_eq!(detect_model_profile(Path::new("/models/Qwen3-30B-A3B-MoE.gguf")), ModelProfile::MoE);
        assert_eq!(detect_model_profile(Path::new("/models/Ecliptic-2B-Q4_K_M.gguf")), ModelProfile::TinyDense);
        assert_eq!(detect_model_profile(Path::new("/models/Qwen2.5-14B-Q4_K_M.gguf")), ModelProfile::StandardDense);
    }
}
