//! In-process Git & Release updater for Cynapse.
//!
//! Provides non-blocking remote version/commit polling and one-command `/update` execution.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use anyhow::{bail, Context, Result};

const DEFAULT_REPO_URL: &str = "https://github.com/Alartist40/cynapse-harness.git";
pub const LEAFCUTTER_REPO_URL: &str = "https://github.com/Alartist40/LeafcutterLLM.git";
pub const LEAFCUTTER_PREFIX: &str = "engine/leafcutter_core";
const LEAFCUTTER_SYNC_FILE: &str = ".leafcutter-upstream";
const LLAMA_CPP_REPO_URL: &str = "https://github.com/ggml-org/llama.cpp.git";

/// Returns the running AppImage path when launched from an AppImage bundle.
pub fn current_appimage_path() -> Option<PathBuf> {
    std::env::var("APPIMAGE")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
}

/// Update an AppImage in place by downloading the latest release artifact for the host arch.
fn execute_appimage_update<F>(appimage_path: &Path, mut progress: F) -> Result<String>
where
    F: FnMut(&str),
{
    let arch = std::env::consts::ARCH;
    let asset = match arch {
        "x86_64" => "cynapse-linux-x86_64.AppImage",
        "aarch64" => "cynapse-linux-aarch64.AppImage",
        other => bail!("Unsupported AppImage architecture: {}", other),
    };
    let url = format!("https://github.com/Alartist40/cynapse-harness/releases/latest/download/{}", asset);
    let tmp = appimage_path.with_extension("AppImage.new");
    progress(&format!("[1/3] Downloading latest {} from GitHub Releases...", asset));
    let status = Command::new("curl")
        .args(["-fSL", "-o"])
        .arg(&tmp)
        .arg(&url)
        .status()
        .context("Failed to run curl to download AppImage update")?;
    if !status.success() {
        let _ = std::fs::remove_file(&tmp);
        bail!("AppImage download failed (check internet connection or release URL: {})", url);
    }
    progress("[2/3] Replacing AppImage cleanly...");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o755))?;
    }
    std::fs::rename(&tmp, appimage_path)
        .with_context(|| format!("Failed to replace AppImage at {}", appimage_path.display()))?;
    progress("[3/3] AppImage updated successfully.");
    Ok(format!(
        "Updated AppImage at {}. Restart Cynapse to launch the new release.",
        appimage_path.display()
    ))
}

/// Query the remote HEAD commit SHA for a given git remote URL/name and branch.
fn ls_remote_head(repo_dir: &Path, remote: &str, branch: &str) -> Option<String> {
    let out = Command::new("git")
        .args(["ls-remote", remote, &format!("refs/heads/{}", branch)])
        .current_dir(repo_dir)
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let sha = String::from_utf8_lossy(&out.stdout)
        .split_whitespace()
        .next()
        .unwrap_or("")
        .to_string();
    if sha.is_empty() { None } else { Some(sha) }
}

