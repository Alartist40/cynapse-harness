use std::fs;
use std::path::Path;
use std::time::{Duration, Instant};
use anyhow::{Context, Result};
use futures_util::StreamExt;
use serde::{Deserialize, Serialize};

pub mod daemon;
pub mod slots;
pub mod speculative;
pub use leafcutter::neuron_surgery;

/// Dynamic headroom reserve calculation: scales based on model parameter/disk footprint.
pub fn compute_reserve_bytes(model_bytes: u64) -> u64 {
    let model_gb = model_bytes as f64 / (1024.0 * 1024.0 * 1024.0);
    if model_gb <= 3.0 {
        512 * 1024 * 1024 // 512 MiB for small models (<= 3B)
    } else if model_gb <= 12.0 {
        1536 * 1024 * 1024 // 1.5 GiB for medium models (3B - 12B, e.g. 9B needs ~1.5 GB KV cache)
    } else if model_gb <= 20.0 {
        3072 * 1024 * 1024 // 3.0 GiB for 13B-20B models
    } else {
        8192 * 1024 * 1024 // 8.0 GiB for 35B+ models (KV cache + large activations)
    }
}

pub const DEFAULT_RESERVE_BYTES: u64 = 1536 * 1024 * 1024;

/// Shared prompt context size for every backend (llama-server `--ctx-size`,
/// Ollama `num_ctx`, native engine max tokens). Must stay in sync with the
/// memory context budget: `memory::context::DEFAULT_MAX_TOKENS` is sized to
/// ~36% of this value so assembled prompts cannot overflow the engine.
pub const ENGINE_CTX_SIZE: usize = 4096;

static ENGINE_CTX: OnceLock<usize> = OnceLock::new();

/// Install the process-wide context size from cynapse.toml `[engine] ctx_size`
/// (called once at startup from the TUI session config load).
pub fn set_engine_ctx_size(n: usize) {
    if n >= 2048 {
        let _ = ENGINE_CTX.set(n);
    }
}

static GPU_LAYERS: OnceLock<usize> = OnceLock::new();

/// Explicit GPU layer offload override from cynapse.toml or CLI `--gpu-layers`.
pub fn set_gpu_layers(n: usize) {
    let _ = GPU_LAYERS.set(n);
}

/// Explicit GPU layer offload count if configured.
pub fn gpu_layers() -> Option<usize> {
    GPU_LAYERS.get().copied()
}

/// Effective context size: cynapse.toml value if set, else `ENGINE_CTX_SIZE`.
/// Drives llama-server `--ctx-size`, Ollama `num_ctx`, and overflow reporting.
pub fn engine_ctx_size() -> usize {
    ENGINE_CTX.get().copied().unwrap_or(ENGINE_CTX_SIZE)
}

/// Physical CPU core count clamped between 2 and 8 to eliminate SMT thread contention.
pub fn physical_core_count() -> usize {
    std::env::var("CYNAPSE_THREADS")
        .ok()
        .and_then(|v| v.parse().ok())
        .or_else(|| {
            std::thread::available_parallelism()
                .ok()
                .map(|p| {
                    let total = p.get();
                    let phys = if total > 4 { total / 2 } else { total };
                    phys.clamp(2, 8)
                })
        })
        .unwrap_or(4)
}

/// Shared sampling defaults, applied to every provider payload from ONE
/// config so Ollama options and llama-server payloads cannot drift apart.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SamplingParams {
    pub temperature: f32,
    pub top_p: f32,
    pub top_k: usize,
    pub repeat_penalty: f32,
    pub repeat_last_n: usize,
}

impl Default for SamplingParams {
    fn default() -> Self {
        Self {
            temperature: 0.7,
            top_p: 0.9,
            top_k: 40,
            repeat_penalty: 1.05,
            repeat_last_n: 256,
        }
    }
}

static SAMPLING: OnceLock<StdMutex<SamplingParams>> = OnceLock::new();

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReasoningEffort {
    Auto,
    None,
    Low,
    Medium,
    High,
}

impl ReasoningEffort {
    pub fn budget(self) -> Option<i32> {
        match self {
            Self::Auto => None,
            Self::None => Some(0),
            Self::Low => Some(96),
            Self::Medium => Some(256),
            Self::High => Some(1024),
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::None => "none (0 thinking tokens)",
            Self::Low => "low (96 thinking tokens)",
            Self::Medium => "medium (256 thinking tokens)",
            Self::High => "high (1024 thinking tokens)",
        }
    }
}

static REASONING_EFFORT: OnceLock<StdMutex<ReasoningEffort>> = OnceLock::new();

pub fn reasoning_effort() -> ReasoningEffort {
    REASONING_EFFORT
        .get_or_init(|| StdMutex::new(ReasoningEffort::Auto))
        .lock()
        .map(|g| *g)
        .unwrap_or(ReasoningEffort::Auto)
}

pub fn set_reasoning_effort(effort: ReasoningEffort) {
    let lock = REASONING_EFFORT.get_or_init(|| StdMutex::new(ReasoningEffort::Auto));
    if let Ok(mut g) = lock.lock() {
        *g = effort;
    }
}

/// Process-wide sampling config (set once from cynapse.toml at startup).
pub fn sampling() -> SamplingParams {
    let lock = SAMPLING.get_or_init(|| StdMutex::new(SamplingParams::default()));
    lock.lock().map(|g| *g).unwrap_or_default()
}

/// Install sampling config from cynapse.toml (called once at startup).
pub fn set_sampling(params: SamplingParams) {
    let lock = SAMPLING.get_or_init(|| StdMutex::new(SamplingParams::default()));
    if let Ok(mut g) = lock.lock() {
        *g = params;
    }
    // Keep the native engine's sampler default top-k in sync.
    leafcutter::inference::sampler::set_default_top_k(params.top_k);
}

static MODEL_SEARCH_DIRS: OnceLock<StdMutex<Vec<std::path::PathBuf>>> = OnceLock::new();

/// Register extra GGUF search directories from `[engine] model_search_paths`.
pub fn set_model_search_dirs(dirs: Vec<std::path::PathBuf>) {
    let lock = MODEL_SEARCH_DIRS.get_or_init(|| StdMutex::new(Vec::new()));
    if let Ok(mut g) = lock.lock() {
        *g = dirs;
    }
}

fn extra_model_search_dirs() -> Vec<std::path::PathBuf> {
    let lock = MODEL_SEARCH_DIRS.get_or_init(|| StdMutex::new(Vec::new()));
    lock.lock().map(|g| g.clone()).unwrap_or_default()
}

/// Append a line to ~/.cynapse/logs/engine.log (safe under a fullscreen TUI,
/// unlike eprintln which corrupts the alternate screen).
pub fn engine_log(msg: &str) {
    let path = if let Ok(home) = std::env::var("HOME") {
        let dir = std::path::PathBuf::from(&home).join(".cynapse").join("logs");
        let _ = std::fs::create_dir_all(&dir);
        dir.join("engine.log")
    } else {
        std::path::PathBuf::from("engine.log")
    };
    use std::io::Write;
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        let _ = writeln!(f, "[{}] {}", chrono_like_now(), msg);
    }
}

fn chrono_like_now() -> String {
    // RFC3339-ish timestamp without pulling a date crate.
    let d = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default();
    format!("{}s", d.as_secs())
}

/// Free VRAM in MiB via nvidia-smi, if an NVIDIA GPU with a working driver
/// is present. `None` = no information (do not guess).
pub fn detect_vram_free_mb() -> Option<u64> {
    let out = std::process::Command::new("nvidia-smi")
        .args([
            "--query-gpu=memory.free",
            "--format=csv,noheader,nounits",
        ])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout);
    text.lines()
        .find_map(|l| l.trim().parse::<u64>().ok())
}

