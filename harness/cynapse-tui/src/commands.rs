use std::path::PathBuf;
use tokio::sync::mpsc;
use crate::app::{ActiveModal, ChatMessage, PullerStep, TuiApp, UpdateEvent, UpdateProgressState};
use cynapse_engine::unload_model;

impl TuiApp {
    /// Dispatch a slash command. Returns `true` if `trimmed` matched a slash command.
    pub(crate) fn handle_slash_command(&mut self, trimmed: &str) -> bool {
        if trimmed == "/help" {
            self.modal = ActiveModal::Help;
            return true;
        }

        if trimmed == "/theme" {
            let all = crate::theme::AppTheme::all();
            self.selected_theme_idx = all.iter().position(|&t| t == self.theme).unwrap_or(0);
            self.modal = ActiveModal::ThemePicker;
            return true;
        }

        if trimmed.starts_with("/theme ") {
            let name_query = trimmed[7..].trim().to_lowercase();
            let all = crate::theme::AppTheme::all();
            if let Some(th) = all.iter().find(|t| t.name().to_lowercase().contains(&name_query)) {
                self.theme = *th;
                crate::theme::save_theme(self.theme);
                self.messages.push(ChatMessage {
                    role: "system".into(),
                    content: format!("Switched visual theme to: {}", self.theme.name()),
                    thinking: None,
                });
            } else {
                self.messages.push(ChatMessage {
                    role: "system".into(),
                    content: format!("Unknown theme '{}'. Type /theme to select from interactive dropdown.", name_query),
                    thinking: None,
                });
            }
            return true;
        }

        if trimmed == "/thinking" {
            self.show_thinking = !self.show_thinking;
            self.messages.push(ChatMessage {
                role: "system".into(),
                content: format!("Model reasoning/thinking blocks are now: {}", if self.show_thinking { "Expanded (Visible)" } else { "Collapsed (Hidden)" }),
                thinking: None,
            });
            return true;
        }

        if trimmed == "/effort" || trimmed.starts_with("/effort ") {
            let arg = trimmed.trim_start_matches("/effort").trim().to_lowercase();
            let effort = match arg.as_str() {
                "none" | "0" | "off" => Some(cynapse_engine::ReasoningEffort::None),
                "low" | "min" => Some(cynapse_engine::ReasoningEffort::Low),
                "med" | "medium" => Some(cynapse_engine::ReasoningEffort::Medium),
                "high" | "max" => Some(cynapse_engine::ReasoningEffort::High),
                "auto" => Some(cynapse_engine::ReasoningEffort::Auto),
                _ => None,
            };
            if let Some(e) = effort {
                cynapse_engine::set_reasoning_effort(e);
                self.messages.push(ChatMessage {
                    role: "system".into(),
                    content: format!("[Effort] Reasoning effort set to: {}", e.label()),
                    thinking: None,
                });
            } else {
                self.messages.push(ChatMessage {
                    role: "system".into(),
                    content: format!(
                        "[Effort] Current: {}. Usage: /effort <none|low|med|high|auto>",
                        cynapse_engine::reasoning_effort().label()
                    ),
                    thinking: None,
                });
            }
            return true;
        }

        if trimmed == "/spec" {
            self.speculative_decoding_enabled = !self.speculative_decoding_enabled;
            let status_str = if self.speculative_decoding_enabled {
                "ENABLED (Accelerated n-gram drafting)"
            } else {
                "DISABLED"
            };
            let acc_str = if self.speculative_total_drafts > 0 {
                let pct = (self.speculative_accepted_drafts as f64 / self.speculative_total_drafts as f64) * 100.0;
                format!(" │ Acceptance: {:.1}% ({}/{})", pct, self.speculative_accepted_drafts, self.speculative_total_drafts)
            } else {
                String::new()
            };
            self.messages.push(ChatMessage {
                role: "system".into(),
                content: format!("Speculative Prompt Lookup Decoding is now: {}{}", status_str, acc_str),
                thinking: None,
            });
            return true;
        }

        if trimmed == "/eval" || trimmed.starts_with("/eval ") {
            let args: Vec<&str> = trimmed.split_whitespace().skip(1).collect();
            let hist = PathBuf::from("data/eval_history.json");
            if args.len() < 2 {
                let mut table = String::from("Usage: `/eval <model_a.gguf> <model_b.gguf>`\n\n| Model | TPS | TTFT (ms) | Status |\n| --- | --- | --- | --- |\n");
                if let Ok(raw) = std::fs::read_to_string(&hist) {
                    if let Ok(arr) = serde_json::from_str::<Vec<serde_json::Value>>(&raw) {
                        for row in arr.iter().rev().take(6) {
                            let m = row["model"].as_str().unwrap_or("-");
                            let tps = row["tok_per_sec"].as_f64().unwrap_or(0.0);
                            let ttft = row["ttft_ms"].as_u64().unwrap_or(0);
                            table.push_str(&format!("| `{}` | {:.1} | {} | logged |\n", m, tps, ttft));
                        }
                    }
                }
                self.messages.push(ChatMessage {
                    role: "system".into(),
                    content: table,
                    thinking: None,
                });
            } else {
                let m_a = self.models_dir.join(args[0]);
                let m_b = self.models_dir.join(args[1]);
                let cli = cynapse_core::eval::resolve_llama_cli();
                let ann_tx = self.subagent_tx.clone();
                let a_name = args[0].to_string();
                let b_name = args[1].to_string();
                self.messages.push(ChatMessage {
                    role: "system".into(),
                    content: format!("[Eval] Running sequential A/B benchmark: `{}` -> `{}` (saving to `data/eval_history.json`)...", a_name, b_name),
                    thinking: None,
                });
                std::thread::spawn(move || {
                    let res = cynapse_core::eval::run_sequential_eval(&cli, &m_a, &m_b, &hist, 128);
                    let summary = match res {
                        Ok(rec) => {
                            let avg_a = if rec.results_a.is_empty() { 0.0 } else { rec.results_a.iter().map(|r| r.gen_tps).sum::<f64>() / rec.results_a.len() as f64 };
                            let avg_b = if rec.results_b.is_empty() { 0.0 } else { rec.results_b.iter().map(|r| r.gen_tps).sum::<f64>() / rec.results_b.len() as f64 };
                            let winner = if avg_a >= avg_b { &a_name } else { &b_name };
                            format!(
                                "| Pair | Winner | A avg t/s | B avg t/s |\n| --- | --- | --- | --- |\n| `{}` vs `{}` | `{}` | {:.1} | {:.1} |",
                                a_name, b_name, winner, avg_a, avg_b
                            )
                        }
                        Err(e) => format!("Eval error: {}", e),
                    };
                    let _ = ann_tx.send(cynapse_core::subagent::SubagentAnnouncement {
                        task_id: 0,
                        bot_slug: "eval".into(),
                        status: cynapse_core::subagent::SubagentStatus::Done,
                        result: summary,
                    });
                });
            }
            return true;
        }

        if trimmed == "/sdd" || trimmed.starts_with("/sdd ") || trimmed == "/specify" || trimmed.starts_with("/specify ") {
            let goal = trimmed
                .trim_start_matches("/specify")
                .trim_start_matches("/sdd")
                .trim();
            let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
            match cynapse_core::spec::scaffold_spec(&cwd, goal) {
                Ok((spec_p, gates_p)) => {
                    self.input = format!(
                        "Follow SPEC.md ({}) and GATES.md ({}). Specify -> Plan -> Implement without guessing.",
                        spec_p.display(),
                        gates_p.display()
                    );
                    self.input_cursor = self.input.len();
                    self.messages.push(ChatMessage {
                        role: "system".into(),
                        content: format!("[SDD] Scaffolded {} and {}. Press Enter to start spec-driven implementation.", spec_p.display(), gates_p.display()),
                        thinking: None,
                    });
                }
                Err(e) => {
                    self.messages.push(ChatMessage {
                        role: "system".into(),
                        content: format!("[SDD] Failed to scaffold spec: {}", e),
                        thinking: None,
                    });
                }
            }
            return true;
        }

        if trimmed == "/unload" || trimmed == "/stop" || trimmed == "/free" {
            let endpoint = self.tier1_endpoint.clone();
            let model_name = self.active_model_name.clone();
            tokio::spawn(async move {
                unload_model(&endpoint, &model_name).await;
            });

            self.messages.push(ChatMessage {
                role: "system".into(),
                content: format!("✓ Unloaded model '{}' from RAM. System memory freed.", self.active_model_name),
                thinking: None,
            });
            return true;
        }

        if trimmed == "/pull" || trimmed == "/download" {
            let rec_idx = cynapse_core::downloader::recommend_model_for_hardware(self.hw_info.ram_total_mb);
            self.selected_pull_idx = rec_idx;
            self.puller_step = PullerStep::CuratedList;
            self.modal = ActiveModal::ModelPuller;
            return true;
        }

        if trimmed.starts_with("/pull ") || trimmed.starts_with("/download ") {
            let arg = trimmed.split_whitespace().nth(1).unwrap_or("");
            if !arg.is_empty() {
                self.custom_pull_url = arg.to_string();
                self.custom_pull_cursor = self.custom_pull_url.len();
                self.selected_quant_idx = 0;
                self.puller_step = PullerStep::QuantSelect;
                self.modal = ActiveModal::ModelPuller;
            }
            return true;
        }

        if trimmed.starts_with("/rewind") {
            let parts: Vec<&str> = trimmed.split_whitespace().collect();
            let turns: usize = parts.get(1).and_then(|s| s.parse().ok()).unwrap_or(1);
            let mut rewound_turns = 0;
            for _ in 0..turns {
                if let Some(pos) = self.messages.iter().rposition(|m| m.role == "user") {
                    self.messages.truncate(pos);
                    rewound_turns += 1;
                } else {
                    break;
                }
            }
            self.save_current_session();
            self.messages.push(ChatMessage {
                role: "system".into(),
                content: format!("Rewound {} turn(s). Active conversation rolled back.", rewound_turns),
                thinking: None,
            });
            return true;
        }

        if trimmed.starts_with("/fork") {
            let parts: Vec<&str> = trimmed.split_whitespace().collect();
            let fork_name = if parts.len() >= 2 {
                parts[1].to_string()
            } else {
                let ts = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_secs() % 10000;
                format!("{}_fork_{}", &self.session_id[..6.min(self.session_id.len())], ts)
            };
            let old_id = self.session_id.clone();
            self.session_id = fork_name.clone();
            self.session_created_at = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_secs();
            self.save_current_session();
            self.messages.push(ChatMessage {
                role: "system".into(),
                content: format!("Branched session '{}' -> new fork '{}'. Active session switched.", old_id, fork_name),
                thinking: None,
            });
            return true;
        }

        if trimmed == "/session" || trimmed == "/sessions" {
            self.selected_session_idx = 0;
            self.modal = ActiveModal::SessionList;
            return true;
        }

        if trimmed == "/update" || trimmed == "/upgrade" {
            if let Some(st) = &self.update_state {
                if st.is_running {
                    self.modal = ActiveModal::Updater;
                    return true;
                }
            }

            let (tx, rx) = mpsc::unbounded_channel();
            self.update_rx = Some(rx);
            self.update_state = Some(UpdateProgressState {
                is_running: true,
                is_done: false,
                started_at: std::time::Instant::now(),
                current_step: "[1/4] Checking repository status...".into(),
                steps_log: vec!["[1/4] Initializing Cynapse update sequence...".into()],
                error: None,
                success_message: None,
            });
            self.modal = ActiveModal::Updater;

            let repo_dir = cynapse_core::updater::resolve_cynapse_repo_dir();
            std::thread::spawn(move || {
                let res = cynapse_core::updater::execute_update(&repo_dir, |step| {
                    let _ = tx.send(UpdateEvent::Step(step.to_string()));
                });
                match res {
                    Ok(msg) => {
                        let _ = tx.send(UpdateEvent::Success(msg));
                    }
                    Err(err) => {
                        let _ = tx.send(UpdateEvent::Error(err.to_string()));
                    }
                }
            });
            return true;
        }

        if trimmed == "/doctor" || trimmed == "/doc" || trimmed == "/heal" {
            let db_path = dirs::home_dir().map(|h| h.join(".cynapse").join("dendrite.db")).unwrap_or_else(|| PathBuf::from("data/dendrite.db"));
            let models_dir = self.models_dir.clone();
            let (dtx, drx) = mpsc::unbounded_channel();
            self.doctor_rx = Some(drx);
            self.doctor_report = None;
            self.modal = ActiveModal::Doctor;
            std::thread::spawn(move || {
                let doctor = cynapse_core::doctor::CynapseDoctor::new(models_dir, db_path, true);
                let _ = dtx.send(doctor.run_diagnostics());
            });
            return true;
        }

        if trimmed == "/dream" || trimmed.starts_with("/dream ") {
            let arg = trimmed.trim_start_matches("/dream").trim();
            let rules_path = dirs::home_dir()
                .map(|h| h.join(".cynapse").join("learned_rules.md"))
                .unwrap_or_else(|| PathBuf::from("data/learned_rules.md"));
            if arg == "undo" {
                let bak = rules_path.with_extension("md.bak");
                let msg = if bak.is_file() && std::fs::copy(&bak, &rules_path).is_ok() {
                    "✓ Songe Dream Undo: reverted learned_rules.md.".to_string()
                } else {
                    "⚠️ Dream Undo: no .md.bak backup found.".to_string()
                };
                self.invalidate_zone_a_prefix();
                self.messages.push(ChatMessage { role: "system".into(), content: msg, thinking: None });
            } else {
                match cynapse_memory::reflection::run_quick_dream(&self.graph, &rules_path) {
                    Ok(added) => {
                        self.invalidate_zone_a_prefix();
                        self.dendrite_flash = Some((format!("⚡ Quick Dream +{}", added), std::time::Instant::now()));
                        self.messages.push(ChatMessage {
                            role: "system".into(),
                            content: format!("✓ Songe Quick Dream distilled {} #hindsight lessons into {}.", added, rules_path.display()),
                            thinking: None,
                        });
                    }
                    Err(e) => {
                        self.messages.push(ChatMessage {
                            role: "system".into(),
                            content: format!("⚠️ Quick Dream failed: {}", e),
                            thinking: None,
                        });
                    }
                }
            }
            return true;
        }

        if trimmed == "/copy" {
            if let Some(last) = self.messages.iter().rev().find(|m| m.role == "assistant") {
                let code = crate::harness_ui::extract_latest_code_block(&last.content);
                let ok = crate::harness_ui::copy_to_clipboard(&code);
                self.toast = Some((
                    if ok { "Copied latest code block".into() } else { "Clipboard tool unavailable".into() },
                    std::time::Instant::now(),
                ));
            }
            return true;
        }

        if trimmed == "/mic" {
            let wav = std::env::temp_dir().join("cynapse_mic.wav");
            let rec_ok = std::process::Command::new("arecord")
                .args(["-d", "4", "-f", "cd", "-t", "wav"])
                .arg(&wav)
                .status()
                .map(|s| s.success())
                .unwrap_or(false);
            if rec_ok {
                if let Ok(out) = std::process::Command::new("whisper-cli").args(["-nt", "-f"]).arg(&wav).output() {
                    let text = String::from_utf8_lossy(&out.stdout).trim().to_string();
                    if !text.is_empty() {
                        self.input = text;
                        self.input_cursor = self.input.len();
                    }
                }
            } else {
                self.messages.push(ChatMessage {
                    role: "system".into(),
                    content: "🎙️ `/mic` requires `arecord` + `whisper-cli` installed locally for offline voice input.".into(),
                    thinking: None,
                });
            }
            return true;
        }

        if trimmed == "/diff" || trimmed == "/commit" {
            let diff = std::process::Command::new("git")
                .args(["diff", "--stat"])
                .output()
                .map(|o| String::from_utf8_lossy(&o.stdout).to_string())
                .unwrap_or_default();
            let prompt_prefix = if trimmed == "/commit" {
                "Draft a concise conventional commit message for these changes:"
            } else {
                "Review this git diff for bugs, security risks, and dead code:"
            };
            self.input = format!("{}\n{}", prompt_prefix, diff.trim());
            self.input_cursor = self.input.len();
            return true;
        }

        if trimmed == "/benchmark" || trimmed == "/profile" {
            let gpu = cynapse_engine::detect_gpu_accelerator();
            let rec = cynapse_core::downloader::recommend_model_for_hardware(self.hw_info.ram_total_mb);
            let models = cynapse_engine::fetch_native_models_sync();
            let msg = format!(
                "📊 **Hardware Self-Profile**\n• CPU: {}c {}\n• RAM: {:.1} GB free / {:.1} GB total\n• T4 GPU: {:?}\n• Recommended tier: {}\n• Local GGUFs ({}): {}",
                self.hw_info.cpu_cores,
                self.hw_info.cpu_brand,
                self.hw_info.ram_avail_mb as f64 / 1024.0,
                self.hw_info.ram_total_mb as f64 / 1024.0,
                gpu,
                if self.hw_info.ram_avail_mb >= 6500 { "Leafcutter T1/T4 (4K–8K ctx, q8_0 KV)" } else { "Leafcutter T2 Stream (1B–2B Q4_K_M)" },
                models.len(),
                models.iter().take(5).cloned().collect::<Vec<_>>().join(", "),
            );
            let _ = rec;
            self.messages.push(ChatMessage { role: "system".into(), content: msg, thinking: None });
            return true;
        }

        if trimmed == "/security" || trimmed == "/forensics" || trimmed == "/threat" || trimmed == "/scan" {
            self.trigger_security_scan();
            self.modal = ActiveModal::SecurityForensics;
            return true;
        }

        if trimmed == "/soup harvest" || trimmed.starts_with("/soup harvest ") {
            let target = trimmed.trim_start_matches("/soup harvest").trim();
            let model_name = if target.is_empty() {
                self.active_model_name.clone()
            } else {
                target.to_string()
            };
            let model_path = self.models_dir.join(&model_name);
            let cli = cynapse_core::eval::resolve_llama_cli();
            let out_jsonl = PathBuf::from("data/glia_failures.jsonl");
            self.messages.push(ChatMessage {
                role: "system".into(),
                content: format!("[Soup Harvest] Grading {} on universal cyber suite and harvesting weak points to {}...", model_name, out_jsonl.display()),
                thinking: None,
            });
            std::thread::spawn(move || {
                if let Ok(summary) = cynapse_core::cyber_eval::evaluate_cyber_suite(&cli, &model_path, None, 220) {
                    let _ = cynapse_core::harvest::harvest_failures(&summary, &out_jsonl, 0.75);
                }
            });
            return true;
        }

        if trimmed == "/soup install" || trimmed == "/soup remove" {
            self.messages.push(ChatMessage {
                role: "system".into(),
                content: "[Soup] Pure-Rust F16 GGUF layer-streaming trainer & neuron surgery engine is compiled natively into Cynapse (zero Python/venv dependencies required).".into(),
                thinking: None,
            });
            return true;
        }

        if trimmed == "/soup" || trimmed == "/finetune" || trimmed == "/training" {
            self.modal = ActiveModal::SoupProfiler;
            return true;
        }

        if trimmed == "/drawer" || trimmed == "/inspector" {
            self.selected_memory_idx = 0;
            self.modal = ActiveModal::MemoryDrawer;
            return true;
        }

        if trimmed == "/galaxy" || trimmed == "/memory" || trimmed == "/dendrite" || trimmed == "/graph" || trimmed == "/mem" {
            self.modal = ActiveModal::MemoryGraph;
            return true;
        }

        if trimmed.starts_with("/backup") {
            let parts: Vec<&str> = trimmed.split_whitespace().collect();
            let db_path = dirs::home_dir()
                .map(|h| h.join(".cynapse").join("dendrite.db"))
                .unwrap_or_else(|| PathBuf::from("data/dendrite.db"));
            let backup_path = dirs::home_dir()
                .map(|h| h.join(".cynapse").join("dendrite.enc"))
                .unwrap_or_else(|| PathBuf::from("data/dendrite.enc"));

            if parts.len() >= 3 && parts[1] == "restore" {
                let passkey = parts[2..].join(" ");
                match cynapse_core::backup::EncryptedBackup::restore_backup(&backup_path, &db_path, &passkey) {
                    Ok(()) => {
                        self.messages.push(ChatMessage {
                            role: "system".into(),
                            content: format!("Memory database restored successfully from AES-256-GCM vault: {:?}", backup_path),
                            thinking: None,
                        });
                    }
                    Err(e) => {
                        self.messages.push(ChatMessage {
                            role: "system".into(),
                            content: format!("Backup restore failed: {}", e),
                            thinking: None,
                        });
                    }
                }
            } else {
                let passkey = if parts.len() >= 2 { parts[1..].join(" ") } else { "cynapse_vault_default".to_string() };
                if !db_path.exists() {
                    self.messages.push(ChatMessage {
                        role: "system".into(),
                        content: format!("Database file does not exist to back up: {:?}", db_path),
                        thinking: None,
                    });
                } else {
                    match cynapse_core::backup::EncryptedBackup::create_backup(&db_path, &backup_path, &passkey) {
                        Ok(bytes) => {
                            self.messages.push(ChatMessage {
                                role: "system".into(),
                                content: format!("AES-256-GCM Encrypted Backup created ({} bytes) at: {:?}", bytes, backup_path),
                                thinking: None,
                            });
                        }
                        Err(e) => {
                            self.messages.push(ChatMessage {
                                role: "system".into(),
                                content: format!("Backup creation failed: {}", e),
                                thinking: None,
                            });
                        }
                    }
                }
            }
            return true;
        }

        if trimmed == "/model" || trimmed == "/list" || trimmed == "/ls" {
            self.selected_model_idx = 0;
            self.modal = ActiveModal::ModelList;
            return true;
        }

        if trimmed.starts_with("/model ") || trimmed.starts_with("/run ") {
            let arg = trimmed.split_whitespace().nth(1).unwrap_or("");
            if !arg.is_empty() {
                self.active_model_name = arg.to_string();
                self.recompute_tier();
                self.preload_active_model();
                self.messages.push(ChatMessage {
                    role: "system".into(),
                    content: format!("Active model updated to: {} [{}]", self.active_model_name, self.active_tier.label()),
                    thinking: None,
                });
            }
            return true;
        }

        if trimmed == "/persona" || trimmed == "/persona list" {
            self.selected_persona_idx = 0;
            self.modal = ActiveModal::PersonaManager;
            return true;
        }

        if trimmed.starts_with("/persona load ") || trimmed.starts_with("/persona set ") || trimmed.starts_with("/persona use ") {
            let parts: Vec<&str> = trimmed.split_whitespace().collect();
            let target = parts.get(2).cloned().unwrap_or(parts.get(1).cloned().unwrap_or(""));
            if target.is_empty() || target == "default" || target == "reset" {
                self.persona_mgr.set_active_persona(None);
                self.invalidate_zone_a_prefix();
                self.messages.push(ChatMessage {
                    role: "system".into(),
                    content: "Persona reset to default Cynapse identity (IDENTITY.md + SOUL.md + USER.md).".into(),
                    thinking: None,
                });
            } else {
                self.persona_mgr.set_active_persona(Some(target.to_string()));
                self.invalidate_zone_a_prefix();
                self.messages.push(ChatMessage {
                    role: "system".into(),
                    content: format!("Active persona loaded: {}.md", target),
                    thinking: None,
                });
            }
            return true;
        }

        if trimmed == "/persona show" || trimmed == "/persona prompt" {
            let prompt = self.persona_mgr.build_system_prompt();
            self.messages.push(ChatMessage {
                role: "system".into(),
                content: format!("📜 **Active Cynapse Persona System Prompt**:\n```\n{}\n```", prompt),
                thinking: None,
            });
            return true;
        }

        if trimmed == "/persona default" || trimmed == "/persona reset" {
            self.persona_mgr.set_active_persona(None);
            self.invalidate_zone_a_prefix();
            self.messages.push(ChatMessage {
                role: "system".into(),
                content: "Persona reset to default Cynapse identity.".into(),
                thinking: None,
            });
            return true;
        }

        if trimmed == "/plan" || trimmed.starts_with("/plan ") {
            let goal = trimmed.trim_start_matches("/plan").trim();
            let plan_dir = PathBuf::from(".cynapse");
            let plan_path = plan_dir.join("approved-plan.md");
            let _ = std::fs::create_dir_all(&plan_dir);
            let seed = if goal.is_empty() {
                "# Approved Plan\n\n1. Inspect target files with read_file.\n2. Apply minimal patch.\n3. Verify with cargo test.\n".to_string()
            } else {
                format!("# Approved Plan\n\nGoal: {}\n\n1. Read target files before editing.\n2. Implement bounded changes.\n3. Run verification tests.\n", goal)
            };
            let _ = std::fs::write(&plan_path, &seed);
            self.input = format!(
                "Refine {} into 3-5 concrete file-level steps for: {}. Do NOT edit code yet.",
                plan_path.display(),
                if goal.is_empty() { "the current task" } else { goal }
            );
            self.input_cursor = self.input.len();
            self.messages.push(ChatMessage {
                role: "system".into(),
                content: format!("[PLAN] Saved {}. Press Enter to draft plan, then run `/implement` for a clean 4K execution window.", plan_path.display()),
                thinking: None,
            });
            return true;
        }

        if trimmed == "/implement" {
            let plan_path = PathBuf::from(".cynapse").join("approved-plan.md");
            match std::fs::read_to_string(&plan_path) {
                Ok(plan_text) => {
                    self.messages.clear();
                    self.read_receipts = Default::default();
                    self.scroll_offset = 0;
                    let capped: String = plan_text.chars().take(3200).collect();
                    self.messages.push(ChatMessage {
                        role: "system".into(),
                        content: format!("[IMPLEMENT · Clean Context Reset]\nLoaded {}:\n\n{}", plan_path.display(), capped),
                        thinking: None,
                    });
                    self.input = "Execute the approved plan above step-by-step. Always call read_file before patch_file, then verify with tests.".into();
                    self.input_cursor = self.input.len();
                }
                Err(_) => {
                    self.messages.push(ChatMessage {
                        role: "system".into(),
                        content: "⚠️ No `.cynapse/approved-plan.md` found. Run `/plan <goal>` first.".into(),
                        thinking: None,
                    });
                }
            }
            return true;
        }

        if trimmed == "/agents" {
            self.subagent_grid_zoomed = false;
            self.modal = ActiveModal::SubagentGrid;
            return true;
        }

        if trimmed == "/bots" || trimmed == "/bots list" {
            let _ = self.bot_registry.load_all();
            self.selected_bot_idx = 0;
            self.modal = ActiveModal::Bots;
            return true;
        }

        if let Some(rest) = trimmed.strip_prefix("/bots spawn ") {
            let mut parts = rest.trim().splitn(2, |c: char| c.is_whitespace());
            let slug = parts.next().unwrap_or("").trim();
            let task = parts.next().unwrap_or("").trim();
            if slug.is_empty() || task.is_empty() {
                self.messages.push(ChatMessage {
                    role: "system".into(),
                    content: "⚠️ Usage: `/bots spawn <bot-slug> <task description>`".into(),
                    thinking: None,
                });
            } else {
                self.messages.push(ChatMessage {
                    role: "user".into(),
                    content: trimmed.to_string(),
                    thinking: None,
                });
                let call = cynapse_core::offline_agent::ToolCall {
                    name: "spawn_subagent".into(),
                    arguments: serde_json::json!({
                        "bot": slug,
                        "task": task,
                        "wait": false,
                    }),
                };
                let (out, _ok) = self.execute_tool_and_format(&call);
                self.messages.push(ChatMessage {
                    role: "system".into(),
                    content: out,
                    thinking: None,
                });
                self.save_current_session();
            }
            return true;
        }

        if trimmed == "/bots status" {
            let tasks = self.subagent_mgr.list_tasks();
            if tasks.is_empty() {
                self.messages.push(ChatMessage {
                    role: "system".into(),
                    content: "ℹ️ No subagent tasks recorded in current session.".into(),
                    thinking: None,
                });
            } else {
                let mut lines = vec![format!("🤖 **Subagent Tasks ({} total, {} running)**:", tasks.len(), self.subagent_mgr.running_count())];
                for t in &tasks {
                    let status_str = match &t.status {
                        cynapse_core::subagent::SubagentStatus::Pending => "⏳ Pending".to_string(),
                        cynapse_core::subagent::SubagentStatus::Running => "⚙️ Running".to_string(),
                        cynapse_core::subagent::SubagentStatus::Done => "✅ Done".to_string(),
                        cynapse_core::subagent::SubagentStatus::Failed(e) => format!("❌ Failed: {}", e),
                        cynapse_core::subagent::SubagentStatus::Cancelled => "⚠️ Cancelled".to_string(),
                    };
                    lines.push(format!("• **#{}** [@{}] — {}: `{}`", t.id, t.bot_slug, status_str, if t.task.len() > 40 { format!("{}...", &t.task[..37]) } else { t.task.clone() }));
                }
                self.messages.push(ChatMessage {
                    role: "system".into(),
                    content: lines.join("\n"),
                    thinking: None,
                });
            }
            return true;
        }

        if let Some(rest) = trimmed.strip_prefix("/bots status ") {
            if let Ok(id) = rest.trim().parse::<usize>() {
                if let Some(t) = self.subagent_mgr.get_task(id) {
                    let status_str = match &t.status {
                        cynapse_core::subagent::SubagentStatus::Pending => "Pending".to_string(),
                        cynapse_core::subagent::SubagentStatus::Running => "Running".to_string(),
                        cynapse_core::subagent::SubagentStatus::Done => "Done".to_string(),
                        cynapse_core::subagent::SubagentStatus::Failed(e) => format!("Failed ({})", e),
                        cynapse_core::subagent::SubagentStatus::Cancelled => "Cancelled".to_string(),
                    };
                    let result_str = t.result.as_deref().unwrap_or("[no output recorded]");
                    self.messages.push(ChatMessage {
                        role: "system".into(),
                        content: format!("📋 **Task #{} Details**\n- **Bot**: @{}\n- **Status**: {}\n- **Task**: {}\n- **Result**:\n{}", t.id, t.bot_slug, status_str, t.task, result_str),
                        thinking: None,
                    });
                } else {
                    self.messages.push(ChatMessage {
                        role: "system".into(),
                        content: format!("❌ Subagent task #{} not found.", id),
                        thinking: None,
                    });
                }
            } else {
                self.messages.push(ChatMessage {
                    role: "system".into(),
                    content: "⚠️ Usage: `/bots status <id>`".into(),
                    thinking: None,
                });
            }
            return true;
        }

        if let Some(rest) = trimmed.strip_prefix("/bots cancel ") {
            let target = rest.trim();
            if target == "all" {
                let tasks = self.subagent_mgr.list_tasks();
                let mut cancelled_count = 0;
                for t in tasks {
                    if matches!(t.status, cynapse_core::subagent::SubagentStatus::Running | cynapse_core::subagent::SubagentStatus::Pending) {
                        if self.subagent_mgr.cancel_task(t.id) {
                            cancelled_count += 1;
                        }
                    }
                }
                self.messages.push(ChatMessage {
                    role: "system".into(),
                    content: format!("⚠️ Cancelled {} active subagent tasks.", cancelled_count),
                    thinking: None,
                });
            } else if let Ok(id) = target.parse::<usize>() {
                if self.subagent_mgr.cancel_task(id) {
                    self.messages.push(ChatMessage {
                        role: "system".into(),
                        content: format!("⚠️ Subagent task #{} cancellation signal sent.", id),
                        thinking: None,
                    });
                } else {
                    self.messages.push(ChatMessage {
                        role: "system".into(),
                        content: format!("❌ Could not cancel task #{}: task not found or already finished.", id),
                        thinking: None,
                    });
                }
            } else {
                self.messages.push(ChatMessage {
                    role: "system".into(),
                    content: "⚠️ Usage: `/bots cancel <id|all>`".into(),
                    thinking: None,
                });
            }
            return true;
        }

        // @slug <task> Direct Subagent Routing
        if trimmed.starts_with('@') {
            let rest = &trimmed[1..];
            let mut parts = rest.splitn(2, |c: char| c.is_whitespace());
            let slug = parts.next().unwrap_or("").trim();
            let task = parts.next().unwrap_or("").trim();
            if !slug.is_empty() {
                if task.is_empty() {
                    self.messages.push(ChatMessage {
                        role: "system".into(),
                        content: format!("⚠️ Usage: `@{}` <task description>", slug),
                        thinking: None,
                    });
                    return true;
                }
                self.messages.push(ChatMessage {
                    role: "user".into(),
                    content: trimmed.to_string(),
                    thinking: None,
                });
                let call = cynapse_core::offline_agent::ToolCall {
                    name: "spawn_subagent".into(),
                    arguments: serde_json::json!({
                        "bot": slug,
                        "task": task,
                        "wait": false,
                    }),
                };
                let (out, _ok) = self.execute_tool_and_format(&call);
                self.messages.push(ChatMessage {
                    role: "system".into(),
                    content: out,
                    thinking: None,
                });
                self.save_current_session();
                return true;
            }
        }

        if trimmed == "/export" || trimmed.starts_with("/export ") {
            let format = trimmed.strip_prefix("/export").unwrap_or("").trim().to_lowercase();
            let export_dir = dirs::home_dir().map(|h| h.join(".cynapse").join("exports")).unwrap_or_else(|| PathBuf::from("exports"));
            let _ = std::fs::create_dir_all(&export_dir);
            let ts = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);

            if format == "json" {
                let file_path = export_dir.join(format!("cynapse_session_{}.json", ts));
                let json_data = serde_json::to_string_pretty(&self.messages).unwrap_or_default();
                match std::fs::write(&file_path, json_data) {
                    Ok(_) => {
                        self.messages.push(ChatMessage {
                            role: "system".into(),
                            content: format!("✓ Conversation exported to JSON: {}", file_path.display()),
                            thinking: None,
                        });
                    }
                    Err(e) => {
                        self.messages.push(ChatMessage {
                            role: "system".into(),
                            content: format!("❌ Export failed: {}", e),
                            thinking: None,
                        });
                    }
                }
            } else {
                let file_path = export_dir.join(format!("cynapse_session_{}.md", ts));
                let mut doc = format!("# Cynapse Session Export\n- **Date**: UNIX {}\n- **Model**: {}\n\n---\n\n", ts, self.active_model_name);
                for m in &self.messages {
                    let role_badge = match m.role.as_str() {
                        "user" => "### 👤 User",
                        "assistant" => "### 🤖 Cynapse",
                        "system" => "### ℹ️ System",
                        _ => "### ⚠️ Note",
                    };
                    doc.push_str(&format!("{}\n\n", role_badge));
                    if let Some(ref think) = m.thinking {
                        doc.push_str(&format!("<details>\n<summary>Thinking Process</summary>\n\n{}\n</details>\n\n", think));
                    }
                    doc.push_str(&format!("{}\n\n", m.content));
                }
                match std::fs::write(&file_path, doc) {
                    Ok(_) => {
                        self.messages.push(ChatMessage {
                            role: "system".into(),
                            content: format!("✓ Conversation exported to Markdown: {}", file_path.display()),
                            thinking: None,
                        });
                    }
                    Err(e) => {
                        self.messages.push(ChatMessage {
                            role: "system".into(),
                            content: format!("❌ Export failed: {}", e),
                            thinking: None,
                        });
                    }
                }
            }
            return true;
        }