/// Ensure the `leafcutter` git remote exists and points to `LEAFCUTTER_REPO_URL`.
fn ensure_leafcutter_remote(repo_dir: &Path) {
    let check = Command::new("git")
        .args(["remote", "get-url", "leafcutter"])
        .current_dir(repo_dir)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    if !check {
        let _ = Command::new("git")
            .args(["remote", "add", "leafcutter", LEAFCUTTER_REPO_URL])
            .current_dir(repo_dir)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
}

fn read_leafcutter_synced_sha(repo_dir: &Path) -> Option<String> {
    let s = std::fs::read_to_string(repo_dir.join(LEAFCUTTER_SYNC_FILE)).ok()?;
    let trimmed = s.trim();
    if trimmed.is_empty() { None } else { Some(trimmed.to_string()) }
}

fn write_leafcutter_synced_sha(repo_dir: &Path, sha: &str) {
    let _ = std::fs::write(repo_dir.join(LEAFCUTTER_SYNC_FILE), format!("{}\n", sha.trim()));
}

/// Resolves the active Cynapse git repository directory (`./` or `~/.cynapse/repo`),
/// so `/update` works regardless of what working directory the user launched `cynapse` from.
pub fn resolve_cynapse_repo_dir() -> PathBuf {
    if let Ok(cwd) = std::env::current_dir() {
        if cwd.join(".git").exists() && cwd.join("Cargo.toml").exists() {
            return cwd;
        }
    }
    if let Some(home) = dirs::home_dir() {
        let repo = home.join(".cynapse").join("repo");
        if repo.join(".git").exists() {
            return repo;
        }
        return repo;
    }
    PathBuf::from(".")
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ComponentUpdateStatus {
    pub name: String,
    pub current_commit: String,
    pub remote_commit: String,
    pub has_update: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdateInfo {
    pub current_commit: String,
    pub remote_commit: String,
    pub branch: String,
    pub remote_url: String,
    pub has_update: bool,
    pub engine_update: Option<ComponentUpdateStatus>,
}

impl UpdateInfo {
    pub fn summary(&self) -> String {
        let mut parts = Vec::new();
        if self.has_update {
            parts.push(format!(
                "cynapse-harness {} -> {}",
                &self.current_commit[..7.min(self.current_commit.len())],
                &self.remote_commit[..7.min(self.remote_commit.len())]
            ));
        }
        if let Some(ref eng) = self.engine_update {
            if eng.has_update {
                parts.push(format!(
                    "{} {} -> {}",
                    eng.name,
                    &eng.current_commit[..7.min(eng.current_commit.len())],
                    &eng.remote_commit[..7.min(eng.remote_commit.len())]
                ));
            }
        }
        if !parts.is_empty() {
            format!("Update available ({}). Run /update to install.", parts.join(" | "))
        } else {
            format!(
                "Up to date on '{}' ({})",
                self.branch,
                &self.current_commit[..7.min(self.current_commit.len())]
            )
        }
    }
}

/// Checks remote git repository (or GitHub Releases API for AppImage users) for updates.
pub fn check_for_updates(repo_dir: &Path) -> Result<Option<UpdateInfo>> {
    if current_appimage_path().is_some() {
        let out = Command::new("curl")
            .args([
                "-sS",
                "--max-time",
                "4",
                "https://api.github.com/repos/Alartist40/cynapse-harness/releases/latest",
            ])
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .output();
        if let Ok(o) = out {
            if o.status.success() {
                if let Ok(v) = serde_json::from_slice::<serde_json::Value>(&o.stdout) {
                    if let Some(tag) = v["tag_name"].as_str() {
                        let current = format!("v{}", env!("CARGO_PKG_VERSION"));
                        let has_update = tag != current;
                        return Ok(Some(UpdateInfo {
                            current_commit: current,
                            remote_commit: tag.to_string(),
                            branch: "release".into(),
                            remote_url: DEFAULT_REPO_URL.into(),
                            has_update,
                            engine_update: None,
                        }));
                    }
                }
            }
        }
        return Ok(None);
    }

    // 1. Get current branch
    let branch_out = Command::new("git")
        .args(["rev-parse", "--abbrev-ref", "HEAD"])
        .current_dir(repo_dir)
        .output()
        .context("Failed to query git branch")?;
    if !branch_out.status.success() {
        return Ok(None);
    }
    let branch = String::from_utf8_lossy(&branch_out.stdout).trim().to_string();

    // 2. Get local HEAD commit
    let local_head_out = Command::new("git")
        .args(["rev-parse", "HEAD"])
        .current_dir(repo_dir)
        .output()
        .context("Failed to query local HEAD")?;
    if !local_head_out.status.success() {
        return Ok(None);
    }
    let current_commit = String::from_utf8_lossy(&local_head_out.stdout).trim().to_string();

    // 3. Get remote URL
    let remote_url_out = Command::new("git")
        .args(["remote", "get-url", "origin"])
        .current_dir(repo_dir)
        .output()
        .context("Failed to query git remote")?;
    if !remote_url_out.status.success() {
        return Ok(None);
    }
    let remote_url = String::from_utf8_lossy(&remote_url_out.stdout).trim().to_string();

    // 4. Query remote HEAD for cynapse-harness
    let remote_commit = match ls_remote_head(repo_dir, "origin", &branch) {
        Some(c) => c,
        None => return Ok(None),
    };

    let harness_has_update = if current_commit == remote_commit {
        false
    } else {
        // If remote_commit is an ancestor of HEAD, local is ahead of remote, so no update needed
        let is_ancestor = Command::new("git")
            .args(["merge-base", "--is-ancestor", &remote_commit, "HEAD"])
            .current_dir(repo_dir)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map(|s| s.success())
            .unwrap_or(false);
        !is_ancestor
    };

    // 5. Query remote HEAD for LeafcutterLLM engine subtree (non-blocking best-effort)
    let engine_update = match (
        read_leafcutter_synced_sha(repo_dir),
        ls_remote_head(repo_dir, LEAFCUTTER_REPO_URL, "main"),
    ) {
        (Some(local_sha), Some(remote_sha)) => Some(ComponentUpdateStatus {
            name: "LeafcutterLLM".into(),
            has_update: local_sha != remote_sha,
            current_commit: local_sha,
            remote_commit: remote_sha,
        }),
        _ => None,
    };

    Ok(Some(UpdateInfo {
        current_commit,
        remote_commit,
        branch,
        remote_url,
        has_update: harness_has_update,
        engine_update,
    }))
}

/// Executes full zero-skill update sequence:
/// 1. Resolves or clones `~/.cynapse/repo`
/// 2. Pulls latest `main` cleanly (`fetch` + `reset --hard` fallback so users never hit merge conflicts)
/// 3. Rebuilds sovereign `llama-server` + `cynapse` release binary, installs to `~/.local/bin/cynapse`,
///    cleans legacy bloat, and runs `cynapse doctor --fix`.
pub fn execute_update<F>(repo_dir: &Path, mut progress: F) -> Result<String>
where
    F: FnMut(&str),
{
    if let Some(appimage) = current_appimage_path() {
        return execute_appimage_update(&appimage, progress);
    }

    let target_repo = if repo_dir.join(".git").exists() && repo_dir.join("Cargo.toml").exists() {
        repo_dir.to_path_buf()
    } else {
        resolve_cynapse_repo_dir()
    };

    if !target_repo.join(".git").exists() {
        progress("[1/4] Downloading Cynapse repository to ~/.cynapse/repo...");
        if let Some(parent) = target_repo.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let clone_out = Command::new("git")
            .args(["clone", "--depth", "1", DEFAULT_REPO_URL])
            .arg(&target_repo)
            .output()
            .context("Failed to clone Cynapse repository")?;
        if !clone_out.status.success() {
            bail!("Git clone failed: {}", String::from_utf8_lossy(&clone_out.stderr).trim());
        }
    } else {
        progress("[1/4] Checking repository & syncing latest origin/main...");
        let branch_out = Command::new("git")
            .args(["rev-parse", "--abbrev-ref", "HEAD"])
            .current_dir(&target_repo)
            .output()
            .context("Failed to query git branch")?;
        let branch = String::from_utf8_lossy(&branch_out.stdout).trim().to_string();
        let branch = if branch.is_empty() || branch == "HEAD" { "main".to_string() } else { branch };

        let fetch_out = Command::new("git")
            .args(["fetch", "origin", &branch])
            .current_dir(&target_repo)
            .output()
            .context("Failed to fetch updates from origin")?;
        if !fetch_out.status.success() {
            bail!("Git fetch failed (check internet connection): {}", String::from_utf8_lossy(&fetch_out.stderr).trim());
        }

        let remote_ref = format!("origin/{}", branch);
        let pull_ok = Command::new("git")
            .args(["pull", "--ff-only", "origin", &branch])
            .current_dir(&target_repo)
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false);
        if !pull_ok {
            progress("[1/4] Resolving diverged local state cleanly against origin...");
            let reset_out = Command::new("git")
                .args(["reset", "--hard", &remote_ref])
                .current_dir(&target_repo)
                .output()
                .context("Failed to reset to remote branch")?;
            if !reset_out.status.success() {
                bail!("Git sync failed: {}", String::from_utf8_lossy(&reset_out.stderr).trim());
            }
        }
    }

    // Sync LeafcutterLLM engine subtree if upstream has new commits
    ensure_leafcutter_remote(&target_repo);
    if let Some(remote_lc) = ls_remote_head(&target_repo, "leafcutter", "main") {
        let local_lc = read_leafcutter_synced_sha(&target_repo);
        if local_lc.as_deref() != Some(remote_lc.as_str()) {
            progress(&format!(
                "[1/4] Syncing LeafcutterLLM engine subtree ({})...",
                &remote_lc[..7.min(remote_lc.len())]
            ));
            let fetch_lc = Command::new("git")
                .args(["fetch", "leafcutter", "main"])
                .current_dir(&target_repo)
                .output();
            if fetch_lc.map(|o| o.status.success()).unwrap_or(false) {
                let pull_lc = Command::new("git")
                    .args([
                        "subtree",
                        "pull",
                        "--prefix",
                        LEAFCUTTER_PREFIX,
                        "leafcutter",
                        "main",
                        "--squash",
                        "-m",
                        "chore(engine): sync LeafcutterLLM upstream",
                    ])
                    .current_dir(&target_repo)
                    .output();
                if pull_lc.map(|o| o.status.success()).unwrap_or(false) {
                    write_leafcutter_synced_sha(&target_repo, &remote_lc);
                    progress("[1/4] LeafcutterLLM subtree updated.");
                } else {
                    progress("[1/4] LeafcutterLLM subtree skipped (local edits or up to date).");
                }
            }
        } else {
            progress("[1/4] LeafcutterLLM engine already up to date.");
        }
    }

    // Check upstream llama.cpp status cleanly (non-fatal if offline or vendored copy)
    let llama_dir = target_repo.join("engine/leafcutter_core/rust/llama.cpp");
    if llama_dir.exists() {
        if let Some(remote_llama) = ls_remote_head(&target_repo, LLAMA_CPP_REPO_URL, "master") {
            let short = &remote_llama[..7.min(remote_llama.len())];
            if llama_dir.join(".git").exists() {
                progress(&format!("[1/4] Pulling upstream llama.cpp ({})...", short));
                let _ = Command::new("git")
                    .args(["pull", "--ff-only", LLAMA_CPP_REPO_URL, "master"])
                    .current_dir(&llama_dir)
                    .output();
            } else {
                progress(&format!("[1/4] Upstream llama.cpp master at {} (vendored copy).", short));
            }
        }
    }

    // Remote-user auto-debloat: remove legacy directories/symlinks removed in newer releases
    progress("[2/4] Debloating legacy artifacts & broken symlinks...");
    for legacy in ["scratch", "output", "scripts", "crates", "ascii-art.txt"] {
        let p = target_repo.join(legacy);
        if p.is_dir() {
            let _ = std::fs::remove_dir_all(&p);
        } else if p.is_file() {
            let _ = std::fs::remove_file(&p);
        }
    }
    if let Ok(target) = std::fs::read_link(target_repo.join("bin/llama-server")) {
        if target.to_string_lossy().to_lowercase().contains("ollama") {
            let _ = std::fs::remove_file(target_repo.join("bin/llama-server"));
        }
    }

    progress("[2/4] Updating sovereign engine & rebuilding release binary (streaming)...");
    let install_sh = target_repo.join("install.sh");
    let mut cmd = if install_sh.exists() {
        let mut c = Command::new("bash");
        c.arg(&install_sh);
        c
    } else {
        let mut c = Command::new("cargo");
        c.args(["build", "--release", "--bin", "cynapse"]);
        c
    };
    cmd.current_dir(&target_repo)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    let mut child = cmd.spawn().context("Failed to launch updater build process")?;
    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    let (line_tx, line_rx) = std::sync::mpsc::channel::<String>();
    if let Some(out) = stdout {
        let tx = line_tx.clone();
        std::thread::spawn(move || {
            use std::io::{BufRead, BufReader};
            for l in BufReader::new(out).lines().flatten() {
                let t = l.trim().to_string();
                if !t.is_empty() {
                    let _ = tx.send(t);
                }
            }
        });
    }
    if let Some(err) = stderr {
        let tx = line_tx.clone();
        std::thread::spawn(move || {
            use std::io::{BufRead, BufReader};
            for l in BufReader::new(err).lines().flatten() {
                let t = l.trim().to_string();
                if !t.is_empty() {
                    let _ = tx.send(t);
                }
            }
        });
    }
    drop(line_tx);
    for line in line_rx {
        let is_noise = line.contains("^~~~")
            || line.contains("/llama.cpp/")
            || line.starts_with('|')
            || line.chars().next().is_some_and(|c| c.is_ascii_digit()) && line.contains(" | ")
            || line.starts_with("note:")
            || line.starts_with("warning:");
        if is_noise {
            continue;
        }
        let short: String = line.chars().take(76).collect();
        let label = if short.contains("Configuring") || short.contains("cmake") {
            format!("[2/4] Configuring llama.cpp (CMake): {}", short)
        } else if short.contains("llama-server") || short.contains("Linking CXX") {
            format!("[2/4] Compiling llama-server: {}", short)
        } else if short.contains("Compiling ") || short.contains("Finished ") {
            format!("[2/4] Building Cynapse: {}", short)
        } else {
            format!("[2/4] {}", short)
        };
        progress(&label);
    }
    let status = child.wait().context("Failed waiting for updater build")?;
    if !status.success() {
        bail!("Updater build failed with exit code {:?}", status.code());
    }

    let bin_path = target_repo.join("target").join("release").join("cynapse");
    if !bin_path.exists() {
        bail!("Build completed but binary not found at {:?}", bin_path);
    }

    progress("[3/4] Installing updated binary to ~/.local/bin/cynapse...");
    if let Some(home) = dirs::home_dir() {
        let local_bin = home.join(".local").join("bin");
        let _ = std::fs::create_dir_all(&local_bin);
        let dest = local_bin.join("cynapse");
        let _ = std::fs::remove_file(&dest);
        std::fs::copy(&bin_path, &dest)
            .with_context(|| format!("Failed to install binary to {}", dest.display()))?;
    }

    progress("[4/4] Running self-healing Doctor & cleanup...");
    let _ = Command::new(&bin_path)
        .args(["doctor", "--fix"])
        .current_dir(&target_repo)
        .output();

    let head_out = Command::new("git")
        .args(["rev-parse", "--short", "HEAD"])
        .current_dir(&target_repo)
        .output()
        .ok();
    let head_hash = head_out
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_else(|| "latest".into());

    Ok(format!("Cynapse updated & self-healed at commit {} (~/.local/bin/cynapse). Restart Cynapse to use the new version.", head_hash))
}

/// Export a self-contained offline portable bundle (`cynapse` + `llama-server` + `lib/` + model + `dendrite.db` + `run.sh`).
pub fn export_portable_bundle(model_path: &Path, out_dir: &Path) -> Result<String> {
    if !model_path.exists() {
        bail!("Model file not found: {}", model_path.display());
    }
    std::fs::create_dir_all(out_dir.join("bin"))?;
    std::fs::create_dir_all(out_dir.join("lib"))?;
    std::fs::create_dir_all(out_dir.join("models"))?;
    std::fs::create_dir_all(out_dir.join("data"))?;

    if let Ok(exe) = std::env::current_exe() {
        std::fs::copy(&exe, out_dir.join("bin").join("cynapse"))?;
    }
    for cand in [Path::new("./bin/llama-server"), Path::new("~/.cynapse/bin/llama-server")] {
        if cand.is_file() {
            std::fs::copy(cand, out_dir.join("bin").join("llama-server"))?;
            break;
        }
    }
    if let Ok(rd) = std::fs::read_dir("./lib") {
        for e in rd.flatten() {
            let p = e.path();
            if p.is_file() {
                if let Some(name) = p.file_name() {
                    let _ = std::fs::copy(&p, out_dir.join("lib").join(name));
                }
            }
        }
    }
    let model_name = model_path.file_name().unwrap_or_default();
    std::fs::copy(model_path, out_dir.join("models").join(model_name))?;
    if Path::new("data/dendrite.db").is_file() {
        let _ = std::fs::copy("data/dendrite.db", out_dir.join("data").join("dendrite.db"));
    }
    let run_sh = format!(
        "#!/usr/bin/env bash\ncd \"$(dirname \"$0\")\"\nexport LD_LIBRARY_PATH=\"$PWD/lib:${{LD_LIBRARY_PATH:-}}\"\nexport PATH=\"$PWD/bin:$PATH\"\nexec ./bin/cynapse run \"./models/{}\"\n",
        model_name.to_string_lossy()
    );
    std::fs::write(out_dir.join("run.sh"), run_sh)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(out_dir.join("run.sh"), std::fs::Permissions::from_mode(0o755));
    }
    Ok(format!("Exported offline portable bundle to {} (run ./run.sh)", out_dir.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_update_info_summary() {
        let info = UpdateInfo {
            current_commit: "abc12345".into(),
            remote_commit: "def67890".into(),
            branch: "main".into(),
            remote_url: "https://github.com/Alartist40/cynapse-harness.git".into(),
            has_update: true,
            engine_update: None,
        };
        assert!(info.summary().contains("Update available"));
        assert!(info.summary().contains("cynapse-harness"));
        assert!(info.summary().contains("/update"));

        let engine_only = UpdateInfo {
            current_commit: "abc12345".into(),
            remote_commit: "abc12345".into(),
            branch: "main".into(),
            remote_url: "https://github.com/Alartist40/cynapse-harness.git".into(),
            has_update: false,
            engine_update: Some(ComponentUpdateStatus {
                name: "LeafcutterLLM".into(),
                current_commit: "11111111".into(),
                remote_commit: "22222222".into(),
                has_update: true,
            }),
        };
        assert!(engine_only.summary().contains("LeafcutterLLM"));
        assert!(engine_only.summary().contains("Update available"));

        let current = UpdateInfo {
            current_commit: "abc12345".into(),
            remote_commit: "abc12345".into(),
            branch: "main".into(),
            remote_url: "https://github.com/Alartist40/cynapse-harness.git".into(),
            has_update: false,
            engine_update: None,
        };
        assert!(current.summary().contains("Up to date"));
    }
}