/// True when an engine error means "prompt exceeds context" rather than a
/// transient provider failure. Context overflows must NOT fall through to the
/// next provider — every backend would receive the same oversized prompt.
pub fn is_context_overflow(err_msg: &str) -> bool {
    let m = err_msg.to_lowercase();
    let has_400 = m.contains("400") || m.contains("bad request");
    let overflow_words = [
        "too long",
        "context length",
        "maximum context",
        "n_ctx",
        "context window",
        "prompt is too long",
        "exceeds",
        "kv cache is full",
    ];
    has_400 && overflow_words.iter().any(|w| m.contains(w))
        || m.contains("prompt is too long")
        || m.contains("context length exceeds")
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum GpuAccelerator {
    None,
    Vulkan,
    Metal,
    Cuda,
    NvidiaBlackwell,
}

/// Hardware-detect the strongest available GPU backend for Leafcutter Tier 4 GPU dispatch.
pub fn detect_gpu_accelerator() -> GpuAccelerator {
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    {
        return GpuAccelerator::Metal;
    }
    if let Ok(out) = std::process::Command::new("nvidia-smi")
        .args(["--query-gpu=compute_cap", "--format=csv,noheader"])
        .output()
    {
        if out.status.success() {
            let cap = String::from_utf8_lossy(&out.stdout);
            let first = cap.lines().next().unwrap_or("").trim();
            if first.starts_with("12.") {
                return GpuAccelerator::NvidiaBlackwell;
            } else if !first.is_empty() {
                return GpuAccelerator::Cuda;
            }
        }
    }
    if daemon::LlamaServerDaemon::find_vulkan_backend().is_some() {
        return GpuAccelerator::Vulkan;
    }
    GpuAccelerator::None
}

/// Probe optional external Magnitude OpenAI-compatible server (`CYNAPSE_MAGNITUDE_URL` or `127.0.0.1:8000`).
pub fn detect_magnitude_endpoint() -> Option<String> {
    if let Ok(url) = std::env::var("CYNAPSE_MAGNITUDE_URL") {
        let trimmed = url.trim().to_string();
        if !trimmed.is_empty() {
            return Some(trimmed);
        }
    }
    use std::net::{SocketAddr, TcpStream};
    if let Ok(addr) = "127.0.0.1:8000".parse::<SocketAddr>() {
        if TcpStream::connect_timeout(&addr, Duration::from_millis(120)).is_ok() {
            return Some("http://127.0.0.1:8000/v1/chat/completions".to_string());
        }
    }
    None
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum EngineTier {
    Tier1Fast,
    Tier2LargeGguf,
    Tier3LargeSafetensor,
    Tier4Gpu,
}

impl EngineTier {
    pub fn label(self) -> &'static str {
        match self {
            EngineTier::Tier1Fast => "Leafcutter T1 Fast (CPU)",
            EngineTier::Tier2LargeGguf => "Leafcutter T2 Stream (GGUF)",
            EngineTier::Tier3LargeSafetensor => "Leafcutter T3 Stream (Safetensors)",
            EngineTier::Tier4Gpu => "Leafcutter T4 GPU (Vulkan/CUDA/Metal/Basalt/Magnitude)",
        }
    }

    pub fn short_label(self) -> &'static str {
        match self {
            EngineTier::Tier1Fast => "Leafcutter T1",
            EngineTier::Tier2LargeGguf => "Leafcutter T2",
            EngineTier::Tier3LargeSafetensor => "Leafcutter T3",
            EngineTier::Tier4Gpu => "Leafcutter T4 GPU",
        }
    }
}

/// Provider backend kind for multi-provider resilience and fallback.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ProviderKind {
    LlamaServer,
    Ollama,
    NativeLeafcutter,
}

impl ProviderKind {
    pub fn label(&self) -> &'static str {
        match self {
            ProviderKind::LlamaServer => "llama-server",
            ProviderKind::Ollama => "Ollama",
            ProviderKind::NativeLeafcutter => "Native Leafcutter",
        }
    }

    pub fn name(&self) -> &'static str {
        self.label()
    }
}

/// Dynamic Provider Fallback Chain with escalating cooldown and lazy probe recovery.
#[derive(Debug, Clone)]
pub struct ProviderFallbackChain {
    pub primary: ProviderKind,
    pub fallbacks: Vec<ProviderKind>,
    pub consecutive_failures: usize,
    pub active_override: Option<ProviderKind>,
    pub override_until: Option<Instant>,
    pub last_failure_reason: Option<String>,
}

impl Default for ProviderFallbackChain {
    fn default() -> Self {
        Self::new(
            ProviderKind::LlamaServer,
            vec![ProviderKind::NativeLeafcutter],
        )
    }
}

impl ProviderFallbackChain {
    pub fn new(primary: ProviderKind, fallbacks: Vec<ProviderKind>) -> Self {
        Self {
            primary,
            fallbacks,
            consecutive_failures: 0,
            active_override: None,
            override_until: None,
            last_failure_reason: None,
        }
    }

    /// Resolves the provider to use for the active turn.
    /// Returns (ProviderKind, is_probe).
    pub fn resolve_provider(&self) -> (ProviderKind, bool) {
        if let Some(override_provider) = self.active_override {
            if let Some(until) = self.override_until {
                if Instant::now() < until {
                    return (override_provider, false);
                } else {
                    // Cooldown elapsed -> lazy probe of primary provider
                    return (self.primary, true);
                }
            }
            return (override_provider, false);
        }
        (self.primary, false)
    }

    /// Records a successful turn, resetting failure counters and clearing active overrides.
    pub fn record_success(&mut self, _provider: ProviderKind) {
        self.consecutive_failures = 0;
        self.active_override = None;
        self.override_until = None;
        self.last_failure_reason = None;
    }

    /// Records a provider failure, escalating cooldown (30s -> 60s -> 300s) and setting sticky fallback.
    pub fn record_failure(&mut self, failed_provider: ProviderKind, reason: &str) {
        self.consecutive_failures += 1;
        self.last_failure_reason = Some(reason.to_string());

        let cooldown_secs = match self.consecutive_failures {
            1 => 30,
            2 => 60,
            _ => 300,
        };

        // Pick next fallback provider
        let next_fallback = self.fallbacks
            .iter()
            .find(|&&p| p != failed_provider)
            .copied()
            .unwrap_or(self.primary);

        self.active_override = Some(next_fallback);
        self.override_until = Some(Instant::now() + Duration::from_secs(cooldown_secs));
    }
}

pub fn shared_fallback_chain() -> &'static std::sync::Mutex<ProviderFallbackChain> {
    static CHAIN: std::sync::OnceLock<std::sync::Mutex<ProviderFallbackChain>> = std::sync::OnceLock::new();
    CHAIN.get_or_init(|| std::sync::Mutex::new(ProviderFallbackChain::default()))
}

pub struct RouteDecision {
    pub tier: EngineTier,
    pub model_size_mb: f64,
    pub ram_available_mb: u64,
    pub ram_needed_mb: f64,
    pub is_safetensors: bool,
}

#[cfg(target_os = "linux")]
fn read_meminfo_kb(key: &str) -> Option<u64> {
    let text = fs::read_to_string("/proc/meminfo").ok()?;
    for line in text.lines() {
        if line.starts_with(key) {
            let kb = line.split_whitespace().nth(1)?;
            return kb.parse::<u64>().ok();
        }
    }
    None
}

/// macOS: total RAM in MiB via sysctl hw.memsize (no /proc on macOS).
#[cfg(target_os = "macos")]
fn mac_total_ram_mb() -> Option<u64> {
    let out = std::process::Command::new("sysctl").args(["-n", "hw.memsize"]).output().ok()?;
    let text = String::from_utf8_lossy(&out.stdout);
    text.trim().parse::<u64>().ok().map(|b| b / (1024 * 1024))
}

/// macOS: available RAM in MiB by parsing `vm_stat` (free + file + inactive).
#[cfg(target_os = "macos")]
fn mac_available_ram_mb() -> Option<u64> {
    let out = std::process::Command::new("vm_stat").output().ok()?;
    let text = String::from_utf8_lossy(&out.stdout);
    let page_size: u64 = text
        .lines()
        .find(|l| l.contains("page size of"))
        .and_then(|l| {
            l.split_whitespace()
                .find(|t| t.len() >= 3 && t.chars().all(|c| c.is_ascii_digit()))
                .and_then(|t| t.parse().ok())
        })
        .unwrap_or(4096);
    let mut free_kb: u64 = 0;
    for line in text.lines() {
        let count = |l: &str| -> u64 {
            l.split_whitespace()
                .nth(2)
                .and_then(|t| t.trim_end_matches('.').parse().ok())
                .unwrap_or(0)
        };
        if line.starts_with("Pages free")
            || line.starts_with("Pages file")
            || line.starts_with("Pages inactive")
            || line.starts_with("Pages speculative")
        {
            free_kb += count(line) * page_size / 1024;
        }
    }
    Some(free_kb / 1024)
}

pub fn available_ram_mb() -> u64 {
    #[cfg(target_os = "linux")]
    {
        if let Some(kb) = read_meminfo_kb("MemAvailable:") {
            return kb / 1024;
        }
    }
    #[cfg(target_os = "macos")]
    {
        if let Some(mb) = mac_available_ram_mb() {
            return mb;
        }
    }
    // Unknown platform — fall back to total RAM rather than a made-up number.
    total_ram_mb()
}

pub fn total_ram_mb() -> u64 {
    #[cfg(target_os = "linux")]
    {
        if let Some(kb) = read_meminfo_kb("MemTotal:") {
            return kb / 1024;
        }
    }
    #[cfg(target_os = "macos")]
    {
        if let Some(mb) = mac_total_ram_mb() {
            return mb;
        }
    }
    16384
}

/// Identifies dedicated or integrated GPU hardware, driver, and acceleration capabilities.
pub fn pin_rayon_to_fast_cores() {
    leafcutter::pin_rayon_to_fast_cores();
}

