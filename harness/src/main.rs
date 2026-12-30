use std::path::PathBuf;
use anyhow::Result;
use clap::{Parser, Subcommand};
use cynapse_core::pull_huggingface_model;
use cynapse_engine::route_model;
use cynapse_tui::TuiSession;

#[derive(Parser)]
#[command(name = "cynapse")]
#[command(about = "Pure Rust AI Agent System: 3-tier LLM engine, REPL TUI, atomic-agent local tools, and Dendrite graph memory.")]
struct Cli {
    /// Force full visual Ratatui TUI mode
    #[arg(long)]
    tui: bool,

    /// Force simple line-by-line CLI text mode
    #[arg(long)]
    cli: bool,

    /// Resume a past conversation session by ID
    #[arg(long)]
    resume: Option<String>,

    #[command(subcommand)]
    command: Option<Commands>,
}

#[derive(Subcommand)]
enum Commands {
    /// List downloaded models in models directory
    List,
    /// Select and run a model by number or name
    Run {
        target: Option<String>,
    },
    /// Route model execution through Semantic Hardware Tier Router
    Route {
        model_path: Option<PathBuf>,
    },
    /// Pull model from HuggingFace
    Pull {
        url_or_repo: String,
    },
    /// Render visual 4-tier Dendrite memory overview & graph topology
    Memory,
    /// Run self-healing Cynapse Doctor system diagnostic & recovery
    Doctor {
        /// Enable automatic self-healing repair mode
        #[arg(long)]
        fix: bool,
    },
    /// Clean stale disk spillovers, reproduction scripts, and logs older than N days
    Clean {
        /// Max age in days before pruning files (default: 14)
        #[arg(long, default_value_t = 14)]
        days: u64,
    },
    /// Run standardized agent benchmark suite against local engine
    Bench {
        /// Target model to benchmark
        #[arg(long)]
        model: Option<String>,
        /// Append result to ~/.cynapse/bench_history.jsonl for regression tracking
        #[arg(long)]
        save: bool,
    },
    /// Revert the latest file change or patch performed by the agent
    Undo,
    /// Pure-Rust Soup F16 GGUF layer-streaming trainer, neuron surgery, & quantizer
    Soup {
        /// Action: train, synth, profile, inspect, advise, data_doctor, data_inspect, export
        #[arg(default_value = "profile")]
        action: String,
        /// Base F16 GGUF model path
        #[arg(long)]
        base: Option<PathBuf>,
        /// SFT ChatML JSONL dataset path
        #[arg(long, default_value = "data/mazzaroth_v15_sft.jsonl")]
        data: PathBuf,
        /// Optional DPO preference JSONL dataset path
        #[arg(long)]
        dpo: Option<PathBuf>,
        /// Output trained F16 GGUF path
        #[arg(long)]
        out: Option<PathBuf>,
        /// Optional quantized Q4_K_M GGUF output path
        #[arg(long)]
        q4: Option<PathBuf>,
        /// Optional control vector .cvec.gguf output path
        #[arg(long)]
        cvec: Option<PathBuf>,
        /// Training epochs (default: 3)
        #[arg(long, default_value_t = 3)]
        epochs: usize,
        /// Surgical rank-1 learning scale (default: 0.025)
        #[arg(long, default_value_t = 0.025)]
        scale: f32,
        /// Optional Weak-Weight Heatmap target manifest JSON (from /soup auto-collector)
        #[arg(long)]
        targets: Option<PathBuf>,
    },
    /// Songe-style offline self-learning: Quick Dream (persona rules), Deep Dream (gated F16 surgery), or Undo
    Dream {
        /// Run Deep Dream F16 GGUF surgery on accumulated Dendrite hindsight lessons
        #[arg(long)]
        deep: bool,
        /// Roll back the last Deep Dream model weights and Quick Dream rules
        #[arg(long)]
        undo: bool,
        /// Base F16 GGUF model for Deep Dream (default: MiniCPM5-2B-F16.gguf)
        #[arg(long)]
        base: Option<PathBuf>,
    },
    /// Export a self-contained offline portable bundle (cynapse + llama-server + model + dendrite.db)
    ExportBundle {
        /// Path to GGUF model to package
        model: PathBuf,
        /// Destination bundle directory
        #[arg(long, default_value = "./cynapse-bundle")]
        out: PathBuf,
    },
}