        if trimmed == "/synapse" || trimmed.starts_with("/synapse ") || trimmed == "/extensions" {
            let reg = cynapse_core::synapse::SynapseRegistry::global();
            reg.reload();
            let subcmd = trimmed.strip_prefix("/synapse").unwrap_or("").trim();

            if subcmd.is_empty() {
                self.selected_synapse_idx = 0;
                self.modal = ActiveModal::SynapseManager;
                return true;
            }

            if subcmd == "list" {
                let list = reg.list_synapses();
                if list.is_empty() {
                    self.messages.push(ChatMessage {
                        role: "system".into(),
                        content: "🔌 **Synapse Extensions**: No external tool extensions installed in `~/.cynapse/synapses/`.\n\nInstall extensions using `/synapse install <name>` or drop manifest directories in `~/.cynapse/synapses/`.".into(),
                        thinking: None,
                    });
                } else {
                    let mut lines = vec![format!("🔌 **Installed Synapse Tool Extensions ({} total)**:", list.len())];
                    for syn in list {
                        let state = if syn.enabled.unwrap_or(true) { "🟢 Active" } else { "⚪ Disabled" };
                        let tools_summary = syn.tools.iter().map(|t| format!("`{}`", t.name)).collect::<Vec<_>>().join(", ");
                        lines.push(format!("• **{}** (v{}) — {} [{}]\n  _{}_\n  Tools: {}", syn.name, syn.version, state, syn.title, syn.description, tools_summary));
                    }
                    lines.push("\nCommands: `/synapse enable <name>`, `/synapse disable <name>`, `/synapse reload`".into());
                    self.messages.push(ChatMessage {
                        role: "system".into(),
                        content: lines.join("\n"),
                        thinking: None,
                    });
                }
            } else if let Some(name) = subcmd.strip_prefix("enable ") {
                let name = name.trim();
                match reg.set_enabled(name, true) {
                    Ok(_) => {
                        self.messages.push(ChatMessage {
                            role: "system".into(),
                            content: format!("✓ Synapse extension '{}' enabled. Tools now exposed to agent.", name),
                            thinking: None,
                        });
                    }
                    Err(e) => {
                        self.messages.push(ChatMessage {
                            role: "system".into(),
                            content: format!("❌ {}", e),
                            thinking: None,
                        });
                    }
                }
            } else if let Some(name) = subcmd.strip_prefix("disable ") {
                let name = name.trim();
                match reg.set_enabled(name, false) {
                    Ok(_) => {
                        self.messages.push(ChatMessage {
                            role: "system".into(),
                            content: format!("✓ Synapse extension '{}' disabled.", name),
                            thinking: None,
                        });
                    }
                    Err(e) => {
                        self.messages.push(ChatMessage {
                            role: "system".into(),
                            content: format!("❌ {}", e),
                            thinking: None,
                        });
                    }
                }
            } else if subcmd == "reload" {
                reg.reload();
                self.messages.push(ChatMessage {
                    role: "system".into(),
                    content: "✓ Synapse registry reloaded from disk.".into(),
                    thinking: None,
                });
            } else {
                self.messages.push(ChatMessage {
                    role: "system".into(),
                    content: "⚠️ Usage: `/synapse` (or `/synapse list`), `/synapse enable <name>`, `/synapse disable <name>`, `/synapse reload`".into(),
                    thinking: None,
                });
            }
            return true;
        }
        false
    }
}