pub fn detect_gpu_info() -> String {
    // 1. Query lspci for VGA/3D display controllers
    if let Ok(output) = std::process::Command::new("lspci").output() {
        if output.status.success() {
            let stdout = String::from_utf8_lossy(&output.stdout);
            for line in stdout.lines() {
                let lower = line.to_lowercase();
                if lower.contains("vga compatible controller") || lower.contains("3d controller") || lower.contains("display controller") {
                    if let Some(idx) = line.find(':') {
                        let after_first = &line[idx + 1..];
                        let desc = if let Some(idx2) = after_first.find(':') {
                            after_first[idx2 + 1..].trim()
                        } else {
                            after_first.trim()
                        };
                        let clean = desc
                            .trim_start_matches("Advanced Micro Devices, Inc. [AMD/ATI] ")
                            .trim_start_matches("NVIDIA Corporation ")
                            .trim_start_matches("Intel Corporation ");

                        let vulkan_available = Path::new("/usr/bin/vulkaninfo").exists();
                        let vulkan_tag = if vulkan_available { " (Vulkan)" } else { "" };

                        if clean.contains("Cezanne") {
                            return format!("AMD Radeon Vega (Cezanne){}", vulkan_tag);
                        } else if clean.contains("Renoir") {
                            return format!("AMD Radeon Graphics{}", vulkan_tag);
                        } else if clean.contains("Radeon") {
                            let part = clean.split(" [").next().unwrap_or(clean);
                            return format!("AMD {}{}", part, vulkan_tag);
                        } else if clean.len() > 24 {
                            return format!("{}{}", &clean[..24], vulkan_tag);
                        } else {
                            return format!("{}{}", clean, vulkan_tag);
                        }
                    }
                }
            }
        }
    }

    // 2. Sysfs DRM card scanning
    if let Ok(entries) = fs::read_dir("/sys/class/drm") {
        for entry in entries.flatten() {
            let fname = entry.file_name();
            let fname_str = fname.to_string_lossy();
            if fname_str.starts_with("card") && fname_str[4..].chars().all(|c| c.is_ascii_digit()) {
                let uevent_path = entry.path().join("device").join("uevent");
                if let Ok(uevent) = fs::read_to_string(&uevent_path) {
                    if uevent.contains("DRIVER=amdgpu") {
                        return "AMD Radeon Graphics (Vulkan)".to_string();
                    } else if uevent.contains("DRIVER=nvidia") {
                        return "NVIDIA GPU (CUDA / Vulkan)".to_string();
                    } else if uevent.contains("DRIVER=i915") || uevent.contains("DRIVER=xe") {
                        return "Intel Graphics (Vulkan)".to_string();
                    }
                }
            }
        }
    }

    if Path::new("/proc/driver/nvidia/gpus").exists() {
        return "NVIDIA GPU (CUDA)".to_string();
    }

    // 3. SoC / ARM Vulkan & NPU detection (e.g., Orange Pi 6 Plus Mali-G720 + Zhouyi AIPU)
    if let Ok(output) = std::process::Command::new("vulkaninfo").arg("--summary").output() {
        if output.status.success() {
            let stdout = String::from_utf8_lossy(&output.stdout);
            for line in stdout.lines() {
                let trimmed = line.trim();
                if let Some(rest) = trimmed.strip_prefix("deviceName") {
                    if let Some((_, name)) = rest.split_once('=') {
                        let gpu_name = name.trim();
                        if !gpu_name.is_empty() && !gpu_name.to_lowercase().contains("llvmpipe") {
                            let npu = if Path::new("/dev/aipu").exists() { " + Zhouyi AIPU NPU" } else { "" };
                            return format!("{} (Vulkan){}", gpu_name, npu);
                        }
                    }
                }
            }
        }
    }

    if Path::new("/dev/aipu").exists() {
        return "CIX Zhouyi AIPU NPU (/dev/aipu)".to_string();
    }

    "CPU Tier (Host RAM)".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SystemHardwareInfo {
    pub cpu_brand: String,
    pub cpu_cores: usize,
    pub ram_total_mb: u64,
    pub ram_used_mb: u64,
    pub ram_avail_mb: u64,
    pub ram_used_pct: f32,
    pub gpu_info: String,
}

pub fn probe_hardware_info() -> SystemHardwareInfo {
    let mut cpu_brand = if cfg!(target_arch = "aarch64") {
        "ARM64 Processor".to_string()
    } else {
        "x86_64 Processor".to_string()
    };
    let mut cpu_cores = 0usize;

    #[cfg(target_os = "linux")]
    if let Ok(text) = fs::read_to_string("/proc/cpuinfo") {
        for line in text.lines() {
            if line.starts_with("model name") {
                if let Some(pos) = line.find(':') {
                    cpu_brand = line[pos + 1..].trim().to_string();
                }
            }
            if line.starts_with("processor") {
                cpu_cores += 1;
            }
        }
    }
    #[cfg(target_os = "macos")]
    if let Ok(out) = std::process::Command::new("sysctl").args(["-n", "machdep.cpu.brand_string"]).output() {
        let brand = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if !brand.is_empty() {
            cpu_brand = brand;
        }
    }
    if cpu_cores == 0 {
        cpu_cores = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4);
    }

    let ram_total_mb = total_ram_mb();
    let ram_avail_mb = available_ram_mb();

    let ram_used_mb = ram_total_mb.saturating_sub(ram_avail_mb);
    let ram_used_pct = if ram_total_mb > 0 {
        (ram_used_mb as f32 / ram_total_mb as f32) * 100.0
    } else {
        0.0
    };

    let gpu_info = detect_gpu_info();

    SystemHardwareInfo {
        cpu_brand,
        cpu_cores,
        ram_total_mb,
        ram_used_mb,
        ram_avail_mb,
        ram_used_pct,
        gpu_info,
    }
}

#[derive(Deserialize)]
struct NativeTagsResp {
    models: Option<Vec<NativeModelItem>>,
}

#[derive(Deserialize)]
struct NativeModelItem {
    name: String,
}

/// Locate absolute GGUF file path on host system
pub fn find_model_file_path(model_name: &str) -> Option<std::path::PathBuf> {
    let p = std::path::PathBuf::from(shellexpand::tilde(model_name).as_ref());
    if p.exists() && (p.is_file() || p.is_dir()) {
        return Some(p);
    }

    let mut dirs_to_search = vec![
        std::path::PathBuf::from("./models"),
        std::path::PathBuf::from("../models"),
        std::path::PathBuf::from("models"),
    ];

    // Extra dirs from cynapse.toml [engine] model_search_paths
    dirs_to_search.extend(extra_model_search_dirs());

    if let Ok(home) = std::env::var("HOME") {
        let home_path = std::path::PathBuf::from(&home);
        dirs_to_search.push(home_path.join(".cynapse").join("models"));
        dirs_to_search.push(home_path.join("Downloads").join("models"));
        dirs_to_search.push(home_path.join("Downloads"));
    }

    let lower_model = model_name.to_lowercase();
    let stripped = lower_model.trim_end_matches(".gguf").to_string();

    // 1. Exact filename match
    for dir in &dirs_to_search {
        if let Ok(entries) = fs::read_dir(dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_file() && path.extension().and_then(|s| s.to_str()) == Some("gguf") {
                    if let Some(fname) = path.file_name().and_then(|s| s.to_str()) {
                        let lower_fname = fname.to_lowercase();
                        if lower_fname == lower_model {
                            engine_log(&format!(
                                "model '{}' resolved to {} (exact match)",
                                model_name,
                                path.display()
                            ));
                            return Some(path);
                        }
                    }
                }
            }
        }
    }

    // 2. Base name / fuzzy match
    for dir in &dirs_to_search {
        if let Ok(entries) = fs::read_dir(dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_file() && path.extension().and_then(|s| s.to_str()) == Some("gguf") {
                    if let Some(fname) = path.file_name().and_then(|s| s.to_str()) {
                        let lower_fname = fname.to_lowercase();
                        let stripped_fname = lower_fname.trim_end_matches(".gguf");

                        if stripped_fname == stripped
                            || stripped_fname.contains(&stripped)
                            || stripped.contains(stripped_fname)
                        {
                            engine_log(&format!(
                                "model '{}' resolved to {} (fuzzy match)",
                                model_name,
                                path.display()
                            ));
                            return Some(path);
                        }
                    }
                }
            }
        }
    }

    None
}

/// Unified GGUF catalog entry shared across `cynapse-engine`, `doctor`, and TUI `/model`.
#[derive(Debug, Clone)]
pub struct GgufCatalogEntry {
    pub name: String,
    pub quant: String,
    pub size_bytes: u64,
    pub size_str: String,
    pub profile: daemon::ModelProfile,
    pub fit_tag: &'static str,
}

/// Infer quantization tag from a GGUF filename.
pub fn infer_quant_tag(name: &str) -> String {
    let upper = name.to_uppercase();
    for q in ["Q4_K_M", "Q4_K_S", "Q5_K_M", "Q6_K", "Q8_0", "Q3_K_M", "Q2_K", "F16", "IQ4_NL"] {
        if upper.contains(q) {
            return q.to_string();
        }
    }
    "GGUF".to_string()
}