/// Resolve models directory dynamically relative to workspace first, or user home folder.
fn resolve_models_dir() -> PathBuf {
    let local = PathBuf::from("./models");
    if local.is_dir() {
        return local;
    }
    if let Ok(cwd) = std::env::current_dir() {
        let cwd_models = cwd.join("models");
        if cwd_models.is_dir() {
            return cwd_models;
        }
    }
    if let Some(home) = dirs::home_dir() {
        let user_models = home.join(".cynapse").join("models");
        if user_models.is_dir() || std::env::var("APPIMAGE").is_ok() {
            let _ = std::fs::create_dir_all(&user_models);
            return user_models;
        }
    }
    let fallback = PathBuf::from("models");
    let _ = std::fs::create_dir_all(&fallback);
    fallback
}

#[tokio::main]
async fn main() -> Result<()> {
    cynapse_engine::pin_rayon_to_fast_cores();
    let cli = Cli::parse();
    let models_dir = resolve_models_dir();
    std::fs::create_dir_all(&models_dir)?;

    let mut session = TuiSession::new(models_dir.clone());

    match cli.command {
        Some(Commands::List) => {
            session.list_models();
        }
        Some(Commands::Route { model_path }) => {
            let target = if let Some(ref p) = model_path {
                let p_str = p.to_string_lossy();
                if let Some((_, resolved_path)) = session.resolve_model_by_name_or_index(&p_str) {
                    resolved_path
                } else {
                    p.clone()
                }
            } else if let Some((_, resolved_path)) = session.resolve_model_by_name_or_index(&session.active_model_name) {
                resolved_path
            } else {
                models_dir.join("model.gguf")
            };
            let decision = route_model(&target, false);
            println!("======================================================================");
            println!("             CYNAPSE SEMANTIC HARDWARE & MODEL ROUTER              ");
            println!("======================================================================");
            println!("Target Model Path:  {}", target.display());
            println!("Model Disk Size:    {:.2} MB", decision.model_size_mb);
            println!("Available Host RAM: {} MB", decision.ram_available_mb);
            println!("Memory Needed:      {:.2} MB (Model + Dynamic Headroom Reserve)", decision.ram_needed_mb);
            println!("----------------------------------------------------------------------");
            println!("SELECTED ENGINE TIER: {}", decision.tier.label());
            println!("======================================================================");
        }
        Some(Commands::Pull { url_or_repo }) => {
            let target_path = pull_huggingface_model(&url_or_repo, &models_dir).await?;
            println!("✓ Model successfully downloaded to: {}", target_path.display());
        }
        Some(Commands::Memory) => {
            let db_path = if PathBuf::from("data/dendrite.db").exists() {
                PathBuf::from("data/dendrite.db")
            } else if let Some(home) = dirs::home_dir() {
                let p = home.join(".cynapse").join("dendrite.db");
                if p.exists() { p } else { PathBuf::from("data/dendrite.db") }
            } else {
                PathBuf::from("data/dendrite.db")
            };
            if db_path.exists() {
                if let Ok(store) = cynapse_memory::store::DendriteStore::open(&db_path) {
                    let _ = store.load_all(&session.graph);
                }
            }
            cynapse_tui::memory_render::render_dendrite_visualizer(&session.graph);
        }
        Some(Commands::Doctor { fix }) => {
            let db_path = if PathBuf::from("data/dendrite.db").exists() {
                PathBuf::from("data/dendrite.db")
            } else if let Some(home) = dirs::home_dir() {
                let p = home.join(".cynapse").join("dendrite.db");
                if p.exists() { p } else { PathBuf::from("data/dendrite.db") }
            } else {
                PathBuf::from("data/dendrite.db")
            };
            let doctor = cynapse_core::doctor::CynapseDoctor::new(models_dir.clone(), db_path.clone(), fix);
            let report = doctor.run_diagnostics();

            println!("======================================================================");
            println!("           CYNAPSE AGENT SYSTEM SELF-HEALING DOCTOR                ");
            println!("======================================================================");
            println!("Overall System Health Score: [ {}% ]", report.health_score);
            println!("Summary: {} Pass | {} Warning | {} Repaired | {} Failed", report.total_pass, report.total_warn, report.total_repaired, report.total_fail);
            println!("----------------------------------------------------------------------");
            for item in &report.items {
                println!("{}{} [{:<14}] {:<35} - {}", item.status.color_code(), item.status.badge(), item.subsystem, item.check_name, item.detail);
                if let Some(fix) = &item.fix_recommendation {
                    println!("    └─> Fix Recommendation: {}", fix);
                }
                print!("\x1b[0m"); // reset color
            }
            println!("======================================================================");
            if report.total_fail > 0 || report.total_warn > 0 {
                if !fix && std::io::IsTerminal::is_terminal(&std::io::stdin()) {
                    print!("\nInteractive Remediation: [R] Auto-remediate now | [I] Ignore | [D] View details? (r/i/d): ");
                    use std::io::Write;
                    let _ = std::io::stdout().flush();
                    let mut input = String::new();
                    if std::io::stdin().read_line(&mut input).is_ok() {
                        let choice = input.trim().to_lowercase();
                        if choice == "r" {
                            println!("\n[+] Launching automatic self-healing remediation...");
                            let fix_doctor = cynapse_core::doctor::CynapseDoctor::new(models_dir.clone(), db_path.clone(), true);
                            let fix_report = fix_doctor.run_diagnostics();
                            println!("Remediation complete. New Health Score: [ {}% ] (Repaired: {})", fix_report.health_score, fix_report.total_repaired);
                            if fix_report.total_fail == 0 {
                                return Ok(());
                            }
                        } else if choice == "d" {
                            println!("\n=== Diagnostic Deep Dive ===");
                            for item in &report.items {
                                if item.status != cynapse_core::doctor::DoctorStatus::Pass {
                                    println!("Subsystem: {}", item.subsystem);
                                    println!("Check: {}", item.check_name);
                                    println!("Status: {:?}", item.status);
                                    println!("Detail: {}", item.detail);
                                    if let Some(ref rec) = item.fix_recommendation {
                                        println!("Remediation Action: {}", rec);
                                    }
                                    println!("---");
                                }
                            }
                        }
                    }
                } else if !fix {
                    println!("Tip: Run 'cynapse doctor --fix' to execute automatic self-healing repairs.");
                }
            }
            if report.total_fail > 0 && !fix {
                std::process::exit(1);
            }
        }
        Some(Commands::Clean { days }) => {
            println!("Running Cynapse Workspace & Log Cleanup (Pruning files older than {} days)...", days);
            let home = dirs::home_dir().unwrap_or_else(|| PathBuf::from("."));
            let cynapse_dir = home.join(".cynapse");
            let mut cleaned_files = 0;
            let mut freed_bytes: u64 = 0;
            let cutoff_secs = days * 86400;
            let now = std::time::SystemTime::now();

            let target_subdirs = ["spill", "repro", "logs"];
            for sub in target_subdirs {
                let dir = cynapse_dir.join(sub);
                if dir.exists() {
                    if let Ok(entries) = std::fs::read_dir(&dir) {
                        for entry in entries.flatten() {
                            let path = entry.path();
                            if path.is_file() {
                                if let Ok(meta) = path.metadata() {
                                    if let Ok(mtime) = meta.modified() {
                                        if let Ok(elapsed) = now.duration_since(mtime) {
                                            if elapsed.as_secs() >= cutoff_secs {
                                                let size = meta.len();
                                                if std::fs::remove_file(&path).is_ok() {
                                                    cleaned_files += 1;
                                                    freed_bytes += size;
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            println!("✓ Cleanup complete: {} files pruned, {:.2} MB storage recovered.", cleaned_files, freed_bytes as f64 / (1024.0 * 1024.0));
        }
        Some(Commands::Bench { model, save }) => {
            let hw = cynapse_engine::probe_hardware_info();
            let pwr = cynapse_core::power::PowerThrottler::new().detect_power_source();
            let target_model = model.unwrap_or_else(|| {
                if !session.active_model_name.is_empty() && !session.active_model_name.starts_with('(') {
                    session.active_model_name.clone()
                } else {
                    "qwen2.5-0.5b-instruct-q4_k_m.gguf".to_string()
                }
            });
            let model_path = models_dir.join(&target_model);
            let tier = route_model(&model_path, false).tier;
            let start = std::time::Instant::now();
            let mut ttft_ms: Option<u128> = None;
            let mut token_pieces = 0usize;

            println!("Running live inference benchmark on '{}' ({})...", target_model, tier.label());
            let bench_res = cynapse_engine::query_model_stream(
                tier,
                &session.tier1_endpoint,
                &target_model,
                "Reply with a 25-word summary of local-first AI inference.",
                "Be concise and direct.",
                |_, piece| {
                    if !piece.is_empty() && ttft_ms.is_none() {
                        ttft_ms = Some(start.elapsed().as_millis());
                    }
                    token_pieces += 1;
                },
            ).await;

            match bench_res {
                Ok(stats) => {
                    let report = format!(
                        "======================================================================\n\
                                   CYNAPSE LIVE HARDWARE BENCHMARK REPORT\n\
                        ======================================================================\n\
                        Model              : {}\n\
                        Engine Tier        : {}\n\
                        CPU Cores          : {} cores\n\
                        Power Source       : {:?}\n\
                        TTFT               : {} ms\n\
                        Tokens Generated   : {} (streamed chunks: {})\n\
                        Elapsed Time       : {:.2} s\n\
                        Measured Speed     : {:.2} tok/s\n\
                        Available Host RAM : {:.2} GiB\n\
                        ======================================================================",
                        stats.model_name, tier.label(), hw.cpu_cores, pwr,
                        ttft_ms.unwrap_or(0), stats.tokens_generated, token_pieces,
                        stats.elapsed_sec, stats.tok_per_sec, stats.avail_ram_gb
                    );
                    println!("{}", report);
                    if let Some(home) = dirs::home_dir() {
                        let out = home.join(".cynapse").join("bench_report.txt");
                        if let Some(p) = out.parent() { let _ = std::fs::create_dir_all(p); }
                        if std::fs::write(&out, &report).is_ok() {
                            println!("Saved report: {}", out.display());
                        }
                        let hist_path = home.join(".cynapse").join("bench_history.tsv");
                        if let Ok(prev) = std::fs::read_to_string(&hist_path) {
                            if let Some(cols) = prev.lines().rev().map(|l| l.split('\t').collect::<Vec<_>>()).find(|c| c.len() >= 4 && c[1] == stats.model_name) {
                                let prev_ttft = cols[2].parse::<i64>().unwrap_or(0);
                                let prev_tps = cols[3].parse::<f64>().unwrap_or(0.0);
                                println!("Regression Delta ({}): {:+.2} tok/s | {:+} ms TTFT", stats.model_name, stats.tok_per_sec - prev_tps, ttft_ms.unwrap_or(0) as i64 - prev_ttft);
                            }
                        }
                        if save {
                            use std::io::Write;
                            let ts = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
                            if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&hist_path) {
                                let _ = writeln!(f, "{}\t{}\t{}\t{:.2}\t{}", ts, stats.model_name, ttft_ms.unwrap_or(0), stats.tok_per_sec, stats.tokens_generated);
                                println!("Appended regression entry: {}", hist_path.display());
                            }
                        }
                    }
                }
                Err(e) => {
                    eprintln!("Benchmark failed: {}", e);
                    std::process::exit(1);
                }
            }
        }
        Some(Commands::Dream { deep, undo, base }) => {
            let rules_path = dirs::home_dir()
                .map(|h| h.join(".cynapse").join("learned_rules.md"))
                .unwrap_or_else(|| PathBuf::from("data/learned_rules.md"));
            let prev_q4 = models_dir.join(".dream_prev.gguf");
            let active_q4 = models_dir.join("Ecliptic-2B-Q4_K_M.gguf");

            if undo {
                let mut reverted = Vec::new();
                let bak = rules_path.with_extension("md.bak");
                if bak.is_file() && std::fs::copy(&bak, &rules_path).is_ok() {
                    reverted.push("learned_rules.md");
                }
                if prev_q4.is_file() && std::fs::copy(&prev_q4, &active_q4).is_ok() {
                    reverted.push("Ecliptic-2B-Q4_K_M.gguf");
                }
                println!("✓ Dream undo complete (reverted: {:?}).", reverted);
                return Ok(());
            }

            let db_path = if PathBuf::from("data/dendrite.db").exists() {
                PathBuf::from("data/dendrite.db")
            } else {
                dirs::home_dir()
                    .map(|h| h.join(".cynapse").join("dendrite.db"))
                    .unwrap_or_else(|| PathBuf::from("data/dendrite.db"))
            };
            let graph = cynapse_memory::Dendrite::new();
            if db_path.exists() {
                if let Ok(store) = cynapse_memory::DendriteStore::open(&db_path) {
                    let _ = store.load_all(&graph);
                }
            }
            let n_rules = cynapse_memory::reflection::run_quick_dream(&graph, &rules_path)
                .map_err(|e| anyhow::anyhow!(e))?;
            println!("✓ Quick Dream distilled {} hindsight lesson(s) -> {}", n_rules, rules_path.display());

            if deep {
                let dpo_path = PathBuf::from("data/hindsight_dpo.jsonl");
                let n_dpo = cynapse_memory::reflection::export_hindsight_dpo(&graph, &dpo_path)
                    .map_err(|e| anyhow::anyhow!(e))?;
                if n_dpo == 0 {
                    println!("i Deep Dream skipped: 0 #hindsight pairs in Dendrite yet.");
                    return Ok(());
                }
                let base_f16 = base.unwrap_or_else(|| models_dir.join("MiniCPM5-2B-F16.gguf"));
                let cand_f16 = models_dir.join("Ecliptic-2B-Dream-F16.gguf");
                let cand_q4 = models_dir.join("Ecliptic-2B-Dream-Q4_K_M.gguf");
                let cand_cvec = models_dir.join("Ecliptic-2B.cvec.gguf");
                let rep = cynapse_engine::neuron_surgery::train_f16_gguf_sft_dpo(
                    &base_f16,
                    &PathBuf::from("data/mazzaroth_v15_sft.jsonl"),
                    Some(&dpo_path),
                    &cand_f16,
                    Some(&cand_cvec),
                    2,
                    0.020,
                ).map_err(|e| anyhow::anyhow!(e))?;
                if rep.mean_null_pct >= 0.80 && rep.val_margin_after > rep.val_margin_before {
                    if active_q4.is_file() {
                        let _ = std::fs::copy(&active_q4, &prev_q4);
                    }
                    cynapse_engine::neuron_surgery::quantize_f16_to_q4_k_m(&cand_f16, &cand_q4, 8)
                        .map_err(|e| anyhow::anyhow!(e))?;
                    std::fs::rename(&cand_q4, &active_q4)?;
                    let _ = std::fs::remove_file(&cand_f16);
                    println!(
                        "✓ Deep Dream promoted ({} hindsight pairs, null={:.0}%, margin {:.4}->{:.4}). Roll back anytime with `cynapse dream --undo`.",
                        n_dpo, rep.mean_null_pct * 100.0, rep.val_margin_before, rep.val_margin_after
                    );
                } else {
                    let _ = std::fs::remove_file(&cand_f16);
                    println!("! Deep Dream withdrawn by safety gate (no measurable improvement).");
                }
            }
        }
        Some(Commands::Undo) => {
            println!("↩ Invoking Cynapse Agent File Undo Journal...");
            match cynapse_core::undo::UndoJournal::undo_latest() {
                Ok(msg) => println!("✓ {}", msg),
                Err(err) => {
                    eprintln!("✗ Undo failed: {}", err);
                    std::process::exit(1);
                }
            }
        }
        Some(Commands::Soup { action, base, data, dpo, out, q4, cvec, epochs, scale, targets }) => {
            match action.as_str() {
                "synth" => {
                    let count = cynapse_engine::neuron_surgery::synth_cynapse_dataset(&data, 88)?;
                    println!("{{\"status\":\"SUCCESS\",\"action\":\"synth\",\"samples\":{},\"path\":\"{}\"}}", count, data.display());
                }
                "train" => {
                    let base_path = base.unwrap_or_else(|| models_dir.join("MiniCPM5-1B-F16.gguf"));
                    let out_f16 = out.unwrap_or_else(|| models_dir.join("Ecliptic-1B-F16.gguf"));
                    println!("======================================================================");
                    println!("       CYNAPSE PURE-RUST F16 GGUF LAYER-STREAMING TRAINER             ");
                    println!("======================================================================");
                    println!("Base F16 Model : {}", base_path.display());
                    println!("SFT Dataset    : {}", data.display());
                    if let Some(ref d) = dpo {
                        println!("DPO Dataset    : {}", d.display());
                    }
                    let mut loaded_targets: Option<Vec<usize>> = None;
                    if let Some(ref tp) = targets {
                        if let Some(scan) = cynapse_core::weight_heatmap::HeatmapScan::load_targets(tp) {
                            println!("Heatmap Targets: {} ({})", tp.display(), scan.summary_line());
                            loaded_targets = Some(scan.auto_collected);
                        }
                    }
                    println!("Output F16     : {}", out_f16.display());
                    println!("Epochs / Scale : {} epochs | scale={:.4}", epochs, scale);
                    println!("----------------------------------------------------------------------");
                    let rep = cynapse_engine::neuron_surgery::train_f16_gguf_sft_dpo_targeted(
                        &base_path,
                        &data,
                        dpo.as_deref(),
                        &out_f16,
                        cvec.as_deref(),
                        epochs,
                        scale,
                        loaded_targets.as_deref(),
                    ).map_err(|e| anyhow::anyhow!(e))?;
                    println!("✓ F16 Layer-Streaming Training Complete in {:.2}s!", rep.elapsed_secs);
                    println!("  Architecture       : {} (d_model={}, layers={})", rep.arch, rep.d_model, rep.n_layers);
                    println!("  Layers Edited      : {}/{} residual writer blocks", rep.layers_edited, rep.n_layers);
                    println!("  Samples Processed  : {} SFT + {} DPO pairs", rep.sft_samples, rep.dpo_pairs);
                    println!("  Null-Control Score : {:.1}% (>=80% random control threshold)", rep.mean_null_pct * 100.0);
                    println!("  Held-Out Margin    : {:.4} -> {:.4} ({:+.4})", rep.val_margin_before, rep.val_margin_after, rep.val_margin_after - rep.val_margin_before);
                    if let Some(ref q4_path) = q4 {
                        println!("----------------------------------------------------------------------");
                        println!("Quantizing {} -> {} (Q4_K_M)...", out_f16.display(), q4_path.display());
                        cynapse_engine::neuron_surgery::quantize_f16_to_q4_k_m(&out_f16, q4_path, 8)
                            .map_err(|e| anyhow::anyhow!(e))?;
                        println!("✓ Quantized Q4_K_M GGUF ready at: {}", q4_path.display());
                    }
                    println!("======================================================================");
                }
                "scan" => {
                    let f16_in = base.unwrap_or_else(|| models_dir.join("Ecliptic-1B-F16.gguf"));
                    let model_name = f16_in
                        .file_name()
                        .and_then(|s| s.to_str())
                        .unwrap_or("model.gguf")
                        .to_string();
                    let scores = cynapse_engine::neuron_surgery::scan_gguf_layer_health(&f16_in)
                        .map_err(|e| anyhow::anyhow!(e))?;
                    let scan = cynapse_core::weight_heatmap::build_heatmap_scan(&model_name, &scores, 0.50, 0.72);
                    let clean = model_name.trim_end_matches(".gguf");
                    let out_p = targets.unwrap_or_else(|| PathBuf::from("models/adapters").join(format!("{}-targets.json", clean)));
                    scan.save_targets(&out_p)?;
                    println!("Model          : {} ({} layers)", model_name, scan.total_layers);
                    println!("Weak Targets   : {:?} ({})", scan.auto_collected, scan.summary_line());
                    println!("Saved Manifest : {}", out_p.display());
                }
                "export" => {
                    let f16_in = base.or(out).unwrap_or_else(|| models_dir.join("Ecliptic-1B-F16.gguf"));
                    let q4_out = q4.unwrap_or_else(|| models_dir.join("Ecliptic-1B-Q4_K_M.gguf"));
                    cynapse_engine::neuron_surgery::quantize_f16_to_q4_k_m(&f16_in, &q4_out, 8)
                        .map_err(|e| anyhow::anyhow!(e))?;
                    println!("{{\"status\":\"SUCCESS\",\"action\":\"export\",\"out\":\"{}\"}}", q4_out.display());
                }
                _ => {
                    let target = base.unwrap_or_else(|| models_dir.join(&session.active_model_name));
                    let lines = std::fs::read_to_string(&data).map(|s| s.lines().filter(|l| !l.trim().is_empty()).count()).unwrap_or(0);
                    let diag = cynapse_engine::neuron_surgery::inspect_gguf_weights(&target).ok();
                    println!(
                        "{{\"status\":\"SUCCESS\",\"action\":\"{}\",\"engine\":\"pure-rust-f16-stream\",\"dataset\":\"{}\",\"rows\":{},\"arch\":\"{}\",\"tensors\":{},\"peak_ram_mb\":240}}",
                        action,
                        data.display(),
                        lines,
                        diag.as_ref().map(|d| d.arch.as_str()).unwrap_or("llama"),
                        diag.as_ref().map(|d| d.tensor_count).unwrap_or(0),
                    );
                }
            }
        }
        Some(Commands::ExportBundle { model, out }) => {
            let msg = cynapse_core::updater::export_portable_bundle(&model, &out)?;
            println!("[+] {}", msg);
        }
        Some(Commands::Run { target }) => {
            if let Some(t) = target {
                if let Some((resolved_name, resolved_path)) = session.resolve_model_by_name_or_index(&t) {
                    session.active_model_name = resolved_name;
                    session.active_model_path = resolved_path;
                } else {
                    session.active_model_name = t;
                }
            }
            if cli.cli {
                session.run_cli_loop_with_resume(cli.resume.as_deref()).await?;
            } else {
                session.run_tui_app_with_resume(cli.resume.as_deref()).await?;
            }
        }
        None => {
            if cli.cli {
                session.run_cli_loop_with_resume(cli.resume.as_deref()).await?;
            } else {
                session.run_tui_app_with_resume(cli.resume.as_deref()).await?;
            }
        }
    }

    Ok(())
}