/// Single deduplicated GGUF scanner returning sorted catalog entries with RAM-fit tags (`[FAST]`, `[BEST FIT]`, `[STREAM T2]`).
pub fn scan_local_gguf_catalog(extra_dir: Option<&Path>) -> Vec<GgufCatalogEntry> {
    let mut search_dirs = vec![
        Path::new("./models").to_path_buf(),
        Path::new("../models").to_path_buf(),
        Path::new("models").to_path_buf(),
    ];
    if let Some(ed) = extra_dir {
        search_dirs.push(ed.to_path_buf());
    }
    search_dirs.extend(extra_model_search_dirs());
    if let Ok(home) = std::env::var("HOME") {
        let hp = Path::new(&home);
        search_dirs.push(hp.join(".cynapse").join("models"));
        search_dirs.push(hp.join("Downloads").join("models"));
        search_dirs.push(hp.join("Downloads"));
    }

    let avail_bytes = available_ram_mb() * 1024 * 1024;
    let total_bytes = total_ram_mb() * 1024 * 1024;
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for dir in &search_dirs {
        let Ok(entries) = fs::read_dir(dir) else { continue; };
        for entry in entries.flatten() {
            let p = entry.path();
            if p.extension().and_then(|s| s.to_str()) != Some("gguf") {
                continue;
            }
            let Some(fname) = p.file_name().and_then(|s| s.to_str()) else { continue; };
            if fname.ends_with(".cvec.gguf") || !seen.insert(fname.to_string()) {
                continue;
            }
            let bytes = fs::metadata(&p).map(|m| m.len()).unwrap_or(0);
            let mb = bytes as f64 / 1_048_576.0;
            let size_str = if mb >= 1024.0 { format!("{:.1} GB", mb / 1024.0) } else { format!("{:.0} MB", mb) };
            let profile = daemon::detect_model_profile(&p);
            let tier = decide_engine_tier(bytes, avail_bytes, total_bytes, false);
            let fit_tag = if tier == EngineTier::Tier2LargeGguf {
                "[STREAM T2]"
            } else if profile == daemon::ModelProfile::TinyDense {
                "[FAST]"
            } else {
                "[BEST FIT]"
            };
            out.push(GgufCatalogEntry {
                name: fname.to_string(),
                quant: infer_quant_tag(fname),
                size_bytes: bytes,
                size_str,
                profile,
                fit_tag,
            });
        }
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

/// Synchronous model scanner for local GGUF models on disk (no async runtime required)
pub fn fetch_native_models_sync() -> Vec<String> {
    scan_local_gguf_catalog(None).into_iter().map(|e| e.name).collect()
}

/// Fetch list of available models from Cynapse Native Engine endpoint or local GGUF directories
pub async fn fetch_native_models(endpoint: &str) -> Vec<String> {
    let mut models = fetch_native_models_sync();

    // Query endpoint /api/tags if available
    // Control endpoint (model listing) — generous timeout: cold-started
    // Ollama on a Pi/NAS can take seconds to answer /api/tags. Never use a
    // total timeout on generation streams (see G20).
    let client = reqwest::Client::builder()
        .connect_timeout(std::time::Duration::from_secs(2))
        .timeout(std::time::Duration::from_secs(5))
        .build()
        .ok();
    if let Some(c) = client {
        let url = format!("{}/api/tags", endpoint.trim_end_matches('/'));
        if let Ok(res) = c.get(&url).send().await {
            if let Ok(parsed) = res.json::<NativeTagsResp>().await {
                if let Some(endpoint_models) = parsed.models {
                    for m in endpoint_models {
                        if !models.contains(&m.name) {
                            models.push(m.name);
                        }
                    }
                }
            }
        }
    }
    models
}

pub async fn fetch_ollama_models(_endpoint: &str) -> Vec<String> {
    // Ollama connections are strictly disabled; Cynapse uses sovereign llama-server daemon and NativeLeafcutter.
    Vec::new()
}

/// Pure tier decision logic: routes models that fit within reclaimable available RAM
/// to `Tier1Fast` (`llama.cpp`), and models exceeding available RAM to `Tier2LargeGguf`
/// (Leafcutter layer-streaming) so host RAM is never overloaded.
pub fn decide_engine_tier(
    model_bytes: u64,
    avail_ram_bytes: u64,
    total_ram_bytes: u64,
    is_safetensors: bool,
) -> EngineTier {
    if is_safetensors {
        return EngineTier::Tier3LargeSafetensor;
    }
    if model_bytes == 0 {
        return EngineTier::Tier1Fast;
    }
    let needed_bytes = model_bytes.saturating_add(compute_reserve_bytes(model_bytes));
    let max_tier1_bytes = (total_ram_bytes as f64 * 0.85) as u64;
    let budget_bytes = if avail_ram_bytes > 0 {
        if max_tier1_bytes > 0 {
            avail_ram_bytes.min(max_tier1_bytes)
        } else {
            avail_ram_bytes
        }
    } else {
        max_tier1_bytes
    };
    if budget_bytes > 0 && (needed_bytes > budget_bytes || model_bytes > budget_bytes) {
        EngineTier::Tier2LargeGguf
    } else {
        EngineTier::Tier1Fast
    }
}

pub fn route_model(model_path: &Path, prefer_gpu: bool) -> RouteDecision {
    let resolved = if model_path.exists() {
        model_path.to_path_buf()
    } else {
        find_model_file_path(&model_path.to_string_lossy()).unwrap_or_else(|| model_path.to_path_buf())
    };
    let ram_mb = available_ram_mb();
    let total_mb = total_ram_mb();
    let total_bytes = total_mb * 1024 * 1024;
    // Include RAM held by any currently active LlamaServerDaemon, since switching models unloads it first.
    let reclaimable_avail_bytes = (ram_mb * 1024 * 1024).saturating_add(daemon::LlamaServerDaemon::active_model_bytes());

    let is_dir = resolved.is_dir();
    let is_basalt = !is_dir && resolved.extension().and_then(|s| s.to_str()) == Some("basalt");
    let is_safetensors = if is_dir {
        resolved.join("config.json").exists()
    } else {
        resolved.extension().and_then(|s| s.to_str()) == Some("safetensors")
    };

    let model_bytes = if is_dir {
        fs::read_dir(&resolved)
            .map(|rd| rd.flatten().map(|e| e.metadata().map(|m| m.len()).unwrap_or(0)).sum())
            .unwrap_or(0)
    } else {
        fs::metadata(&resolved).map(|m| m.len()).unwrap_or(0)
    };

    let reserve_bytes = compute_reserve_bytes(model_bytes);
    let needed_bytes = model_bytes.saturating_add(reserve_bytes);
    let model_size_mb = model_bytes as f64 / 1_048_576.0;
    let ram_needed_mb = needed_bytes as f64 / 1_048_576.0;
    let base_tier = decide_engine_tier(model_bytes, reclaimable_avail_bytes, total_bytes, is_safetensors);
    let tier = if is_basalt {
        EngineTier::Tier4Gpu
    } else if base_tier == EngineTier::Tier1Fast && prefer_gpu && detect_gpu_accelerator() != GpuAccelerator::None {
        EngineTier::Tier4Gpu
    } else {
        base_tier
    };

    RouteDecision {
        tier,
        model_size_mb,
        ram_available_mb: (reclaimable_avail_bytes / (1024 * 1024)).max(ram_mb),
        ram_needed_mb,
        is_safetensors,
    }
}

/// Unified streaming query router: automatically dispatches to Tier 1 (fast llama.cpp/Ollama)
/// or Tier 2 (Leafcutter pure Rust layer streaming) based on the model's routed tier.
pub async fn query_model_stream(
    tier: EngineTier,
    endpoint: &str,
    model_name: &str,
    prompt: &str,
    system_prompt: &str,
    mut on_token: impl FnMut(TokenType, &str),
) -> Result<ExecutionStats> {
    match tier {
        EngineTier::Tier1Fast | EngineTier::Tier4Gpu => {
            // Optional external Blackwell Basalt server hook for `.basalt` packs (zero bundled bloat)
            if tier == EngineTier::Tier4Gpu && model_name.ends_with(".basalt") {
                let basalt_url = std::env::var("CYNAPSE_BASALT_URL")
                    .unwrap_or_else(|_| "http://127.0.0.1:8080/v1/chat/completions".to_string());
                let mut messages = Vec::new();
                if !system_prompt.is_empty() {
                    messages.push(serde_json::json!({ "role": "system", "content": system_prompt }));
                }
                messages.push(serde_json::json!({ "role": "user", "content": prompt }));
                let start = Instant::now();
                if let Ok(resp) = shared_http_client()
                    .post(&basalt_url)
                    .json(&serde_json::json!({ "model": model_name, "messages": messages, "stream": true }))
                    .send()
                    .await
                {
                    if resp.status().is_success() {
                        return parse_http_stream(resp, model_name, start, on_token).await;
                    }
                }
                anyhow::bail!("Basalt Blackwell server not reachable at {} for {}", basalt_url, model_name);
            }
            // Optional external Magnitude OpenAI-compatible server hook (SSD/RAM/GPU MoE streaming, zero bloat)
            if tier == EngineTier::Tier4Gpu
                && (std::env::var("CYNAPSE_T4_BACKEND").as_deref() == Ok("magnitude")
                    || std::env::var("CYNAPSE_MAGNITUDE_URL").is_ok())
            {
                if let Some(mag_url) = detect_magnitude_endpoint() {
                    let mut messages = Vec::new();
                    if !system_prompt.is_empty() {
                        messages.push(serde_json::json!({ "role": "system", "content": system_prompt }));
                    }
                    messages.push(serde_json::json!({ "role": "user", "content": prompt }));
                    let start = Instant::now();
                    if let Ok(resp) = shared_http_client()
                        .post(&mag_url)
                        .json(&serde_json::json!({ "model": model_name, "messages": messages, "stream": true }))
                        .send()
                        .await
                    {
                        if resp.status().is_success() {
                            return parse_http_stream(resp, model_name, start, on_token).await;
                        }
                    }
                }
            }
            // Priority 1: Managed Leafcutter Tier 1/4 llama-server daemon with GPU offload & KV pinning
            let res = query_tier1_stream(endpoint, model_name, prompt, system_prompt, &mut on_token).await;
            match res {
                Ok(stats) => Ok(stats),
                Err(daemon_err) => {
                    // Priority 2: In-process llama engine fallback only if daemon failed or unavailable
                    if leafcutter::llama_ffi::is_available() {
                        if let Some(local_path) = find_model_file_path(model_name) {
                            if local_path.is_file() {
                                let p = local_path.clone();
                                let pr = if system_prompt.is_empty() {
                                    prompt.to_string()
                                } else {
                                    format!("{}\n\n{}", system_prompt, prompt)
                                };
                                let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<(TokenType, String)>();
                                let s = sampling();
                                let handle = tokio::task::spawn_blocking(move || {
                                    let start = Instant::now();
                                    let ngl = std::env::var("CYNAPSE_N_GPU_LAYERS")
                                        .ok()
                                        .and_then(|v| v.parse().ok())
                                        .unwrap_or(99);
                                    let ctx_size = std::env::var("CYNAPSE_CTX_SIZE")
                                        .ok()
                                        .and_then(|v| v.parse().ok())
                                        .unwrap_or(4096);
                                    let engine = get_or_load_llama_engine(&p, ngl, ctx_size)
                                        .map_err(|e| anyhow::anyhow!("LlamaInProcessEngine load failed: {}", e))?;
                                    let tokens = engine.generate_stream(&pr, 4096, s.temperature, |piece| {
                                        let _ = tx.send((TokenType::Response, piece.to_string()));
                                    }).map_err(|e| anyhow::anyhow!("LlamaInProcessEngine generate failed: {}", e))?;
                                    let elapsed_sec = start.elapsed().as_secs_f64().max(0.001);
                                    let tokens_generated = tokens.len().max(1);
                                    let tok_per_sec = tokens_generated as f64 / elapsed_sec;
                                    let avail_ram_gb = available_ram_mb() as f64 / 1024.0;
                                    Ok::<ExecutionStats, anyhow::Error>(ExecutionStats {
                                        model_name: p.file_name().unwrap_or_default().to_string_lossy().to_string(),
                                        tokens_generated,
                                        elapsed_sec,
                                        tok_per_sec,
                                        avail_ram_gb,
                                    })
                                });

                                let mut token_received = false;
                                while let Some((ttype, text)) = rx.recv().await {
                                    token_received = true;
                                    on_token(ttype, &text);
                                }

                                if let Ok(Ok(stats)) = handle.await {
                                    if token_received {
                                        return Ok(stats);
                                    }
                                }
                            }
                        }
                    }
                    Err(daemon_err)
                }
            }
        }
        EngineTier::Tier2LargeGguf => {
            if let Some(local_path) = find_model_file_path(model_name) {
                let p = local_path.clone();
                let pr = prompt.to_string();
                let sys = system_prompt.to_string();

                let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<(TokenType, String)>();
                let handle = tokio::task::spawn_blocking(move || {
                    query_native_leafcutter_stream(&p, &pr, &sys, |ttype, text| {
                        let _ = tx.send((ttype, text.to_string()));
                    })
                });

                while let Some((ttype, text)) = rx.recv().await {
                    on_token(ttype, &text);
                }

                match handle.await {
                    Ok(Ok(stats)) => Ok(stats),
                    Ok(Err(e)) => anyhow::bail!("Native Leafcutter Tier 2 streaming error for '{}': {}", model_name, e),
                    Err(join_err) => anyhow::bail!("Native Leafcutter task panicked: {}", join_err),
                }
            } else {
                // Fallback to Tier 1 endpoint if local GGUF file is missing
                query_tier1_stream(endpoint, model_name, prompt, system_prompt, on_token).await
            }
        }
        EngineTier::Tier3LargeSafetensor => {
            if let Some(local_path) = find_model_file_path(model_name) {
                if local_path.is_dir() || local_path.extension().map_or(false, |ext| ext == "safetensors") {
                    let p = if local_path.is_dir() {
                        local_path.clone()
                    } else {
                        local_path.parent().unwrap_or(&local_path).to_path_buf()
                    };
                    let pr = prompt.to_string();
                    let sys = system_prompt.to_string();
                    let full_prompt = if sys.is_empty() {
                        pr
                    } else {
                        format!("{}\n\n{}", sys, pr)
                    };

                    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<(TokenType, String)>();
                    let handle = tokio::task::spawn_blocking(move || {
                        let start = Instant::now();
                        let mut ornith = leafcutter::streaming_ornith::StreamingOrnith::open(&p)
                            .map_err(|e| anyhow::anyhow!("StreamingOrnith open failed: {}", e))?;
                        let mut count = 0usize;
                        let _out = ornith.generate_stream_with(&full_prompt, 4096, &[], |piece| {
                            count += 1;
                            let _ = tx.send((TokenType::Response, piece.to_string()));
                        }).map_err(|e| anyhow::anyhow!("StreamingOrnith generate failed: {}", e))?;
                        let elapsed_sec = start.elapsed().as_secs_f64().max(0.001);
                        let tokens_generated = count.max(1);
                        let tok_per_sec = tokens_generated as f64 / elapsed_sec;
                        let avail_ram_gb = available_ram_mb() as f64 / 1024.0;
                        Ok::<ExecutionStats, anyhow::Error>(ExecutionStats {
                            model_name: p.file_name().unwrap_or_default().to_string_lossy().to_string(),
                            tokens_generated,
                            elapsed_sec,
                            tok_per_sec,
                            avail_ram_gb,
                        })
                    });

                    let mut token_received = false;
                    while let Some((ttype, text)) = rx.recv().await {
                        token_received = true;
                        on_token(ttype, &text);
                    }

                    if let Ok(res) = handle.await {
                        match res {
                            Ok(stats) => return Ok(stats),
                            Err(e) if token_received => {
                                anyhow::bail!("Tier 3 streaming error for '{}': {}", model_name, e);
                            }
                            Err(_) => {
                                // Fall through to GGUF streaming
                            }
                        }
                    }
                }

                // Fallback to Tier 2 native leafcutter GGUF streaming
                let p = local_path.clone();
                let pr = prompt.to_string();
                let sys = system_prompt.to_string();

                let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<(TokenType, String)>();
                let handle = tokio::task::spawn_blocking(move || {
                    query_native_leafcutter_stream(&p, &pr, &sys, |ttype, text| {
                        let _ = tx.send((ttype, text.to_string()));
                    })
                });

                while let Some((ttype, text)) = rx.recv().await {
                    on_token(ttype, &text);
                }

                match handle.await {
                    Ok(Ok(stats)) => Ok(stats),
                    Ok(Err(e)) => anyhow::bail!("Tier 3 streaming error for '{}': {}", model_name, e),
                    Err(join_err) => anyhow::bail!("Tier 3 streaming task panicked: {}", join_err),
                }
            } else {
                query_tier1_stream(endpoint, model_name, prompt, system_prompt, on_token).await
            }
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExecutionStats {
    pub model_name: String,
    pub tokens_generated: usize,
    pub elapsed_sec: f64,
    pub tok_per_sec: f64,
    pub avail_ram_gb: f64,
}


#[derive(Deserialize, Default)]
struct StreamMessage {
    content: Option<String>,
    thinking: Option<String>,
}

#[derive(Deserialize, Default)]
struct StreamDelta {
    content: Option<String>,
    reasoning_content: Option<String>,
}

#[derive(Deserialize, Default)]
struct StreamChoice {
    delta: Option<StreamDelta>,
    text: Option<String>,
}

static LAST_CACHE_HIT_PCT: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(255);

/// Returns the most recent KV prompt-cache hit percentage (0..=100) reported by `llama-server`.
pub fn last_cache_hit_pct() -> Option<u8> {
    let v = LAST_CACHE_HIT_PCT.load(std::sync::atomic::Ordering::Relaxed);
    if v <= 100 { Some(v) } else { None }
}

#[derive(Deserialize, Default)]
struct StreamTimings {
    predicted_per_second: Option<f64>,
    cache_n: Option<usize>,
    prompt_n: Option<usize>,
}

#[derive(Deserialize, Default)]
struct StreamChunk {
    response: Option<String>,
    content: Option<String>,
    thinking: Option<String>,
    message: Option<StreamMessage>,
    choices: Option<Vec<StreamChoice>>,
    timings: Option<StreamTimings>,
    #[allow(dead_code)]
    done: Option<bool>,
    #[allow(dead_code)]
    eval_count: Option<usize>,
}

impl StreamChunk {
    fn extract_token_and_type(&self) -> Option<(TokenType, String)> {
        if let Some(t) = &self.thinking {
            if !t.is_empty() {
                return Some((TokenType::Thinking, t.clone()));
            }
        }
        if let Some(m) = &self.message {
            if let Some(th) = &m.thinking {
                if !th.is_empty() {
                    return Some((TokenType::Thinking, th.clone()));
                }
            }
            if let Some(c) = &m.content {
                if !c.is_empty() {
                    return Some((TokenType::Response, c.clone()));
                }
            }
        }
        if let Some(choices) = &self.choices {
            if let Some(first) = choices.first() {
                if let Some(d) = &first.delta {
                    if let Some(rc) = &d.reasoning_content {
                        if !rc.is_empty() {
                            return Some((TokenType::Thinking, rc.clone()));
                        }
                    }
                    if let Some(c) = &d.content {
                        if !c.is_empty() {
                            return Some((TokenType::Response, c.clone()));
                        }
                    }
                }
                if let Some(t) = &first.text {
                    if !t.is_empty() {
                        return Some((TokenType::Response, t.clone()));
                    }
                }
            }
        }
        if let Some(r) = &self.response {
            if !r.is_empty() {
                return Some((TokenType::Response, r.clone()));
            }
        }
        if let Some(c) = &self.content {
            if !c.is_empty() {
                return Some((TokenType::Response, c.clone()));
            }
        }
        None
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TokenType {
    Thinking,
    Response,
}

/// Smart fuzzy model tag resolver matching GGUF model filenames against Ollama/llama-server registered model tags.
pub fn resolve_model_tag(model_name: &str, available_tags: &[String]) -> String {
    if available_tags.is_empty() {
        return model_name.to_string();
    }

    let lower_model = model_name.to_lowercase();
    let stripped = lower_model.trim_end_matches(".gguf").to_string();

    // 1. Exact match (case-insensitive)
    for tag in available_tags {
        let lower_tag = tag.to_lowercase();
        if lower_tag == lower_model || lower_tag == stripped {
            return tag.clone();
        }
    }

    // 2. Token overlap scoring (prioritizes highest overlap, e.g. "ornith-1.5:9b" over "ornith:9b")
    let stripped_tokens: Vec<&str> = stripped.split(['-', '_', '.', ':', '/']).filter(|s| !s.is_empty()).collect();
    let mut best_match: Option<(&String, usize)> = None;

    for tag in available_tags {
        let tag_lower = tag.to_lowercase();
        let tag_tokens: Vec<&str> = tag_lower.split(['-', '_', '.', ':', '/']).filter(|s| !s.is_empty()).collect();
        let mut score = 0;
        for st in &stripped_tokens {
            if tag_tokens.contains(st) {
                score += 1;
            }
        }
        if score > 0 {
            if let Some((_, best_score)) = best_match {
                if score > best_score {
                    best_match = Some((tag, score));
                }
            } else {
                best_match = Some((tag, score));
            }
        }
    }

    if let Some((best_tag, score)) = best_match {
        if score >= 2 || available_tags.len() == 1 {
            return best_tag.clone();
        }
    }

    // 3. Tag base name matching (e.g. "ornith:9b" -> base "ornith")
    for tag in available_tags {
        let tag_base = tag.split(':').next().unwrap_or(tag).to_lowercase();
        let clean_base = tag_base.split('/').last().unwrap_or(&tag_base);
        if !clean_base.is_empty() && (stripped.contains(clean_base) || clean_base.contains(&stripped)) {
            return tag.clone();
        }
    }

    // 4. Main model keyword token matching
    let keywords = [
        "ornith", "qwen", "ministral", "mistral", "llama", "gemma", "phi", "deepseek",
        "smollm", "starcoder", "command", "granite", "internlm", "baichuan", "chatglm",
        "minimax", "falcon", "yi", "nemotron", "cohere", "ocr", "nomic",
    ];
    for kw in keywords {
        if stripped.contains(kw) {
            if let Some(matched) = available_tags.iter().find(|t| t.to_lowercase().contains(kw)) {
                return matched.clone();
            }
        }
    }

    if let Some((best_tag, _)) = best_match {
        return best_tag.clone();
    }

    model_name.to_string()
}

use std::collections::HashMap;
use std::sync::{Arc, Mutex as StdMutex, OnceLock};

static NATIVE_ENGINE_CACHE: OnceLock<StdMutex<HashMap<String, Arc<leafcutter::api::NativeStreamingEngine>>>> = OnceLock::new();
static LLAMA_ENGINE_CACHE: OnceLock<StdMutex<HashMap<String, Arc<leafcutter::llama_ffi::LlamaInProcessEngine>>>> = OnceLock::new();

pub fn get_or_load_llama_engine(path: &Path, ngl: i32, ctx_size: u32) -> Result<Arc<leafcutter::llama_ffi::LlamaInProcessEngine>> {
    let key = path.to_string_lossy().to_string();
    let cache = LLAMA_ENGINE_CACHE.get_or_init(|| StdMutex::new(HashMap::new()));
    let mut guard = cache.lock().map_err(|_| anyhow::anyhow!("Llama engine cache lock poisoned"))?;

    if let Some(engine) = guard.get(&key) {
        return Ok(Arc::clone(engine));
    }

    let engine = leafcutter::llama_ffi::LlamaInProcessEngine::load(path, ngl, ctx_size)
        .map_err(|e| anyhow::anyhow!("Failed to load in-process llama engine for {}: {}", path.display(), e))?;
    let arc_engine = Arc::new(engine);
    guard.insert(key, Arc::clone(&arc_engine));
    Ok(arc_engine)
}

fn get_or_load_native_engine(path_str: &str) -> Result<Arc<leafcutter::api::NativeStreamingEngine>> {
    let cache = NATIVE_ENGINE_CACHE.get_or_init(|| StdMutex::new(HashMap::new()));
    let mut guard = cache.lock().map_err(|_| anyhow::anyhow!("Engine cache lock poisoned"))?;

    if let Some(engine) = guard.get(path_str) {
        return Ok(Arc::clone(engine));
    }

    let engine = leafcutter::api::NativeStreamingEngine::load(path_str)
        .map_err(|e| anyhow::anyhow!("Failed to load native Leafcutter GGUF engine for {}: {}", path_str, e))?;
    let arc_engine = Arc::new(engine);
    guard.insert(path_str.to_string(), Arc::clone(&arc_engine));
    Ok(arc_engine)
}

/// Checks if a model belongs to a reasoning family that generates thinking tokens
pub fn is_reasoning_model(name: &str) -> bool {
    let lower = name.to_lowercase();
    lower.contains("ornith") || lower.contains("qwq") || lower.contains("deepseek") || lower.contains("r1")
}

/// Direct in-process native Leafcutter Rust GGUF stream runner
pub fn query_native_leafcutter_stream(
    model_path: &Path,
    prompt: &str,
    system_prompt: &str,
    mut on_token: impl FnMut(TokenType, &str),
) -> Result<ExecutionStats> {
    let path_str = model_path.to_string_lossy();
    let engine = get_or_load_native_engine(&path_str)?;

    let full_prompt = if let Ok(file) = leafcutter::model::gguf::GGUFile::open(model_path.to_str().unwrap_or(&path_str)) {
        leafcutter::tokenizer::chat_template::apply_chat_template_from_gguf(&file.metadata, system_prompt, prompt)
    } else if system_prompt.is_empty() {
        prompt.to_string()
    } else {
        format!("{}\n\n{}", system_prompt, prompt)
    };

    let start = Instant::now();
    let _is_reasoning = is_reasoning_model(&path_str);
    let mut is_thinking = false;
    let s = sampling();

    let (_text, tokens) = engine
        .generate_stream(&full_prompt, 4096, s.temperature, s.top_p, |token| {
            if token.contains("<think>") || token.contains("[Start thinking]") {
                is_thinking = true;
                let clean = token.replace("<think>", "").replace("[Start thinking]", "");
                if !clean.is_empty() {
                    on_token(TokenType::Thinking, &clean);
                }
            } else if token.contains("</think>") || token.contains("[End thinking]") {
                let clean = token.replace("</think>", "").replace("[End thinking]", "");
                if !clean.is_empty() {
                    on_token(TokenType::Thinking, &clean);
                }
                is_thinking = false;
            } else {
                let ttype = if is_thinking { TokenType::Thinking } else { TokenType::Response };
                on_token(ttype, token);
            }
        })
        .map_err(|e| anyhow::anyhow!("Native Leafcutter generation error: {}", e))?;

    let elapsed_sec = start.elapsed().as_secs_f64().max(0.001);
    let tokens_generated = tokens.len().max(1);
    let tok_per_sec = tokens_generated as f64 / elapsed_sec;
    let avail_ram_gb = available_ram_mb() as f64 / 1024.0;

    Ok(ExecutionStats {
        model_name: model_path.file_name().unwrap_or_default().to_string_lossy().to_string(),
        tokens_generated,
        elapsed_sec,
        tok_per_sec,
        avail_ram_gb,
    })
}

pub fn shared_http_client() -> &'static reqwest::Client {
    static CLIENT: std::sync::OnceLock<reqwest::Client> = std::sync::OnceLock::new();
    CLIENT.get_or_init(|| {
        reqwest::Client::builder()
            // Connect timeout only — never a total timeout here: this client
            // carries generation streams (G20). Control endpoints set their
            // own total timeouts per request.
            .connect_timeout(Duration::from_secs(2))
            .pool_idle_timeout(Some(Duration::from_secs(60)))
            .tcp_keepalive(Some(Duration::from_secs(30)))
            .build()
            .unwrap_or_else(|_| reqwest::Client::new())
    })
}

async fn parse_http_stream(
    res: reqwest::Response,
    model_name: &str,
    start: Instant,
    mut on_token: impl FnMut(TokenType, &str),
) -> Result<ExecutionStats> {
    let mut stream = res.bytes_stream();
    let mut tokens_generated = 0usize;
    let mut first_token_time: Option<Instant> = None;
    let mut server_tps: Option<f64> = None;
    let _is_reasoning = is_reasoning_model(model_name);
    let mut is_thinking = false;
    let mut buffer = String::with_capacity(65536);

    while let Some(item) = stream.next().await {
        let chunk_bytes = item.context("Error reading stream chunk from LLM engine")?;
        let text = String::from_utf8_lossy(&chunk_bytes);
        buffer.push_str(&text);

        while let Some(pos) = buffer.find('\n') {
            let mut line = buffer[..pos].trim().to_string();
            buffer.drain(..=pos);

            if line.is_empty() {
                continue;
            }

            if line.starts_with("data:") {
                line = line.trim_start_matches("data:").trim().to_string();
            }

            if line == "[DONE]" {
                break;
            }

            if let Ok(parsed) = serde_json::from_str::<StreamChunk>(&line) {
                if let Some(timings) = parsed.timings.as_ref() {
                    if let Some(tps) = timings.predicted_per_second {
                        if tps > 0.0 {
                            server_tps = Some(tps);
                        }
                    }
                    if let (Some(cache_n), Some(prompt_n)) = (timings.cache_n, timings.prompt_n) {
                        let total = cache_n.saturating_add(prompt_n);
                        if total > 0 {
                            let pct = ((cache_n.saturating_mul(100)) / total).min(100) as u8;
                            LAST_CACHE_HIT_PCT.store(pct, std::sync::atomic::Ordering::Relaxed);
                        }
                    }
                }
                if let Some((extracted_type, token)) = parsed.extract_token_and_type() {
                    if !token.is_empty() {
                        tokens_generated += 1;
                        if first_token_time.is_none() {
                            first_token_time = Some(Instant::now());
                        }

                        if token.contains("<think>") || token.contains("[Start thinking]") {
                            is_thinking = true;
                            let clean = token.replace("<think>", "").replace("[Start thinking]", "");
                            if !clean.is_empty() {
                                on_token(TokenType::Thinking, &clean);
                            }
                        } else if token.contains("</think>") || token.contains("[End thinking]") {
                            let clean = token.replace("</think>", "").replace("[End thinking]", "");
                            if !clean.is_empty() {
                                on_token(TokenType::Thinking, &clean);
                            }
                            is_thinking = false;
                        } else {
                            let ttype = if extracted_type == TokenType::Thinking || is_thinking {
                                TokenType::Thinking
                            } else {
                                TokenType::Response
                            };
                            on_token(ttype, &token);
                        }
                    }
                }
            }
        }
    }

    let elapsed_sec = start.elapsed().as_secs_f64().max(0.001);
    let tok_per_sec = if let Some(tps) = server_tps {
        tps
    } else if tokens_generated > 1 {
        if let Some(ft) = first_token_time {
            let gen_elapsed = ft.elapsed().as_secs_f64().max(0.001);
            (tokens_generated - 1) as f64 / gen_elapsed
        } else {
            tokens_generated as f64 / elapsed_sec
        }
    } else {
        tokens_generated as f64 / elapsed_sec
    };
    let avail_ram_gb = available_ram_mb() as f64 / 1024.0;

    Ok(ExecutionStats {
        model_name: model_name.to_string(),
        tokens_generated: tokens_generated.max(1),
        elapsed_sec,
        tok_per_sec,
        avail_ram_gb,
    })
}

pub async fn try_llama_server_stream(
    model_name: &str,
    prompt: &str,
    system_prompt: &str,
    on_token: impl FnMut(TokenType, &str),
) -> Result<ExecutionStats> {
    let daemon_port = daemon::DEFAULT_DAEMON_PORT;
    let local_model_path = find_model_file_path(model_name);
    let daemon_ready = if let Some(ref local_path) = local_model_path {
        daemon::LlamaServerDaemon::get_or_spawn_daemon(local_path, daemon_port)
    } else {
        false
    };

    if !daemon_ready {
        anyhow::bail!("llama-server daemon not running and cannot be spawned for {}", model_name);
    }

    let client = shared_http_client();
    let llama_url = format!("http://127.0.0.1:{}/v1/chat/completions", daemon_port);
    let mut messages = Vec::new();
    if !system_prompt.is_empty() {
        messages.push(serde_json::json!({
            "role": "system",
            "content": system_prompt
        }));
    }
    messages.push(serde_json::json!({
        "role": "user",
        "content": prompt
    }));

    let (slot_id, cache_prompt) = slots::SlotManager::slot_params(slots::SlotPurpose::Interactive);
    let s = sampling();

    let mut payload = serde_json::json!({
        "messages": messages,
        "stream": true,
        "cache_prompt": cache_prompt,
        "slot_id": slot_id,
        "id_slot": slot_id,
        "temperature": s.temperature,
        "top_p": s.top_p,
        "top_k": s.top_k,
        "repeat_penalty": s.repeat_penalty,
        "repeat_last_n": s.repeat_last_n
    });
    if let Some(budget) = reasoning_effort().budget() {
        payload["reasoning_budget_tokens"] = serde_json::json!(budget);
        if budget == 0 {
            payload["chat_template_kwargs"] = serde_json::json!({ "enable_thinking": false });
        }
    }

    let start = Instant::now();
    let resp = loop {
        let r = client
            .post(&llama_url)
            .header("Accept", "application/x-ndjson, text/event-stream, application/json")
            .json(&payload)
            .send()
            .await
            .context("Failed to connect to llama-server daemon")?;

        if r.status() == reqwest::StatusCode::SERVICE_UNAVAILABLE && start.elapsed() < Duration::from_secs(25) {
            tokio::time::sleep(Duration::from_millis(400)).await;
            continue;
        }
        break r;
    };

    if !resp.status().is_success() {
        anyhow::bail!("llama-server returned HTTP error: {}", resp.status());
    }

    parse_http_stream(resp, model_name, start, on_token).await
}

pub async fn try_ollama_stream(
    _endpoint: &str,
    model_name: &str,
    _prompt: &str,
    _system_prompt: &str,
    _on_token: impl FnMut(TokenType, &str),
) -> Result<ExecutionStats> {
    anyhow::bail!(
        "Ollama execution is disabled in Cynapse for model '{}'. Cynapse uses sovereign llama.cpp engine and NativeLeafcutter.",
        model_name
    );
}

pub async fn try_native_leafcutter_stream(
    model_name: &str,
    prompt: &str,
    system_prompt: &str,
    mut on_token: impl FnMut(TokenType, &str),
) -> Result<ExecutionStats> {
    if let Some(local_path) = find_model_file_path(model_name) {
        let p = local_path.clone();
        let pr = prompt.to_string();
        let sys = system_prompt.to_string();

        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<(TokenType, String)>();
        let handle = tokio::task::spawn_blocking(move || {
            query_native_leafcutter_stream(&p, &pr, &sys, |ttype, text| {
                let _ = tx.send((ttype, text.to_string()));
            })
        });

        while let Some((ttype, text)) = rx.recv().await {
            on_token(ttype, &text);
        }

        match handle.await {
            Ok(Ok(stats)) => Ok(stats),
            Ok(Err(e)) => anyhow::bail!("Native Leafcutter engine error for '{}' ({}): {}", model_name, local_path.display(), e),
            Err(join_err) => anyhow::bail!("Native Leafcutter task panicked: {}", join_err),
        }
    } else {
        anyhow::bail!("No local GGUF file found for '{}'", model_name)
    }
}

/// Real token-by-token streaming query runner with dynamic multi-provider fallback.
pub async fn query_tier1_stream(
    endpoint: &str,
    model_name: &str,
    prompt: &str,
    system_prompt: &str,
    mut on_token: impl FnMut(TokenType, &str),
) -> Result<ExecutionStats> {
    let (resolved_provider, _is_probe) = {
        let chain = shared_fallback_chain().lock().map_err(|_| anyhow::anyhow!("Fallback chain lock poisoned"))?;
        chain.resolve_provider()
    };

    let mut candidate_providers = vec![resolved_provider];
    for p in [ProviderKind::LlamaServer, ProviderKind::NativeLeafcutter] {
        if !candidate_providers.contains(&p) {
            candidate_providers.push(p);
        }
    }

    let mut last_error = String::new();

    for provider in candidate_providers {
        engine_log(&format!(
            "query_tier1_stream trying provider '{}' for model '{}' (endpoint: '{}')",
            provider.name(),
            model_name,
            endpoint
        ));
        let result = match provider {
            ProviderKind::LlamaServer => {
                try_llama_server_stream(model_name, prompt, system_prompt, &mut on_token).await
            }
            ProviderKind::Ollama => {
                try_ollama_stream(endpoint, model_name, prompt, system_prompt, &mut on_token).await
            }
            ProviderKind::NativeLeafcutter => {
                try_native_leafcutter_stream(model_name, prompt, system_prompt, &mut on_token).await
            }
        };

        match result {
            Ok(stats) => {
                if let Ok(mut chain) = shared_fallback_chain().lock() {
                    chain.record_success(provider);
                }
                return Ok(stats);
            }
            Err(e) => {
                let err_msg = e.to_string();
                if is_context_overflow(&err_msg) {
                    anyhow::bail!("Context overflow detected in {}: {}", provider.name(), err_msg);
                }
                if let Ok(mut chain) = shared_fallback_chain().lock() {
                    chain.record_failure(provider, &err_msg);
                }
                last_error = err_msg;
            }
        }
    }

    anyhow::bail!(
        "All providers in fallback chain failed for '{}'. Last error: {}",
        model_name,
        last_error
    )
}

/// Send keep_alive: 0 payload to local LLM engine to immediately free memory.
pub async fn unload_model(endpoint: &str, model_name: &str) {
    let client = shared_http_client();
    let url = format!("{}/api/generate", endpoint.trim_end_matches('/'));
    let payload = serde_json::json!({
        "model": model_name,
        "keep_alive": 0
    });
    let _ = client.post(&url).json(&payload).send().await;
}

/// Pre-evaluate invariant Zone A prefix into Slot 0 KV cache during startup.
pub async fn warmup_slot_prefix(system_prompt: &str) {
    let port = daemon::DEFAULT_DAEMON_PORT;
    if system_prompt.trim().is_empty() || !daemon::LlamaServerDaemon::is_healthy(port) {
        return;
    }
    let (slot_id, cache_prompt) = slots::SlotManager::slot_params(slots::SlotPurpose::Interactive);
    let url = format!("http://127.0.0.1:{}/v1/chat/completions", port);
    let payload = serde_json::json!({
        "messages": [{"role": "system", "content": system_prompt}],
        "max_tokens": 1,
        "stream": false,
        "cache_prompt": cache_prompt,
        "slot_id": slot_id,
        "id_slot": slot_id
    });
    let _ = shared_http_client().post(&url).json(&payload).send().await;
}

/// Strata-inspired Slot 0 binary KV snapshot save/restore via llama-server `--slot-save-path`.
pub async fn sync_daemon_slot_kv(session_id: &str, restore: bool) {
    let port = daemon::DEFAULT_DAEMON_PORT;
    if session_id.trim().is_empty() || !daemon::LlamaServerDaemon::is_healthy(port) {
        return;
    }
    let clean: String = session_id.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-').collect();
    if clean.is_empty() {
        return;
    }
    let action = if restore { "restore" } else { "save" };
    let url = format!("http://127.0.0.1:{}/slots/0?action={}", port, action);
    let _ = shared_http_client()
        .post(&url)
        .json(&serde_json::json!({ "filename": format!("{}.bin", clean) }))
        .send()
        .await;
}

/// Preload model according to its automatic RAM-fitted tier (`Tier1Fast` vs `Tier2LargeGguf`).
pub async fn preload_model(endpoint: &str, model_name: &str) -> Result<()> {
    engine_log(&format!("preload_model requested for '{}' on '{}'", model_name, endpoint));
    let Some(local_path) = find_model_file_path(model_name) else {
        return Ok(());
    };
    let decision = route_model(&local_path, false);
    let daemon_port = daemon::DEFAULT_DAEMON_PORT;

    if !matches!(decision.tier, EngineTier::Tier1Fast | EngineTier::Tier4Gpu) {
        // Large model exceeds available RAM -> offload any active Tier 1 daemon and use Tier 2/3 streaming.
        daemon::LlamaServerDaemon::stop_active(daemon_port);
        if decision.tier == EngineTier::Tier2LargeGguf && local_path.is_file() {
            let ps = local_path.to_string_lossy().to_string();
            let _ = tokio::task::spawn_blocking(move || get_or_load_native_engine(&ps)).await;
        }
        return Ok(());
    }

    // Tier 1 model fits in RAM -> clear any stale fallback override and ensure daemon is running.
    if let Ok(mut chain) = shared_fallback_chain().lock() {
        chain.record_success(ProviderKind::LlamaServer);
    }
    if local_path.is_file() && daemon::LlamaServerDaemon::get_or_spawn_daemon(&local_path, daemon_port) {
        return Ok(());
    }
    if leafcutter::llama_ffi::is_available() && local_path.is_file() {
        let ngl = std::env::var("CYNAPSE_N_GPU_LAYERS").ok().and_then(|v| v.parse().ok()).unwrap_or(99);
        let ctx_size = engine_ctx_size() as u32;
        let lp = local_path.clone();
        let _ = tokio::task::spawn_blocking(move || get_or_load_llama_engine(&lp, ngl, ctx_size)).await;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_resolve_model_tag_fuzzy() {
        let available = vec![
            "nomic-embed-text-v2-moe:latest".to_string(),
            "ministral-3:3b".to_string(),
            "frob/unlimited-ocr:f16".to_string(),
            "frob/unlimited-ocr:q8_0".to_string(),
            "ornith:9b".to_string(),
        ];

        // User case: Ornith-1.5-9B-Q4_K_M.gguf -> ornith:9b
        assert_eq!(
            resolve_model_tag("Ornith-1.5-9B-Q4_K_M.gguf", &available),
            "ornith:9b"
        );

        // Case: ministral-8b-instruct-q4_k_m.gguf -> ministral-3:3b
        assert_eq!(
            resolve_model_tag("ministral-8b-instruct-q4_k_m.gguf", &available),
            "ministral-3:3b"
        );

        // Case: exact match
        assert_eq!(
            resolve_model_tag("nomic-embed-text-v2-moe:latest", &available),
            "nomic-embed-text-v2-moe:latest"
        );

        // Case: unlisted model stays unchanged
        assert_eq!(
            resolve_model_tag("unknown-custom-model.gguf", &available),
            "unknown-custom-model.gguf"
        );
    }

    #[test]
    fn test_compute_reserve_bytes_scaling() {
        // Small models (<=3B) -> 512 MiB reserve
        assert_eq!(compute_reserve_bytes(500 * 1024 * 1024), 512 * 1024 * 1024);
        // Medium models (3B - 12B) -> 1.5 GiB reserve (e.g. 9B needs ~1.5 GB KV cache)
        assert_eq!(compute_reserve_bytes(5 * 1024 * 1024 * 1024), 1536 * 1024 * 1024);
        // Large 35B+ models -> 8.0 GiB reserve
        assert_eq!(compute_reserve_bytes(21 * 1024 * 1024 * 1024), 8192 * 1024 * 1024);
    }

    #[test]
    fn test_routing_boundaries() {
        let gib = 1024u64 * 1024 * 1024;
        let total_16gb = 16 * gib;

        // 1. Model fits in available RAM (5.38 GB model + 1.5 GB reserve <= 10 GB avail) -> Tier 1 Fast
        let model_bytes_9b = (5.38 * gib as f64) as u64;
        assert_eq!(
            decide_engine_tier(model_bytes_9b, 10 * gib, total_16gb, false),
            EngineTier::Tier1Fast
        );

        // 2. Same 5.38 GB model when only 4.5 GB RAM is available -> automatically routes to Tier 2 Stream
        assert_eq!(
            decide_engine_tier(model_bytes_9b, (4.5 * gib as f64) as u64, total_16gb, false),
            EngineTier::Tier2LargeGguf
        );

        // 3. Large 20.7 GB model on 16 GB host -> Tier 2 Stream
        let model_bytes_35b = (20.7 * gib as f64) as u64;
        assert_eq!(
            decide_engine_tier(model_bytes_35b, 14 * gib, total_16gb, false),
            EngineTier::Tier2LargeGguf
        );

        // 4. Safetensors directory -> Tier 3 Stream
        assert_eq!(
            decide_engine_tier(model_bytes_9b, 12 * gib, total_16gb, true),
            EngineTier::Tier3LargeSafetensor
        );
    }

    #[test]
    fn test_engine_tier_labels() {
        assert_eq!(EngineTier::Tier1Fast.label(), "Leafcutter T1 Fast (CPU)");
        assert_eq!(EngineTier::Tier2LargeGguf.label(), "Leafcutter T2 Stream (GGUF)");
        assert_eq!(EngineTier::Tier3LargeSafetensor.label(), "Leafcutter T3 Stream (Safetensors)");
        assert_eq!(EngineTier::Tier4Gpu.label(), "Leafcutter T4 GPU (Vulkan/CUDA/Metal/Basalt/Magnitude)");
        assert_eq!(route_model(Path::new("/models/Qwen3.8-FN-NVFP4.basalt"), true).tier, EngineTier::Tier4Gpu);
    }

    #[test]
    fn test_provider_fallback_chain() {
        let mut chain = ProviderFallbackChain::new(
            ProviderKind::LlamaServer,
            vec![ProviderKind::NativeLeafcutter],
        );

        // 1. Initially resolves to primary (llama-server)
        let (p, is_probe) = chain.resolve_provider();
        assert_eq!(p, ProviderKind::LlamaServer);
        assert!(!is_probe);

        // 2. On failure, escalates to NativeLeafcutter with sticky override
        chain.record_failure(ProviderKind::LlamaServer, "Connection refused");
        let (p, is_probe) = chain.resolve_provider();
        assert_eq!(p, ProviderKind::NativeLeafcutter);
        assert!(!is_probe);
        assert_eq!(chain.consecutive_failures, 1);

        // 3. On success on fallback, resets back to primary
        chain.record_success(ProviderKind::NativeLeafcutter);
        let (p, is_probe) = chain.resolve_provider();
        assert_eq!(p, ProviderKind::LlamaServer);
        assert!(!is_probe);
        assert_eq!(chain.consecutive_failures, 0);

        // 4. Consecutive failure cooldown escalation
        chain.record_failure(ProviderKind::LlamaServer, "Err 1");
        chain.record_failure(ProviderKind::NativeLeafcutter, "Err 2");
        assert_eq!(chain.consecutive_failures, 2);
    }

    #[tokio::test]
    async fn test_query_tier1_stream_all_fail() {
        // Querying non-existent model on unreachable port should try chain and return clean Err
        let res = query_tier1_stream(
            "http://127.0.0.1:59999",
            "non-existent-model-12345.gguf",
            "hello",
            "",
            |_ttype, _token| {},
        ).await;

        assert!(res.is_err());
        let err_msg = res.unwrap_err().to_string();
        assert!(err_msg.contains("All providers in fallback chain failed"));
    }
}
