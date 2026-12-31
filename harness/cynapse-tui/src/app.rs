//! Cynapse Ratatui Visual TUI Application — Inspired by jcode & colibri.
//!
//! Features Colibri-style Left Sidebar layout, system hardware telemetry (RAM/CPU/GPU),
//! Jcode-style background ASCII art in chat viewport, smooth rounded borders (BorderType::Rounded),
//! RAII terminal protection, non-blocking Tokio MPSC token streaming, dynamic model auto-detection,
//! paragraph text wrapping, interactive slash command dropdown, theme presets, session persistence,
//! clean prompt input, and 3D Galaxy Memory Atlas visualizer.

use std::io::{self, Stdout};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU16, Ordering};
use std::sync::Arc;
use anyhow::Result;
use crossterm::event::{self, Event, KeyCode, KeyModifiers, MouseEventKind};
use ratatui::{
    backend::CrosstermBackend,
    layout::{Constraint, Direction, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, BorderType, Borders, Clear, List, ListItem, Paragraph, Wrap},
    Frame, Terminal,
};
use unicode_width::UnicodeWidthStr;
use tokio::sync::mpsc;

use cynapse_core::offline_agent::{validate_gbnf_tool_calls, LoopGuard};
use cynapse_core::session::{SessionData, SessionManager, SessionMessage};
use cynapse_engine::{
    fetch_native_models, probe_hardware_info, query_model_stream, route_model,
    EngineTier, SystemHardwareInfo, TokenType,
};
use cynapse_memory::context::DendriteContext;
use cynapse_memory::graph::Dendrite;
use cynapse_memory::reflection::{Message as ReflMessage, Role as ReflRole};
use cynapse_memory::store::DendriteStore;
use cynapse_memory::ReflectionWorker;
use crate::terminal::TuiRuntimeGuard;
use crate::theme::AppTheme;

pub const MAX_AGENT_STEPS: usize = 14;

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct ChatMessage {
    pub role: String,
    pub content: String,
    pub thinking: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActiveModal {
    None,
    Help,
    MemoryGraph,
    MemoryDrawer,
    ModelList,
    ModelPuller,
    SessionList,
    SessionRename,
    ThemePicker,
    CommandPalette,
    Doctor,
    SecurityForensics,
    SynapseManager,
    SoupProfiler,
    PersonaManager,
    Bots,
    SubagentGrid,
    ToolApproval,
    Updater,
}

#[derive(Debug)]
pub struct ToolApprovalRequest {
    pub task_id: usize,
    pub bot_slug: String,
    pub tool_name: String,
    pub arg1: String,
    pub arg2: Option<String>,
    pub response_tx: tokio::sync::oneshot::Sender<bool>,
}

#[derive(Debug)]
pub struct PendingToolApproval {
    pub task_id: usize,
    pub bot_slug: String,
    pub tool_name: String,
    pub arg1: String,
    pub arg2: Option<String>,
    pub response_tx: Option<tokio::sync::oneshot::Sender<bool>>,
    pub edit_mode: bool,
    pub editing_arg: usize,
    pub edit_buffer: String,
}

impl PendingToolApproval {
    pub fn new(
        task_id: usize,
        bot_slug: String,
        tool_name: String,
        arg1: String,
        arg2: Option<String>,
        response_tx: Option<tokio::sync::oneshot::Sender<bool>>,
    ) -> Self {
        Self {
            task_id,
            bot_slug,
            tool_name,
            arg1,
            arg2,
            response_tx,
            edit_mode: false,
            editing_arg: 0,
            edit_buffer: String::new(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PullerStep {
    CuratedList,
    CustomInput,
    QuantSelect,
    Downloading,
}

pub const QUANT_OPTIONS: &[&str] = &[
    "Q4_K_M (Recommended 4-bit Medium)",
    "Q5_K_M (High Precision 5-bit)",
    "Q8_0 (8-bit High Precision)",
    "F16 (16-bit Float)",
    "Q2_K (Ultra Fast 2-bit)",
    "Q3_K_M (3-bit Medium)",
    "Q6_K (6-bit High Quality)",
    "IQ4_NL (Non-linear 4-bit)",
];

#[derive(Debug, Clone)]
pub struct DownloadProgressState {
    pub model_name: String,
    pub downloaded_bytes: u64,
    pub total_bytes: u64,
    pub speed_mbps: f64,
    pub pct: f64,
    pub is_done: bool,
    pub error: Option<String>,
}

#[derive(Debug, Clone)]
pub struct UpdateProgressState {
    pub is_running: bool,
    pub is_done: bool,
    pub started_at: std::time::Instant,
    pub current_step: String,
    pub steps_log: Vec<String>,
    pub error: Option<String>,
    pub success_message: Option<String>,
}

pub enum UpdateEvent {
    Step(String),
    Success(String),
    Error(String),
}

pub enum StreamEvent {
    Token { ttype: TokenType, text: String },
    Done { tok_per_sec: f64, elapsed_sec: f64 },
    LayerProgress { current: usize, total: usize },
    SpeculativeDraft { accepted: usize, total: usize },
    Error(String),
}

#[derive(Debug, Clone)]
pub struct ModelItem {
    pub name: String,
    pub source: String, // "Local File" or "Leafcutter Engine"
    pub quant: String,
    pub size_str: String,
}

pub struct SlashCommand {
    pub name: &'static str,
    pub description: &'static str,
}

pub const SLASH_COMMANDS: &[SlashCommand] = &[
    SlashCommand { name: "/help", description: "Display commands & keyboard controls" },
    SlashCommand { name: "/dendrite", description: "Open interactive Dendrite 3D Planetary Memory Graph" },
    SlashCommand { name: "/model", description: "Open interactive model selector" },
    SlashCommand { name: "/theme", description: "Open interactive visual color theme switcher" },
    SlashCommand { name: "/doctor", description: "Run self-healing Cynapse Doctor system diagnostic & recovery" },
    SlashCommand { name: "/security", description: "Zero-Breach air-gapped forensics & threat auditor" },
    SlashCommand { name: "/pull", description: "Download GGUF model from HuggingFace (hardware curated)" },
    SlashCommand { name: "/persona", description: "Manage agent personality markdown files (IDENTITY, SOUL, USER)" },
    SlashCommand { name: "/bots", description: "List and inspect configured subagent bot profiles" },
    SlashCommand { name: "/agents", description: "Open multi-pane Herdr Subagent Grid (Ctrl+A)" },
    SlashCommand { name: "/plan", description: "Draft & save bounded plan to .cynapse/approved-plan.md" },
    SlashCommand { name: "/implement", description: "Reset context & execute .cynapse/approved-plan.md cleanly" },
    SlashCommand { name: "/thinking", description: "Toggle collapsible model thinking/reasoning blocks" },
    SlashCommand { name: "/effort", description: "Set thinking token budget: /effort <none|low|med|high|auto>" },
    SlashCommand { name: "/sdd", description: "Scaffold SPEC.md + GATES.md (Spec-Driven Development)" },
    SlashCommand { name: "/eval", description: "Sequential A/B model benchmark: /eval <a.gguf> <b.gguf>" },
    SlashCommand { name: "/spec", description: "Toggle n-gram speculative prompt lookup decoding acceleration (F6)" },
    SlashCommand { name: "/unload", description: "Unload active LLM model from RAM immediately to free memory" },
    SlashCommand { name: "/backup", description: "Create or restore AES-256-GCM encrypted backup of memory database" },
    SlashCommand { name: "/session", description: "Open saved sessions manager" },
    SlashCommand { name: "/undo", description: "Undo latest file modifications or edits made by the agent" },
    SlashCommand { name: "/rewind", description: "Rewind conversation history by N turns (default 1)" },
    SlashCommand { name: "/fork", description: "Fork current conversation into a new branched session" },
    SlashCommand { name: "/update", description: "Check, pull, and compile latest Cynapse updates from git" },
    SlashCommand { name: "/export", description: "Export current conversation to Markdown or JSON in ~/.cynapse/exports/" },
    SlashCommand { name: "/synapse", description: "Manage dynamic Synapse extension tool packs (install, enable, inspect)" },
    SlashCommand { name: "/soup", description: "Soup post-training & low-VRAM model fine-tuning profiler" },
    SlashCommand { name: "/dream", description: "Songe Quick Dream: distill #hindsight lessons or /dream undo" },
    SlashCommand { name: "/benchmark", description: "Hardware self-profile & optimal local model recommendation" },
    SlashCommand { name: "/copy", description: "Copy latest assistant code block to clipboard (Ctrl+Y)" },
    SlashCommand { name: "/mic", description: "[Coming Soon] Offline voice-to-prompt via local whisper-cli/arecord" },
    SlashCommand { name: "/commit", description: "Stage & draft AI commit message from git diff" },
    SlashCommand { name: "/diff", description: "Local AI diff & security review of staged/unstaged changes" },
    SlashCommand { name: "/clear", description: "Clear conversation history" },
    SlashCommand { name: "/exit", description: "Exit Cynapse TUI" },
];

pub const ASCII_BANNER: &[&str] = &[
    r#"                    +####+.            "#,
    r#"                  =##***=:..::         "#,
    r#"                  +#****::..::.        "#,
    r#"          -=-     ##*****=..:          "#,
    r#"         :+***: :   +####*+#=          "#,
    r#"      -=-  -++       +#     ++=+:      "#,
    r#"    =+==--: :-       =:     +##%%#=    "#,
    r#"    =##++##:  .      -     :######+    "#,
    r#"+@@@@#++*=     :+####=  :==*#####*:    "#,
    r#"@@@@@@        .#####*### ...+++++=..   "#,
    r#" %@@=:..:=+-..++++##*##%+  .::......   "#,
    r#"   .......:++--##****###   .........   "#,
    r#"   ........=:  #***+*#*-     .   ..    "#,
    r#"    ......---:-    -=:   =- :**++++    "#,
    r#"    .......      =*=.:+***-.=+=-::::.  "#,
    r#"   .........     +--===****===    ..-  "#,
    r#"  .....  .::      --=++**+==**:....--  "#,
    r#"   ..:=====::.    -=*++****. .=+.++%@# "#,
    r#"    .=====**=++ .  :-***=-       *@@@@@"#,
    r#"     =***+**                  +++*%%%%*"#,
    r#"     =@@@%%+      -      .  +*: .##.   "#,
    r#"       #@#*:     =+       =:      -:   "#,
    r#"           .:  :*#+      -=+:          "#,
    r#"           ::..-***#*+=   +**=         "#,
    r#"          .:....=***#.                 "#,
    r#"           .:.:=***#+                  "#,
    r#"             -#####=                   "#,
];

pub fn render_synapse_ascii_line(line: &str, indent: usize, theme: &AppTheme, is_generating: bool, tick: usize, tps: f64) -> Line<'static> {
    let mut spans = Vec::new();
    if indent > 0 {
        spans.push(Span::raw(" ".repeat(indent)));
    }
    let mut curr_str = String::new();
    let mut curr_style = Style::default();
    let pulse_speed = if tps > 20.0 { 1 } else { 2 };
    let phase = (tick / pulse_speed) % 12;

    for (idx, ch) in line.chars().enumerate() {
        let mut st = theme.ascii_char_style(ch);
        if is_generating && matches!(ch, '@' | '*' | '+') && (idx + phase) % 7 == 0 {
            st = st.fg(Color::LightCyan).add_modifier(Modifier::BOLD);
        }

        if st == curr_style {
            curr_str.push(ch);
        } else {
            if !curr_str.is_empty() {
                spans.push(Span::styled(curr_str.clone(), curr_style));
                curr_str.clear();
            }
            curr_style = st;
            curr_str.push(ch);
        }
    }
    if !curr_str.is_empty() {
        spans.push(Span::styled(curr_str, curr_style));
    }
    Line::from(spans)
}

/// Aged Tool-Result Pruner (deepseek-harness compaction-tool-result-pruner):
/// keeps the latest 2 messages verbatim and compacts older tool outputs to 1-line stubs.
fn compact_history_context(messages: &[ChatMessage], limit: usize) -> String {
    let start = messages.len().saturating_sub(limit);
    let slice = &messages[start..];
    let n = slice.len();
    slice
        .iter()
        .enumerate()
        .map(|(idx, m)| {
            let is_aged = idx + 2 < n;
            let is_tool = m.role == "tool" || m.content.contains("Exit Status:") || m.content.contains("[Tool");
            if is_aged && is_tool && m.content.len() > 240 {
                let lines = m.content.lines().count();
                let first = m.content.lines().next().unwrap_or("").chars().take(80).collect::<String>();
                format!("{}: [pruned tool output ({} lines): {}...]", m.role.to_uppercase(), lines, first)
            } else {
                format!("{}: {}", m.role.to_uppercase(), m.content)
            }
        })
        .collect::<Vec<_>>()
        .join("\n\n")
}

pub fn finalization_notice(max_steps: usize) -> String {
    format!(
        "TOOL BUDGET EXHAUSTED after {} steps. Do NOT emit tool calls or JSON blocks. \
         Reply in plain text ONLY with an honest status report: (1) what is completed, \
         (2) what remains outstanding, (3) any errors encountered.",
        max_steps
    )
}

pub struct TuiApp {
    pub models_dir: PathBuf,
    pub active_model_name: String,
    pub active_model_quant: String,
    pub active_model_size: String,
    pub active_model_source: String,
    pub active_tier: EngineTier,
    pub tier1_endpoint: String,
    pub graph: Arc<Dendrite>,
    pub store: Option<Arc<DendriteStore>>,
    pub dendrite_ctx: Arc<DendriteContext>,
    pub input: String,
    pub input_cursor: usize,
    pub messages: Vec<ChatMessage>,
    pub modal: ActiveModal,
    pub theme: AppTheme,
    pub is_generating: bool,
    pub last_tok_per_sec: f64,
    pub last_latency_sec: f64,
    pub throughput_history: std::collections::VecDeque<f64>,
    pub scroll_offset: u16,
    pub last_max_scroll: AtomicU16,
    pub auto_scroll: bool,
    pub session_mgr: SessionManager,
    pub session_id: String,
    pub session_created_at: u64,
    pub stream_rx: Option<mpsc::UnboundedReceiver<StreamEvent>>,
    pub current_thinking_buf: String,
    pub current_response_buf: String,

    // Navigation & Animation states
    pub autocomplete_idx: usize,
    pub selected_model_idx: usize,
    pub selected_session_idx: usize,
    pub selected_memory_idx: usize,
    pub anim_tick: usize,

    // Hardware Telemetry
    pub hw_info: SystemHardwareInfo,

    // 3D Galaxy Camera state
    pub galaxy_yaw: f32,
    pub galaxy_pitch: f32,
    pub galaxy_zoom: f32,
    pub dendrite_time_pct: f32,
    pub galaxy_auto_spin: bool,
    pub galaxy_anim_spin: f32,
    pub show_thinking: bool,
    pub vim_mode: bool,
    pub last_ttft_ms: Option<u64>,
    pub stream_start_time: Option<std::time::Instant>,
    pub first_token_time: Option<std::time::Instant>,
    pub stream_token_count: usize,
    pub palette_selected_idx: usize,
    pub loop_guard: LoopGuard,
    pub agent_step_count: usize,
    pub daemon_ready: Arc<std::sync::atomic::AtomicBool>,
    pub preload_started_at: std::time::Instant,
    pub prompt_history: Vec<String>,
    pub history_idx: Option<usize>,
    pub auto_route: bool,
    pub last_activity_at: std::time::Instant,
    pub show_tool_details: bool,
    pub show_context_drawer: bool,
    pub sidebar_collapsed: bool,
    pub todo_items: Vec<(bool, String)>,
    pub task_queue: std::collections::VecDeque<String>,
    pub at_picker_idx: usize,
    pub drawer_git_status: Vec<String>,
    pub last_tool_output: String,
    pub toast: Option<(String, std::time::Instant)>,
    pub finalization_inflight: bool,
    pub turn_verified: bool,

    // Model Downloader state
    pub puller_step: PullerStep,
    pub selected_pull_idx: usize,
    pub custom_pull_url: String,
    pub custom_pull_cursor: usize,
    pub selected_quant_idx: usize,
    pub download_progress_rx: Option<mpsc::UnboundedReceiver<DownloadProgressState>>,
    pub current_download_state: Option<DownloadProgressState>,

    // Doctor Self-Healing Diagnostic state
    pub doctor_report: Option<cynapse_core::doctor::DoctorReport>,

    // Persona System Manager
    pub persona_mgr: cynapse_core::persona::PersonaManager,
    pub selected_persona_idx: usize,
    pub persona_editing: bool,
    pub persona_edit_buffer: String,
    pub persona_edit_cursor: usize,
    pub cached_zone_a_prefix: Option<String>,
    pub reflection_worker: ReflectionWorker,
    pub read_receipts: cynapse_core::receipts::ReadReceiptRegistry,
    pub bot_registry: cynapse_core::bots::BotRegistry,
    pub selected_bot_idx: usize,
    pub subagent_grid_idx: usize,
    pub subagent_grid_zoomed: bool,
    pub subagent_mgr: cynapse_core::subagent::SubagentManager,
    pub subagent_tx: mpsc::UnboundedSender<cynapse_core::subagent::SubagentAnnouncement>,
    pub subagent_rx: mpsc::UnboundedReceiver<cynapse_core::subagent::SubagentAnnouncement>,
    pub approval_tx: mpsc::UnboundedSender<ToolApprovalRequest>,
    pub approval_rx: mpsc::UnboundedReceiver<ToolApprovalRequest>,
    pub pending_approval: Option<PendingToolApproval>,
    pub update_notification: Arc<std::sync::Mutex<Option<String>>>,
    pub update_state: Option<UpdateProgressState>,
    pub update_rx: Option<mpsc::UnboundedReceiver<UpdateEvent>>,
    pub doctor_rx: Option<mpsc::UnboundedReceiver<cynapse_core::doctor::DoctorReport>>,
    pub dendrite_flash: Option<(String, std::time::Instant)>,
    pub fix_toast: Option<(String, std::time::Instant)>,
    pub boot_splash_until: std::time::Instant,
    pub quiz_score: (usize, usize),
    pub last_idle_dream: std::time::Instant,
    pub session_tabs: Vec<(String, Vec<ChatMessage>)>,
    pub active_tab_idx: usize,
    pub selected_theme_idx: usize,
    pub session_rename_buf: String,
    pub available_update: Option<String>,

    // Speculative Prompt Lookup & Streaming Telemetry
    pub speculative_decoding_enabled: bool,
    pub speculative_accepted_drafts: usize,
    pub speculative_total_drafts: usize,
    pub current_streaming_layer: Option<(usize, usize)>,

    // Zero-Breach Digital Forensics & Synapse Extension Hub
    pub security_report: Option<cynapse_core::forensics::ForensicScanReport>,
    pub security_scanning: bool,
    pub security_scan_pct: usize,
    pub security_scan_stage: &'static str,
    pub security_deep_mode: bool,
    pub security_tab: usize,
    pub security_scroll_idx: usize,
    pub selected_synapse_idx: usize,
    pub security_ioc_filter: String,
    pub security_filtering: bool,
    pub security_cat_filter: usize, // 0: All, 1: Domains, 2: IPs, 3: Hashes
    pub security_probe_active: bool,
    pub security_probe_tick: usize,

    // Soup Post-Training Studio
    pub soup_field_idx: usize,
    pub soup_model_idx: usize,
    pub soup_dataset_path: String,
    pub soup_dataset_editing: bool,
    pub soup_use_streaming: bool,
    pub soup_lora_rank_idx: usize,
    pub soup_epochs_idx: usize,
    pub soup_is_training: bool,
    pub soup_train_step: usize,
    pub soup_train_total: usize,
    pub soup_train_loss: f32,
    pub soup_log: String,
    pub soup_loss_history: Vec<f32>,
    pub soup_show_benchmark: bool,
    pub soup_show_adapters: bool,
    pub soup_gallery_idx: usize,
    pub soup_real_scan: Option<cynapse_core::weight_heatmap::HeatmapScan>,
    pub soup_child: Option<std::process::Child>,
    pub soup_spawn_requested: bool,
}

impl TuiApp {
    pub fn new(
        models_dir: PathBuf,
        active_model_name: String,
        tier1_endpoint: String,
        graph: Arc<Dendrite>,
        store: Option<Arc<DendriteStore>>,
        dendrite_ctx: Arc<DendriteContext>,
    ) -> Self {
        let session_mgr = SessionManager::new();
        let session_id = SessionManager::generate_id();
        let session_created_at = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let hw_info = probe_hardware_info();
        let active_model_name = if !active_model_name.is_empty() && models_dir.join(&active_model_name).exists() {
            active_model_name
        } else {
            "No model — /pull".to_string()
        };
        let initial_tier = route_model(&models_dir.join(&active_model_name), false).tier;
        let reflection_worker = ReflectionWorker::new(graph.clone(), store.clone());
        let (subagent_tx, subagent_rx) = mpsc::unbounded_channel();
        let (approval_tx, approval_rx) = mpsc::unbounded_channel();
        Self {
            models_dir,
            active_model_name,
            active_model_quant: "Q4_K_M".into(),
            active_model_size: "398 MB".into(),
            active_model_source: "Local File".into(),
            active_tier: initial_tier,
            tier1_endpoint,
            graph,
            store,
            dendrite_ctx,
            reflection_worker,
            input: String::new(),
            input_cursor: 0,
            messages: Vec::new(),
            modal: ActiveModal::None,
            theme: crate::theme::load_theme(),
            is_generating: false,
            last_tok_per_sec: 0.0,
            last_latency_sec: 0.0,
            throughput_history: std::collections::VecDeque::with_capacity(30),
            scroll_offset: 0,
            last_max_scroll: AtomicU16::new(0),
            auto_scroll: true,
            show_thinking: true,
            vim_mode: false,
            last_ttft_ms: None,
            stream_start_time: None,
            first_token_time: None,
            stream_token_count: 0,
            palette_selected_idx: 0,
            session_mgr,
            session_id,
            session_created_at,
            stream_rx: None,
            current_thinking_buf: String::new(),
            current_response_buf: String::new(),
            autocomplete_idx: 0,
            selected_model_idx: 0,
            selected_session_idx: 0,
            selected_memory_idx: 0,
            anim_tick: 0,
            hw_info,
            galaxy_yaw: 0.4,
            galaxy_pitch: 0.3,
            galaxy_zoom: 32.0,
            dendrite_time_pct: 1.0,
            galaxy_auto_spin: true,
            galaxy_anim_spin: 0.0,
            loop_guard: LoopGuard::default(),
            agent_step_count: 0,
            finalization_inflight: false,
            turn_verified: true,
            puller_step: PullerStep::CuratedList,
            selected_pull_idx: 0,
            custom_pull_url: String::new(),
            custom_pull_cursor: 0,
            selected_quant_idx: 0,
            download_progress_rx: None,
            current_download_state: None,
            doctor_report: None,
            persona_mgr: cynapse_core::persona::PersonaManager::new(cynapse_core::persona::PersonaManager::default_dir())
                .or_else(|_| cynapse_core::persona::PersonaManager::new("./persona"))
                .unwrap_or_else(|_| cynapse_core::persona::PersonaManager::in_memory()),
            selected_persona_idx: 0,
            persona_editing: false,
            persona_edit_buffer: String::new(),
            persona_edit_cursor: 0,
            cached_zone_a_prefix: None,
            read_receipts: cynapse_core::receipts::ReadReceiptRegistry::default(),
            bot_registry: cynapse_core::bots::BotRegistry::new(cynapse_core::bots::BotRegistry::default_dir())
                .or_else(|_| cynapse_core::bots::BotRegistry::new("./bots"))
                .unwrap_or_else(|_| cynapse_core::bots::BotRegistry::empty()),
            selected_bot_idx: 0,
            subagent_grid_idx: 0,
            subagent_grid_zoomed: false,
            subagent_mgr: cynapse_core::subagent::SubagentManager::default(),
            subagent_tx,
            subagent_rx,
            approval_tx,
            approval_rx,
            pending_approval: None,
            daemon_ready: Arc::new(std::sync::atomic::AtomicBool::new(false)),
            preload_started_at: std::time::Instant::now(),
            prompt_history: dirs::home_dir()
                .map(|h| h.join(".cynapse").join("prompt_history"))
                .and_then(|p| std::fs::read_to_string(p).ok())
                .map(|s| s.lines().filter(|l| !l.trim().is_empty()).map(String::from).collect())
                .unwrap_or_default(),
            history_idx: None,
            auto_route: false,
            last_activity_at: std::time::Instant::now(),
            show_tool_details: false,
            show_context_drawer: false,
            sidebar_collapsed: false,
            todo_items: Vec::new(),
            task_queue: std::collections::VecDeque::new(),
            at_picker_idx: 0,
            drawer_git_status: Vec::new(),
            last_tool_output: String::new(),
            toast: None,
            update_notification: {
                let slot = Arc::new(std::sync::Mutex::new(None));
                let worker_slot = slot.clone();
                if let Ok(handle) = tokio::runtime::Handle::try_current() {
                    handle.spawn(async move {
                        let repo_dir = cynapse_core::updater::resolve_cynapse_repo_dir();
                        if let Ok(Some(info)) = cynapse_core::updater::check_for_updates(&repo_dir) {
                            let any_update = info.has_update
                                || info.engine_update.as_ref().is_some_and(|e| e.has_update);
                            if any_update {
                                if let Ok(mut lock) = worker_slot.lock() {
                                    *lock = Some(info.summary());
                                }
                            }
                        }
                    });
                }
                slot
            },
            selected_theme_idx: 0,
            session_rename_buf: String::new(),
            available_update: None,
            update_state: None,
            update_rx: None,
            doctor_rx: None,
            dendrite_flash: None,
            fix_toast: None,
            boot_splash_until: std::time::Instant::now() + std::time::Duration::from_millis(380),
            quiz_score: (0, 0),
            last_idle_dream: std::time::Instant::now(),
            session_tabs: Vec::new(),
            active_tab_idx: 0,
            speculative_decoding_enabled: true,
            speculative_accepted_drafts: 0,
            speculative_total_drafts: 0,
            current_streaming_layer: None,
            security_report: None,
            security_scanning: false,
            security_scan_pct: 100,
            security_scan_stage: "Idle / Scan Complete",
            security_deep_mode: false,
            security_tab: 0,
            security_scroll_idx: 0,
            selected_synapse_idx: 0,
            security_ioc_filter: String::new(),
            security_filtering: false,
            security_cat_filter: 0,
            security_probe_active: false,
            security_probe_tick: 0,
            soup_field_idx: 0,
            soup_model_idx: 0,
            soup_dataset_path: "data/train.jsonl".to_string(),
            soup_dataset_editing: false,
            soup_use_streaming: true,
            soup_lora_rank_idx: 1, // r=16
            soup_epochs_idx: 1,    // 3 epochs
            soup_is_training: false,
            soup_train_step: 0,
            soup_train_total: 0,
            soup_train_loss: 0.0,
            soup_log: "Ready. Select parameter with Tab / Up / Down. Press Space to toggle, Enter to start.".to_string(),
            soup_loss_history: Vec::new(),
            soup_show_benchmark: false,
            soup_show_adapters: false,
            soup_gallery_idx: 0,
            soup_real_scan: None,
            soup_child: None,
            soup_spawn_requested: false,
        }
    }

    /// Triggers an interactive zero-breach forensics scan with animated pacman progress
    pub fn trigger_security_scan(&mut self) {
        self.security_scanning = true;
        self.security_scan_pct = 0;
        self.security_scan_stage = "Probing Chromium, Chrome & Brave history & cookie stores...";
        self.security_report = None;
    }

    /// Retrieves or compiles the byte-stable Zone A system prompt prefix for KV-cache preservation.
    pub fn get_or_compile_zone_a_prefix(&mut self) -> String {
        if let Some(ref p) = self.cached_zone_a_prefix {
            return p.clone();
        }
        let persona_prompt = self.persona_mgr.build_system_prompt();
        let prefix = cynapse_core::offline_agent::compile_zone_a_prefix(&persona_prompt);
        self.cached_zone_a_prefix = Some(prefix.clone());
        prefix
    }

    /// Compiles a query-pruned Zone A system prompt prefix tailored to the active user prompt.
    pub fn compile_zone_a_for_query(&mut self, query: &str) -> String {
        let persona_prompt = self.persona_mgr.build_system_prompt();
        let tools = cynapse_core::offline_agent::prune_tools_for_query(query);
        cynapse_core::offline_agent::compile_zone_a_prefix_with_tools(&persona_prompt, &tools)
    }

    /// Invalidates the compiled Zone A prefix when persona or system settings change.
    pub fn invalidate_zone_a_prefix(&mut self) {
        self.cached_zone_a_prefix = None;
    }

    /// Re-evaluates active engine tier based on current model size and host RAM.
    pub fn recompute_tier(&mut self) {
        let model_path = self.models_dir.join(&self.active_model_name);
        self.active_tier = route_model(&model_path, false).tier;
    }

    /// Auto-detect available models on disk and Leafcutter engine, setting a valid active model.
    pub async fn auto_detect_model(&mut self) {
        let scanned = self.scan_all_models().await;
        if scanned.is_empty() {
            if self.active_model_name.is_empty() || self.active_model_name == "ministral-3:3b" {
                self.active_model_name = "(No model loaded — use /pull)".into();
            }
            self.recompute_tier();
            return;
        }

        // Prioritize local .gguf / .safetensors file in models_dir if active model is default "ministral-3:3b" or not on disk
        let local_matches = scanned.iter().find(|m| m.source == "Local File");
        if self.active_model_name == "ministral-3:3b" || !scanned.iter().any(|m| m.name == self.active_model_name) {
            if let Some(local) = local_matches {
                self.active_model_name = local.name.clone();
                self.active_model_quant = local.quant.clone();
                self.active_model_size = local.size_str.clone();
                self.active_model_source = local.source.clone();
                self.recompute_tier();
                return;
            }
        }

        // Otherwise update metadata for current active model name if present
        if let Some(found) = scanned.iter().find(|m| m.name == self.active_model_name) {
            self.active_model_quant = found.quant.clone();
            self.active_model_size = found.size_str.clone();
            self.active_model_source = found.source.clone();
        } else if let Some(first) = scanned.first() {
            self.active_model_name = first.name.clone();
            self.active_model_quant = first.quant.clone();
            self.active_model_size = first.size_str.clone();
            self.active_model_source = first.source.clone();
        }
        self.recompute_tier();
    }

    pub fn scroll_up(&mut self, delta: u16) {
        let max_scroll = self.last_max_scroll.load(Ordering::Relaxed);
        if self.auto_scroll {
            self.scroll_offset = max_scroll;
            self.auto_scroll = false;
        }
        self.scroll_offset = self.scroll_offset.saturating_sub(delta);
    }

    pub fn scroll_down(&mut self, delta: u16) {
        let max_scroll = self.last_max_scroll.load(Ordering::Relaxed);
        let upper_bound = max_scroll.saturating_add(8);
        self.scroll_offset = self.scroll_offset.saturating_add(delta);
        if self.scroll_offset >= upper_bound {
            self.scroll_offset = upper_bound;
            self.auto_scroll = true;
        } else if self.scroll_offset >= max_scroll {
            self.auto_scroll = true;
        } else {
            self.auto_scroll = false;
        }
    }

    pub fn copy_last_code_block(&self) -> bool {
        let text = if !self.current_response_buf.is_empty() {
            self.current_response_buf.as_str()
        } else {
            self.messages.iter().rev()
                .find(|m| m.role == "assistant")
                .map(|m| m.content.as_str())
                .unwrap_or("")
        };

        if let Some(end_idx) = text.rfind("```") {
            let prefix = &text[..end_idx];
            if let Some(start_idx) = prefix.rfind("```") {
                let code_segment = &prefix[start_idx + 3..];
                let code = if let Some(first_nl) = code_segment.find('\n') {
                    &code_segment[first_nl + 1..]
                } else {
                    code_segment
                };
                return Self::copy_to_system_clipboard(code.trim());
            }
        }
        false
    }

    pub fn copy_to_system_clipboard(text: &str) -> bool {
        if let Ok(mut child) = std::process::Command::new("wl-copy")
            .stdin(std::process::Stdio::piped())
            .spawn()
        {
            if let Some(mut stdin) = child.stdin.take() {
                use std::io::Write;
                let _ = stdin.write_all(text.as_bytes());
            }
            if let Ok(status) = child.wait() {
                if status.success() {
                    return true;
                }
            }
        }

        if let Ok(mut child) = std::process::Command::new("xclip")
            .arg("-selection")
            .arg("clipboard")
            .stdin(std::process::Stdio::piped())
            .spawn()
        {
            if let Some(mut stdin) = child.stdin.take() {
                use std::io::Write;
                let _ = stdin.write_all(text.as_bytes());
            }
            if let Ok(status) = child.wait() {
                if status.success() {
                    return true;
                }
            }
        }
        false
    }

    pub fn delete_word_backward(&mut self) {
        if self.input_cursor == 0 || self.input.is_empty() {
            return;
        }
        let safe_cursor = self.input.char_indices().map(|(i, _)| i).chain(std::iter::once(self.input.len())).filter(|&i| i <= self.input_cursor).last().unwrap_or(0);
        let text_before = &self.input[..safe_cursor];
        let mut chars: Vec<(usize, char)> = text_before.char_indices().collect();
        if chars.is_empty() {
            return;
        }

        // 1. Skip trailing whitespace
        while let Some(&(_, ch)) = chars.last() {
            if ch.is_whitespace() {
                chars.pop();
            } else {
                break;
            }
        }

        // 2. Delete word characters
        while let Some(&(_, ch)) = chars.last() {
            if !ch.is_whitespace() {
                chars.pop();
            } else {
                break;
            }
        }

        let target_idx = chars.last().map(|&(idx, ch)| idx + ch.len_utf8()).unwrap_or(0);
        self.input.drain(target_idx..self.input_cursor);
        self.input_cursor = target_idx;
    }

    pub fn preload_active_model(&self) {
        let endpoint = self.tier1_endpoint.clone();
        let model_name = self.active_model_name.clone();
        let persona_prompt = self.persona_mgr.build_system_prompt();
        let warmup_prefix = cynapse_core::offline_agent::compile_zone_a_prefix_with_tools(&persona_prompt, &[]);
        let ready_flag = self.daemon_ready.clone();
        ready_flag.store(false, std::sync::atomic::Ordering::Relaxed);
        if let Ok(rt) = tokio::runtime::Handle::try_current() {
            rt.spawn(async move {
                if cynapse_engine::preload_model(&endpoint, &model_name).await.is_ok() {
                    cynapse_engine::warmup_slot_prefix(&warmup_prefix).await;
                    ready_flag.store(true, std::sync::atomic::Ordering::Relaxed);
                }
            });
        }
    }

    pub fn handle_approval_decision(&mut self, approved: bool) {
        if self.modal == ActiveModal::ToolApproval {
            if let Some(mut pending) = self.pending_approval.take() {
                let outcome_str = if approved { "approved" } else { "denied" };
                if let Some(tx) = pending.response_tx.take() {
                    let _ = tx.send(approved);
                }
                let args_detail = if let Some(ref a2) = pending.arg2 {
                    format!(" [args: '{}' / '{}']", pending.arg1, a2)
                } else if !pending.arg1.is_empty() {
                    format!(" [arg: '{}']", pending.arg1)
                } else {
                    String::new()
                };
                self.messages.push(ChatMessage {
                    role: "system".into(),
                    content: format!("Decision recorded for subagent #{}: {} `{}` (@{}){}", pending.task_id, outcome_str, pending.tool_name, pending.bot_slug, args_detail),
                    thinking: None,
                });
                self.save_current_session();
            }
            self.modal = ActiveModal::None;
        }
    }

    pub(crate) fn execute_tool_and_format(&mut self, call: &cynapse_core::offline_agent::ToolCall) -> (String, bool) {
        let name = call.name.as_str();
        let (arg1, arg2) = call.to_arg_pair();
        let args = &call.arguments;

        if name == "read_file" {
            let Self { read_receipts, messages, .. } = self;
            return match cynapse_core::receipts::receipt_checked_read(
                read_receipts,
                &arg1,
                &|id| {
                    let anchor = format!("cynapse-read #{}", id);
                    messages.iter().rev().take(6).any(|m| m.content.contains(&anchor))
                },
            ) {
                Ok(cynapse_core::receipts::ReadOutcome::Unchanged { receipt_id }) => (
                    format!("[File unchanged since read #{}: {}]", receipt_id, arg1),
                    true,
                ),
                Ok(cynapse_core::receipts::ReadOutcome::Full {
                    content,
                    receipt_id,
                    content_hash,
                }) => {
                    let compressed = cynapse_core::compressor::compress_tool_result(&content, false, None);
                    (
                        format!(
                            "{}\n[cynapse-read #{}: {} | hash={:016x}]",
                            compressed.summary, receipt_id, arg1, content_hash
                        ),
                        true,
                    )
                }
                Err(e) => {
                    let err = format!("Tool execution error: {}", e);
                    let c = cynapse_core::compressor::compress_tool_result(&err, true, None);
                    (c.summary, false)
                }
            };
        }

        if name == "spawn_subagent" {
            let task_instruction = args.get("task")
                .or_else(|| args.get("instruction"))
                .or_else(|| args.get("prompt"))
                .or_else(|| args.get("command"))
                .or_else(|| args.get("arg1"))
                .and_then(|v| v.as_str())
                .unwrap_or(&arg1);

            if task_instruction.trim().is_empty() {
                return ("Error: `spawn_subagent` requires a non-empty `task` parameter.".to_string(), false);
            }

            let bot_slug = args.get("bot")
                .or_else(|| args.get("slug"))
                .or_else(|| args.get("profile"))
                .or_else(|| args.get("arg2"))
                .and_then(|v| v.as_str())
                .unwrap_or_else(|| arg2.as_deref().unwrap_or("coder"))
                .to_string();

            let wait = args.get("wait")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);

            let bot_profile = match self.bot_registry.get(&bot_slug) {
                Some(p) => p.clone(),
                None => {
                    let known: Vec<&str> = self.bot_registry.list().into_iter().map(|p| p.slug.as_str()).collect();
                    return (
                        format!("Error: Unknown bot profile '@{}'. Available bots: {}", bot_slug, known.join(", ")),
                        false,
                    );
                }
            };
            let (task_id, cancel_flag) = self.subagent_mgr.create_task(task_instruction, &bot_slug, wait);
            let persona_text = if let Some(ref pf) = bot_profile.persona_file {
                self.persona_mgr.read_file_or_empty(pf)
            } else {
                format!("You are @{}, an autonomous specialist bot.", bot_slug)
            };

            let tier = self.active_tier;
            let endpoint = self.tier1_endpoint.clone();
            let model_name = self.active_model_name.clone();

            if wait {
                self.subagent_mgr.update_status(task_id, cynapse_core::subagent::SubagentStatus::Running, None);
                let profile_clone = bot_profile.clone();
                let persona_clone = persona_text.clone();
                let task_clone = task_instruction.to_string();
                let cancel_clone = Arc::clone(&cancel_flag);

                let loop_fut = async move {
                    cynapse_core::subagent::run_subagent_loop(
                        &task_clone,
                        &profile_clone,
                        &persona_clone,
                        MAX_AGENT_STEPS,
                        Some(cancel_clone),
                        |prompt: String, sys: String| {
                            let ep = endpoint.clone();
                            let mn = model_name.clone();
                            async move {
                                let mut response_buf = String::new();
                                let _stats = query_model_stream(
                                    tier,
                                    &ep,
                                    &mn,
                                    &prompt,
                                    &sys,
                                    |_ttype, tok| {
                                        response_buf.push_str(tok);
                                    },
                                )
                                .await?;
                                Ok(response_buf)
                            }
                        },
                        None::<fn(String, String, Option<String>) -> std::future::Ready<bool>>,
                    )
                    .await
                };

                let loop_res = std::thread::spawn(move || {
                    let rt = tokio::runtime::Builder::new_current_thread()
                        .enable_all()
                        .build()
                        .map_err(|e| e.to_string());
                    match rt {
                        Ok(rt) => rt.block_on(loop_fut),
                        Err(err) => cynapse_core::subagent::SubagentLoopResult {
                            final_text: format!("Failed to initialize runtime for inline subagent: {}", err),
                            step_count: 0,
                            tools_executed: 0,
                            completed: false,
                            cancelled: false,
                        },
                    }
                })
                .join()
                .unwrap_or_else(|_| cynapse_core::subagent::SubagentLoopResult {
                    final_text: "Subagent thread panicked during inline execution.".to_string(),
                    step_count: 0,
                    tools_executed: 0,
                    completed: false,
                    cancelled: false,
                });

                let status = if loop_res.cancelled {
                    cynapse_core::subagent::SubagentStatus::Cancelled
                } else if loop_res.completed {
                    cynapse_core::subagent::SubagentStatus::Done
                } else {
                    cynapse_core::subagent::SubagentStatus::Failed(loop_res.final_text.clone())
                };

                self.subagent_mgr.update_status(task_id, status.clone(), Some(loop_res.final_text.clone()));

                let badge = match status {
                    cynapse_core::subagent::SubagentStatus::Done => "done",
                    cynapse_core::subagent::SubagentStatus::Cancelled => "cancelled",
                    _ => "completed",
                };

                return (
                    format!(
                        "[subagent #{} · @{} · {} (steps: {}, tools: {})]\n{}",
                        task_id, bot_slug, badge, loop_res.step_count, loop_res.tools_executed, loop_res.final_text
                    ),
                    true,
                );
            } else {
                let mgr = self.subagent_mgr.clone();
                let sem = self.subagent_mgr.semaphore();
                let tx = self.subagent_tx.clone();
                let task_str = task_instruction.to_string();
                let slug_str = bot_slug.clone();
                let app_tx = self.approval_tx.clone();
                let task_b_slug = bot_slug.clone();

                tokio::spawn(async move {
                    let _permit = match sem.acquire().await {
                        Ok(p) => p,
                        Err(_) => return,
                    };

                    if cancel_flag.load(std::sync::atomic::Ordering::SeqCst) {
                        mgr.update_status(task_id, cynapse_core::subagent::SubagentStatus::Cancelled, Some("Cancelled before execution".into()));
                        let _ = tx.send(cynapse_core::subagent::SubagentAnnouncement {
                            task_id,
                            bot_slug: slug_str,
                            status: cynapse_core::subagent::SubagentStatus::Cancelled,
                            result: "Task cancelled before execution.".into(),
                        });
                        return;
                    }

                    mgr.update_status(task_id, cynapse_core::subagent::SubagentStatus::Running, None);

                    let approval_fn = move |tool_name: String, arg1: String, arg2: Option<String>| {
                        let tx = app_tx.clone();
                        let b_slug = task_b_slug.clone();
                        async move {
                            let (resp_tx, resp_rx) = tokio::sync::oneshot::channel();
                            let req = ToolApprovalRequest {
                                task_id,
                                bot_slug: b_slug,
                                tool_name,
                                arg1,
                                arg2,
                                response_tx: resp_tx,
                            };
                            if tx.send(req).is_err() {
                                return false;
                            }
                            resp_rx.await.unwrap_or(false)
                        }
                    };

                    let loop_res = cynapse_core::subagent::run_subagent_loop(
                        &task_str,
                        &bot_profile,
                        &persona_text,
                        MAX_AGENT_STEPS,
                        Some(Arc::clone(&cancel_flag)),
                        |prompt: String, sys: String| {
                            let ep = endpoint.clone();
                            let mn = model_name.clone();
                            async move {
                                let mut response_buf = String::new();
                                let _stats = query_model_stream(
                                    tier,
                                    &ep,
                                    &mn,
                                    &prompt,
                                    &sys,
                                    |_ttype, tok| {
                                        response_buf.push_str(tok);
                                    },
                                )
                                .await?;
                                Ok(response_buf)
                            }
                        },
                        Some(approval_fn),
                    )
                    .await;

                    let status = if loop_res.cancelled {
                        cynapse_core::subagent::SubagentStatus::Cancelled
                    } else if loop_res.completed {
                        cynapse_core::subagent::SubagentStatus::Done
                    } else {
                        cynapse_core::subagent::SubagentStatus::Failed(loop_res.final_text.clone())
                    };

                    mgr.update_status(task_id, status.clone(), Some(loop_res.final_text.clone()));
                    let _ = tx.send(cynapse_core::subagent::SubagentAnnouncement {
                        task_id,
                        bot_slug: slug_str,
                        status,
                        result: loop_res.final_text,
                    });
                });

                return (
                    format!(
                        "[subagent #{} · @{} · spawned in background]\nTask: {}\nStatus: Running (concurrency cap: {})",
                        task_id, bot_slug, task_instruction, self.subagent_mgr.max_concurrent()
                    ),
                    true,
                );
            }
        }

        // Strict Read-Before-Edit guard (little-coder discipline for small models)
        if name == "patch_file"
            && std::path::Path::new(&arg1).exists()
            && !self.read_receipts.has_read(&arg1)
        {
            let msg = format!(
                "Error: Read-before-edit guard blocked patch_file on '{}'. Call read_file(\"{}\") first.\n{}",
                arg1,
                arg1,
                cynapse_core::offline_agent::tool_recovery_card("patch_file")
            );
            return (msg, false);
        }

        match cynapse_core::execute_tool(name, &arg1, arg2.as_deref()) {
            Ok(output) => {
                let formatted = if name == "grep" {
                    cynapse_core::compressor::cap_list_items(&output, 5)
                } else {
                    output
                };
                let compressed = cynapse_core::compressor::compress_tool_result(&formatted, false, None);
                (compressed.summary, true)
            }
            Err(e) => {
                let card = cynapse_core::offline_agent::tool_recovery_card(name);
                let err_str = format!("Tool execution error: {}\n{}", e, card);
                let compressed = cynapse_core::compressor::compress_tool_result(&err_str, true, None);
                (compressed.summary, false)
            }
        }
    }

    pub fn load_session(&mut self, session_id: &str) -> Result<()> {
        self.autocomplete_idx = 0;
        self.read_receipts = Default::default();
        let data = self.session_mgr.load_session(session_id)?;
        self.session_id = data.session_id;
        self.session_created_at = data.created_at;
        self.active_model_name = data.model_name;
        self.recompute_tier();
        self.messages = data
            .messages
            .into_iter()
            .map(|m| ChatMessage {
                role: m.role,
                content: m.content,
                thinking: m.thinking,
            })
            .collect();
        let sid = self.session_id.clone();
        if let Ok(rt) = tokio::runtime::Handle::try_current() {
            rt.spawn(async move {
                cynapse_engine::sync_daemon_slot_kv(&sid, true).await;
            });
        }
        Ok(())
    }

    pub fn save_current_session(&self) {
        let session_msgs = self
            .messages
            .iter()
            .map(|m| SessionMessage {
                role: m.role.clone(),
                content: m.content.clone(),
                thinking: m.thinking.clone(),
            })
            .collect();

        let data = SessionData {
            session_id: self.session_id.clone(),
            created_at: self.session_created_at,
            updated_at: std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0),
            model_name: self.active_model_name.clone(),
            messages: session_msgs,
        };

        let _ = self.session_mgr.save_session(&data);
        let sid = self.session_id.clone();
        if let Ok(rt) = tokio::runtime::Handle::try_current() {
            rt.spawn(async move {
                cynapse_engine::sync_daemon_slot_kv(&sid, false).await;
            });
        }
    }

    pub async fn run(&mut self) -> Result<()> {
        self.auto_detect_model().await;
        self.preload_active_model();

        let _guard = TuiRuntimeGuard::enter()?;
        let stdout = io::stdout();
        let backend = CrosstermBackend::new(stdout);
        let mut terminal = Terminal::new(backend)?;
        terminal.clear()?;

        self.event_loop(&mut terminal).await
    }

    pub fn start_hf_download(&mut self, repo_or_url: String, quant: String) {
        let (tx, rx) = mpsc::unbounded_channel();
        self.download_progress_rx = Some(rx);
        self.puller_step = PullerStep::Downloading;
        self.modal = ActiveModal::ModelPuller;

        let initial_name = if repo_or_url.contains('/') {
            repo_or_url.split('/').last().unwrap_or("model").to_string()
        } else {
            repo_or_url.clone()
        };

        self.current_download_state = Some(DownloadProgressState {
            model_name: initial_name,
            downloaded_bytes: 0,
            total_bytes: 0,
            speed_mbps: 0.0,
            pct: 0.0,
            is_done: false,
            error: None,
        });

        let models_dir = self.models_dir.clone();

        tokio::spawn(async move {
            let (download_url, target_filename) =
                cynapse_core::downloader::resolve_hf_download_url_async(&repo_or_url, &quant).await;

            let target_path = models_dir.join(&target_filename);

            let res = cynapse_core::downloader::stream_download_hf_model(
                &download_url,
                &target_path,
                |prog| {
                    let _ = tx.send(DownloadProgressState {
                        model_name: target_filename.clone(),
                        downloaded_bytes: prog.downloaded_bytes,
                        total_bytes: prog.total_bytes,
                        speed_mbps: prog.speed_mbps,
                        pct: prog.pct,
                        is_done: false,
                        error: None,
                    });
                },
            )
            .await;

            match res {
                Ok(path) => {
                    let _ = cynapse_core::downloader::register_gguf_in_cynapse(&path, &target_filename).await;
                    let _ = tx.send(DownloadProgressState {
                        model_name: target_filename,
                        downloaded_bytes: 0,
                        total_bytes: 0,
                        speed_mbps: 0.0,
                        pct: 100.0,
                        is_done: true,
                        error: None,
                    });
                }
                Err(e) => {
                    let _ = tx.send(DownloadProgressState {
                        model_name: target_filename,
                        downloaded_bytes: 0,
                        total_bytes: 0,
                        speed_mbps: 0.0,
                        pct: 0.0,
                        is_done: true,
                        error: Some(e.to_string()),
                    });
                }
            }
        });
    }

    fn poll_download_events(&mut self) {
        let mut latest = None;
        if let Some(rx) = &mut self.download_progress_rx {
            while let Ok(evt) = rx.try_recv() {
                latest = Some(evt);
            }
        }
        if let Some(st) = latest {
            if st.is_done {
                if let Some(err) = &st.error {
                    self.messages.push(ChatMessage {
                        role: "error".into(),
                        content: format!("Model Download Failed: {}", err),
                        thinking: None,
                    });
                } else {
                    self.active_model_name = st.model_name.clone();
                    let scanned = self.scan_models_sync();
                    if let Some(found) = scanned.iter().find(|m| m.name == st.model_name) {
                        self.active_model_quant = found.quant.clone();
                        self.active_model_size = found.size_str.clone();
                        self.active_model_source = found.source.clone();
                    }
                    self.recompute_tier();
                    self.messages.push(ChatMessage {
                        role: "system".into(),
                        content: format!("✓ Download Complete: Saved and activated model '{}'", st.model_name),
                        thinking: None,
                    });
                }
                self.download_progress_rx = None;
            }
            self.current_download_state = Some(st);
        }
    }

    fn poll_update_notification(&mut self) {
        if let Ok(mut lock) = self.update_notification.lock() {
            if let Some(msg) = lock.take() {
                self.available_update = Some(msg);
            }
        }
    }

    fn poll_update_events(&mut self) {
        if let Some(rx) = &mut self.doctor_rx {
            if let Ok(rep) = rx.try_recv() {
                self.doctor_report = Some(rep);
                self.doctor_rx = None;
            }
        }
        if let Some(rx) = &mut self.update_rx {
            while let Ok(event) = rx.try_recv() {
                match event {
                    UpdateEvent::Step(step) => {
                        if let Some(st) = &mut self.update_state {
                            st.current_step = step.clone();
                            st.steps_log.push(step);
                        }
                    }
                    UpdateEvent::Success(msg) => {
                        if let Some(st) = &mut self.update_state {
                            st.is_running = false;
                            st.is_done = true;
                            st.success_message = Some(msg.clone());
                        }
                        self.available_update = None;
                        self.messages.push(ChatMessage {
                            role: "system".into(),
                            content: format!("✓ {}", msg),
                            thinking: None,
                        });
                        self.update_rx = None;
                        break;
                    }
                    UpdateEvent::Error(err) => {
                        if let Some(st) = &mut self.update_state {
                            st.is_running = false;
                            st.error = Some(err.clone());
                        }
                        self.fix_toast = Some((
                            "Update error — press /doctor to auto-repair".into(),
                            std::time::Instant::now(),
                        ));
                        self.messages.push(ChatMessage {
                            role: "system".into(),
                            content: format!("Update failed: {}", err),
                            thinking: None,
                        });
                        self.update_rx = None;
                        break;
                    }
                }
            }
        }
    }

    async fn event_loop(&mut self, terminal: &mut Terminal<CrosstermBackend<Stdout>>) -> Result<()> {
        loop {
            self.anim_tick += 1;
            if self.anim_tick % 150 == 0 {
                self.hw_info = probe_hardware_info();
            }
            if self.modal == ActiveModal::MemoryGraph && self.galaxy_auto_spin {
                self.galaxy_yaw += 0.05;
                self.galaxy_anim_spin += 0.02;
            }

            if self.security_scanning {
                self.security_scan_pct = (self.security_scan_pct + 4).min(100);
                self.security_scan_stage = match self.security_scan_pct {
                    0..=18 => "Probing Chromium, Chrome & Brave history & cookie stores...",
                    19..=40 => "Inspecting Firefox & Gecko places.sqlite and cached sessions...",
                    41..=60 => "Harvesting system DNS cache, hosts, and socket routing tables...",
                    61..=80 => "Evaluating 405 Candiru/AdFection threat indicators against artifacts...",
                    81..=99 => "Auditing Doctrine D2 NetGuard: 0 socket calls, 100% air-gapped...",
                    _ => "Scan complete. All integrity checks verified.",
                };
                if self.security_scan_pct >= 100 {
                    self.security_scanning = false;
                    self.security_report = Some(cynapse_core::forensics::run_forensic_scan(self.security_deep_mode));
                }
            }

            if self.security_probe_active {
                self.security_probe_tick += 1;
                if self.security_probe_tick >= 45 {
                    self.security_probe_active = false;
                }
            }

            if self.soup_spawn_requested {
                self.soup_spawn_requested = false;
                let mut selected_model = self.selected_soup_model_name();
                if !selected_model.to_lowercase().contains("f16") {
                    if let Some((f16_idx, sibling)) = self.find_f16_sibling_for(&selected_model) {
                        self.soup_model_idx = f16_idx;
                        selected_model = sibling;
                    }
                }
                let base_path = self.models_dir.join(&selected_model);
                let clean_model = selected_model.trim_end_matches(".gguf");
                let ad_dir = PathBuf::from("models/adapters");
                let _ = std::fs::create_dir_all(&ad_dir);
                let targets_path = ad_dir.join(format!("{}-targets.json", clean_model));
                if self.soup_real_scan.as_ref().map(|s| s.model_name.as_str()) != Some(selected_model.as_str()) {
                    self.run_real_soup_scan();
                }
                if let Some(ref scan) = self.soup_real_scan {
                    let _ = scan.save_targets(&targets_path);
                }

                let epoch_options = [1usize, 3, 5, 10];
                let epochs_val = epoch_options[self.soup_epochs_idx.min(3)];
                let ds = PathBuf::from(&self.soup_dataset_path);
                let is_f16 = selected_model.to_lowercase().contains("f16");
                if !is_f16 {
                    self.soup_is_training = false;
                    self.soup_log = format!(
                        "[GUARD] Pure-Rust Soup requires an F16 base model (selected: {}). Cycle [1] to *-F16.gguf or press 'v' for .cvec.gguf steering.",
                        selected_model
                    );
                } else if !base_path.exists() {
                    self.soup_is_training = false;
                    self.soup_log = format!("[ERROR] Base model not found: {}", base_path.display());
                } else if !ds.is_file() {
                    self.soup_is_training = false;
                    self.soup_log = format!("[ERROR] Dataset not found: {} (press 'g' or set path)", ds.display());
                } else if let Ok(exe) = std::env::current_exe() {
                    let _ = std::fs::create_dir_all("data");
                    let log_path = PathBuf::from("data/soup_train.log");
                    let log_out = std::fs::File::create(&log_path).ok();
                    let log_err = log_out.as_ref().and_then(|f| f.try_clone().ok());
                    let out_f16 = self.models_dir.join(format!("{}-soup-F16.gguf", clean_model));
                    let out_q4 = self.models_dir.join(format!("{}-soup-Q4_K_M.gguf", clean_model));
                    let epochs_str = epochs_val.to_string();
                    let mut cmd = std::process::Command::new(exe);
                    cmd.args([
                        "soup", "train",
                        "--base", &base_path.to_string_lossy(),
                        "--data", &self.soup_dataset_path,
                        "--out", &out_f16.to_string_lossy(),
                        "--q4", &out_q4.to_string_lossy(),
                        "--epochs", &epochs_str,
                    ]);
                    if self.soup_use_streaming && targets_path.is_file() {
                        cmd.args(["--targets", &targets_path.to_string_lossy()]);
                    }
                    if let Some(o) = log_out {
                        cmd.stdout(std::process::Stdio::from(o));
                    }
                    if let Some(e) = log_err {
                        cmd.stderr(std::process::Stdio::from(e));
                    }
                    match cmd.spawn() {
                        Ok(child) => {
                            let pid = child.id();
                            self.soup_child = Some(child);
                            self.soup_is_training = true;
                            self.soup_loss_history.clear();
                            let mode_tag = if self.soup_use_streaming { "Targeted Weak Layers" } else { "Full Cram" };
                            self.soup_log = format!(
                                "[RUNNING pid={} · {}] Live log: {}",
                                pid,
                                mode_tag,
                                log_path.display()
                            );
                            self.toast = Some((
                                format!("🚀 Soup {} started on {} (PID {})", mode_tag, selected_model, pid),
                                std::time::Instant::now(),
                            ));
                        }
                        Err(e) => {
                            self.soup_is_training = false;
                            self.soup_log = format!("[ERROR] Failed to spawn cynapse soup train: {}", e);
                        }
                    }
                }
            }
            if let Some(child) = &mut self.soup_child {
                if let Ok(Some(status)) = child.try_wait() {
                    self.soup_child = None;
                    self.soup_is_training = false;
                    if status.success() && self.soup_train_total > 0 {
                        self.soup_train_step = self.soup_train_total;
                    }
                }
            }
            if (self.modal == ActiveModal::SoupProfiler || self.soup_is_training) && self.anim_tick % 20 == 0 {
                if let Ok(raw) = std::fs::read_to_string("data/soup_train.log") {
                    let mut parsed_losses = Vec::new();
                    for l in raw.lines() {
                        if let Some(rest) = l.strip_prefix("[Step ") {
                            if let Some((nums, tail)) = rest.split_once(']') {
                                if let Some((a, b)) = nums.split_once('/') {
                                    if let (Ok(step), Ok(tot)) = (a.parse::<usize>(), b.parse::<usize>()) {
                                        self.soup_train_step = step;
                                        self.soup_train_total = tot.max(1);
                                    }
                                }
                                if let Some(m_pos) = tail.find("margin=") {
                                    let val_str: String = tail[m_pos + 7..]
                                        .chars()
                                        .take_while(|c| c.is_ascii_digit() || *c == '.' || *c == '-')
                                        .collect();
                                    if let Ok(margin) = val_str.parse::<f32>() {
                                        let pseudo_loss = (2.0 - margin).clamp(0.01, 4.0);
                                        self.soup_train_loss = pseudo_loss;
                                        parsed_losses.push(pseudo_loss);
                                    }
                                }
                            }
                        }
                    }
                    if !parsed_losses.is_empty() {
                        let start = parsed_losses.len().saturating_sub(18);
                        self.soup_loss_history = parsed_losses[start..].to_vec();
                    }
                    if self.soup_is_training || self.soup_train_step > 0 {
                        if let Some(last) = raw.lines().rev().find(|l| !l.trim().is_empty()) {
                            self.soup_log = crate::harness_ui::truncate_chars(last.trim(), 96);
                            if last.contains("\"status\":\"SUCCESS\"") {
                                self.soup_train_step = self.soup_train_total;
                            }
                        }
                    }
                }
            }

            self.poll_stream_events();
            self.poll_download_events();
            self.poll_update_events();
            self.poll_update_notification();
            if !self.is_generating && self.last_activity_at.elapsed() > std::time::Duration::from_secs(300) {
                self.read_receipts = Default::default();
                self.last_activity_at = std::time::Instant::now();
            }
            if !self.is_generating
                && self.last_idle_dream.elapsed() > std::time::Duration::from_secs(600)
                && !self.graph.all().is_empty()
            {
                self.last_idle_dream = std::time::Instant::now();
                let added = cynapse_memory::reflection::run_quick_dream(
                    &self.graph,
                    std::path::Path::new("data/dream_rules.md"),
                )
                .unwrap_or(0);
                if added > 0 {
                    self.dendrite_flash = Some((format!("⚡ Idle Dream +{}", added), std::time::Instant::now()));
                }
            }

            terminal.draw(|f| self.ui(f))?;

            if event::poll(std::time::Duration::from_millis(30))? {
                match event::read()? {
                    Event::Key(key) => {
                        self.last_activity_at = std::time::Instant::now();
                        // Global Interrupt
                        if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
                            self.save_current_session();
                            break;
                        }

                        if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('o') {
                            self.show_tool_details = !self.show_tool_details;
                            continue;
                        }
                        if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('y') {
                            if let Some(last) = self.messages.iter().rev().find(|m| m.role == "assistant") {
                                let code = crate::harness_ui::extract_latest_code_block(&last.content);
                                let ok = crate::harness_ui::copy_to_clipboard(&code);
                                self.toast = Some((
                                    if ok { "Copied latest code block".into() } else { "Clipboard tool (wl-copy/xclip) unavailable".into() },
                                    std::time::Instant::now(),
                                ));
                            }
                            continue;
                        }
                        if key.modifiers.contains(KeyModifiers::CONTROL)
                            && matches!(key.code, KeyCode::Char('1') | KeyCode::Char('2') | KeyCode::Char('3') | KeyCode::Char('4'))
                        {
                            let target = match key.code {
                                KeyCode::Char('1') => 0,
                                KeyCode::Char('2') => 1,
                                KeyCode::Char('3') => 2,
                                _ => 3,
                            };
                            while self.session_tabs.len() <= target {
                                self.session_tabs.push((format!("tab-{}", self.session_tabs.len() + 1), Vec::new()));
                            }
                            self.session_tabs[self.active_tab_idx] = (self.session_id.clone(), std::mem::take(&mut self.messages));
                            self.active_tab_idx = target;
                            let (sid, msgs) = std::mem::take(&mut self.session_tabs[target]);
                            self.session_id = sid;
                            self.messages = msgs;
                            self.toast = Some((format!("Switched to Tab {}", target + 1), std::time::Instant::now()));
                            continue;
                        }
                        if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('a') {
                            if self.modal == ActiveModal::SubagentGrid {
                                self.modal = ActiveModal::None;
                                self.subagent_grid_zoomed = false;
                            } else if self.modal == ActiveModal::None {
                                self.subagent_grid_zoomed = false;
                                self.modal = ActiveModal::SubagentGrid;
                            }
                            continue;
                        }
                        if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('b') {
                            self.sidebar_collapsed = !self.sidebar_collapsed;
                            continue;
                        }
                        if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('d') {
                            self.show_context_drawer = !self.show_context_drawer;
                            if self.show_context_drawer {
                                self.drawer_git_status = std::process::Command::new("git").args(["status", "-s"]).output()
                                    .ok().map(|o| String::from_utf8_lossy(&o.stdout).lines().map(String::from).collect()).unwrap_or_default();
                            }
                            continue;
                        }

                        // Global Paste Shortcut (Ctrl+V)
                        if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('v') {
                            let pasted = std::process::Command::new("wl-paste")
                                .output()
                                .or_else(|_| std::process::Command::new("xclip").args(["-selection", "clipboard", "-o"]).output())
                                .ok()
                                .and_then(|out| String::from_utf8(out.stdout).ok())
                                .map(|s| s.trim().to_string());

                            if let Some(clean_text) = pasted {
                                if self.modal == ActiveModal::ModelPuller && self.puller_step == PullerStep::CustomInput {
                                    self.custom_pull_url.insert_str(self.custom_pull_cursor, &clean_text);
                                    self.custom_pull_cursor += clean_text.len();
                                    continue;
                                } else if self.modal == ActiveModal::None {
                                    self.input.insert_str(self.input_cursor, &clean_text);
                                    self.input_cursor += clean_text.len();
                                    continue;
                                }
                            }
                        }

                        // Handle Modal Inputs
                        if self.modal == ActiveModal::SecurityForensics && self.security_filtering {
                            match key.code {
                                KeyCode::Esc | KeyCode::Enter => {
                                    self.security_filtering = false;
                                }
                                KeyCode::Backspace => {
                                    self.security_ioc_filter.pop();
                                    self.security_scroll_idx = 0;
                                }
                                KeyCode::Tab => {
                                    self.security_cat_filter = (self.security_cat_filter + 1) % 4;
                                    self.security_scroll_idx = 0;
                                }
                                KeyCode::BackTab => {
                                    self.security_cat_filter = (self.security_cat_filter + 3) % 4;
                                    self.security_scroll_idx = 0;
                                }
                                KeyCode::Char(c) => {
                                    self.security_ioc_filter.push(c);
                                    self.security_scroll_idx = 0;
                                }
                                _ => {}
                            }
                            continue;
                        }

                        if self.modal == ActiveModal::SoupProfiler && self.soup_show_benchmark {
                            match key.code {
                                KeyCode::Esc | KeyCode::Char('t') | KeyCode::Char('q') => {
                                    self.soup_show_benchmark = false;
                                }
                                _ => {}
                            }
                            continue;
                        }

                        if self.modal == ActiveModal::SoupProfiler && self.soup_show_adapters {
                            match key.code {
                                KeyCode::Esc | KeyCode::Char('a') | KeyCode::Char('q') => {
                                    self.soup_show_adapters = false;
                                }
                                KeyCode::Up => {
                                    self.soup_gallery_idx = self.soup_gallery_idx.saturating_sub(1);
                                }
                                KeyCode::Down => {
                                    self.soup_gallery_idx = self.soup_gallery_idx.saturating_add(1);
                                }
                                _ => {}
                            }
                            continue;
                        }

                        if self.modal == ActiveModal::SoupProfiler && self.soup_dataset_editing {
                            match key.code {
                                KeyCode::Esc | KeyCode::Enter => {
                                    self.soup_dataset_editing = false;
                                }
                                KeyCode::Backspace => {
                                    self.soup_dataset_path.pop();
                                }
                                KeyCode::Char(c) => {
                                    self.soup_dataset_path.push(c);
                                }
                                _ => {}
                            }
                            continue;
                        }

                        if self.modal != ActiveModal::None {
                            if self.modal == ActiveModal::ModelPuller {
                                match self.puller_step {
                                    PullerStep::CuratedList => match key.code {
                                        KeyCode::Esc | KeyCode::Char('q') => {
                                            self.modal = ActiveModal::None;
                                        }
                                        KeyCode::Up => {
                                            let cat_len = cynapse_core::downloader::CURATED_MODELS_CATALOG.len() + 1;
                                            if self.selected_pull_idx > 0 {
                                                self.selected_pull_idx -= 1;
                                            } else {
                                                self.selected_pull_idx = cat_len.saturating_sub(1);
                                            }
                                        }
                                        KeyCode::Down => {
                                            let cat_len = cynapse_core::downloader::CURATED_MODELS_CATALOG.len() + 1;
                                            if self.selected_pull_idx + 1 < cat_len {
                                                self.selected_pull_idx += 1;
                                            } else {
                                                self.selected_pull_idx = 0;
                                            }
                                        }
                                        KeyCode::Char('c') | KeyCode::Tab => {
                                            self.puller_step = PullerStep::CustomInput;
                                            self.custom_pull_url.clear();
                                            self.custom_pull_cursor = 0;
                                        }
                                        KeyCode::Enter => {
                                            let cat = cynapse_core::downloader::CURATED_MODELS_CATALOG;
                                            let custom_idx = cat.len();
                                            if self.selected_pull_idx == custom_idx {
                                                self.puller_step = PullerStep::CustomInput;
                                                self.custom_pull_url.clear();
                                                self.custom_pull_cursor = 0;
                                            } else if !cat.is_empty() {
                                                let idx = self.selected_pull_idx.min(cat.len() - 1);
                                                let item = &cat[idx];
                                                self.start_hf_download(item.repo_url.to_string(), "Q4_K_M".to_string());
                                            }
                                        }
                                        _ => {}
                                    },
                                    PullerStep::CustomInput => match key.code {
                                        KeyCode::Esc => {
                                            self.puller_step = PullerStep::CuratedList;
                                        }
                                        KeyCode::Left => {
                                            if let Some((idx, _)) = self.custom_pull_url[..self.custom_pull_cursor].char_indices().last() {
                                                self.custom_pull_cursor = idx;
                                            } else {
                                                self.custom_pull_cursor = 0;
                                            }
                                        }
                                        KeyCode::Right => {
                                            if let Some(ch) = self.custom_pull_url[self.custom_pull_cursor..].chars().next() {
                                                self.custom_pull_cursor += ch.len_utf8();
                                            }
                                        }
                                        KeyCode::Char(c) => {
                                            self.custom_pull_url.insert(self.custom_pull_cursor, c);
                                            self.custom_pull_cursor += c.len_utf8();
                                        }
                                        KeyCode::Backspace => {
                                            if let Some((idx, _)) = self.custom_pull_url[..self.custom_pull_cursor].char_indices().last() {
                                                self.custom_pull_url.drain(idx..self.custom_pull_cursor);
                                                self.custom_pull_cursor = idx;
                                            }
                                        }
                                        KeyCode::Enter => {
                                            let trimmed = self.custom_pull_url.trim();
                                            if !trimmed.is_empty() {
                                                if trimmed.ends_with(".gguf") || trimmed.ends_with(".safetensors") || trimmed.ends_with(".bin") || trimmed.contains("/resolve/main/") || trimmed.contains("/blob/main/") {
                                                    self.start_hf_download(trimmed.to_string(), "Q4_K_M".to_string());
                                                } else {
                                                    self.selected_quant_idx = 0;
                                                    self.puller_step = PullerStep::QuantSelect;
                                                }
                                            }
                                        }
                                        _ => {}
                                    },
                                    PullerStep::QuantSelect => match key.code {
                                        KeyCode::Esc => {
                                            self.puller_step = PullerStep::CustomInput;
                                        }
                                        KeyCode::Up => {
                                            self.selected_quant_idx = self.selected_quant_idx.saturating_sub(1);
                                        }
                                        KeyCode::Down => {
                                            if self.selected_quant_idx + 1 < QUANT_OPTIONS.len() {
                                                self.selected_quant_idx += 1;
                                            }
                                        }
                                        KeyCode::Enter => {
                                            let quant = QUANT_OPTIONS[self.selected_quant_idx.min(QUANT_OPTIONS.len() - 1)];
                                            self.start_hf_download(self.custom_pull_url.clone(), quant.to_string());
                                        }
                                        _ => {}
                                    },
                                    PullerStep::Downloading => match key.code {
                                        KeyCode::Esc | KeyCode::Char('q') | KeyCode::Enter => {
                                            self.modal = ActiveModal::None;
                                        }
                                        _ => {}
                                    },
                                }
                                continue;
                            }

                            if self.modal == ActiveModal::PersonaManager && self.persona_editing {
                                if key.modifiers.contains(KeyModifiers::CONTROL) && (key.code == KeyCode::Char('s') || key.code == KeyCode::Char('S')) {
                                    let personas = self.persona_mgr.list_personas();
                                    if !personas.is_empty() {
                                        let idx = self.selected_persona_idx.min(personas.len() - 1);
                                        let name = &personas[idx];
                                        if let Ok(_) = self.persona_mgr.write_file(name, &self.persona_edit_buffer) {
                                            self.invalidate_zone_a_prefix();
                                            self.messages.push(ChatMessage {
                                                role: "system".into(),
                                                content: format!("✓ Persona file '{}.md' updated and saved.", name),
                                                thinking: None,
                                            });
                                        }
                                    }
                                    self.persona_editing = false;
                                    continue;
                                }

                                match key.code {
                                    KeyCode::Esc => {
                                        self.persona_editing = false;
                                    }
                                    KeyCode::Left => {
                                        self.persona_edit_cursor = self.persona_edit_cursor.saturating_sub(1);
                                    }
                                    KeyCode::Right => {
                                        if self.persona_edit_cursor < self.persona_edit_buffer.len() {
                                            self.persona_edit_cursor += 1;
                                        }
                                    }
                                    KeyCode::Char(c) => {
                                        self.persona_edit_buffer.insert(self.persona_edit_cursor, c);
                                        self.persona_edit_cursor += 1;
                                    }
                                    KeyCode::Backspace => {
                                        if self.persona_edit_cursor > 0 {
                                            self.persona_edit_buffer.remove(self.persona_edit_cursor - 1);
                                            self.persona_edit_cursor -= 1;
                                        }
                                    }
                                    KeyCode::Enter => {
                                        self.persona_edit_buffer.insert(self.persona_edit_cursor, '\n');
                                        self.persona_edit_cursor += 1;
                                    }
                                    _ => {}
                                }
                                continue;
                            }

                            if self.modal == ActiveModal::SessionRename {
                                match key.code {
                                    KeyCode::Esc => {
                                        self.modal = ActiveModal::SessionList;
                                    }
                                    KeyCode::Char(c) => {
                                        self.session_rename_buf.push(c);
                                    }
                                    KeyCode::Backspace => {
                                        self.session_rename_buf.pop();
                                    }
                                    KeyCode::Enter => {
                                        let new_name = self.session_rename_buf.trim().to_string();
                                        if !new_name.is_empty() {
                                            let sessions = self.session_mgr.list_sessions();
                                            if !sessions.is_empty() {
                                                let idx = self.selected_session_idx.min(sessions.len() - 1);
                                                let old_id = sessions[idx].session_id.clone();
                                                if old_id != new_name {
                                                    match self.session_mgr.rename_session(&old_id, &new_name) {
                                                        Ok(_) => {
                                                            if self.session_id == old_id {
                                                                self.session_id = new_name.clone();
                                                            }
                                                            self.messages.push(ChatMessage {
                                                                role: "system".into(),
                                                                content: format!("Renamed session from '{}' to '{}'", old_id, new_name),
                                                                thinking: None,
                                                            });
                                                        }
                                                        Err(e) => {
                                                            self.messages.push(ChatMessage {
                                                                role: "system".into(),
                                                                content: format!("Failed to rename session: {}", e),
                                                                thinking: None,
                                                            });
                                                        }
                                                    }
                                                }
                                            }
                                        }
                                        self.modal = ActiveModal::SessionList;
                                    }
                                    _ => {}
                                }
                                continue;
                            }

                            if self.modal == ActiveModal::ToolApproval {
                                if let Some(ref mut pending) = self.pending_approval {
                                    if pending.edit_mode {
                                        match key.code {
                                            KeyCode::Esc => {
                                                pending.edit_mode = false;
                                            }
                                            KeyCode::Tab => {
                                                if pending.editing_arg == 0 {
                                                    pending.arg1 = pending.edit_buffer.clone();
                                                    pending.editing_arg = 1;
                                                    pending.edit_buffer = pending.arg2.clone().unwrap_or_default();
                                                } else {
                                                    pending.arg2 = Some(pending.edit_buffer.clone());
                                                    pending.editing_arg = 0;
                                                    pending.edit_buffer = pending.arg1.clone();
                                                }
                                            }
                                            KeyCode::Enter => {
                                                if pending.editing_arg == 0 {
                                                    pending.arg1 = pending.edit_buffer.clone();
                                                } else {
                                                    pending.arg2 = Some(pending.edit_buffer.clone());
                                                }
                                                pending.edit_mode = false;
                                            }
                                            KeyCode::Backspace => {
                                                pending.edit_buffer.pop();
                                            }
                                            KeyCode::Char(c) => {
                                                pending.edit_buffer.push(c);
                                            }
                                            _ => {}
                                        }
                                        continue;
                                    } else if let KeyCode::Char('e') | KeyCode::Char('E') = key.code {
                                        pending.edit_mode = true;
                                        pending.editing_arg = 0;
                                        pending.edit_buffer = pending.arg1.clone();
                                        continue;
                                    }
                                }
                            }

                            if self.modal == ActiveModal::SubagentGrid {
                                let tasks = self.subagent_mgr.list_tasks();
                                let n = tasks.len();
                                match key.code {
                                    KeyCode::Esc | KeyCode::Char('q') => {
                                        if self.subagent_grid_zoomed {
                                            self.subagent_grid_zoomed = false;
                                        } else {
                                            self.modal = ActiveModal::None;
                                        }
                                    }
                                    KeyCode::Tab | KeyCode::Right | KeyCode::Down if n > 0 => {
                                        self.subagent_grid_idx = (self.subagent_grid_idx + 1) % n;
                                    }
                                    KeyCode::BackTab | KeyCode::Left | KeyCode::Up if n > 0 => {
                                        self.subagent_grid_idx = if self.subagent_grid_idx == 0 { n - 1 } else { self.subagent_grid_idx - 1 };
                                    }
                                    KeyCode::Enter if n > 0 => {
                                        self.subagent_grid_zoomed = !self.subagent_grid_zoomed;
                                    }
                                    KeyCode::Char('y') | KeyCode::Char('Y') if n > 0 => {
                                        let focused = &tasks[self.subagent_grid_idx.min(n - 1)];
                                        if self.pending_approval.as_ref().map(|p| p.task_id) == Some(focused.id) {
                                            self.handle_approval_decision(true);
                                        }
                                    }
                                    KeyCode::Char('n') | KeyCode::Char('N') if n > 0 => {
                                        let focused = &tasks[self.subagent_grid_idx.min(n - 1)];
                                        if self.pending_approval.as_ref().map(|p| p.task_id) == Some(focused.id) {
                                            self.handle_approval_decision(false);
                                        }
                                    }
                                    KeyCode::Char('k') | KeyCode::Char('K') if n > 0 => {
                                        let focused = &tasks[self.subagent_grid_idx.min(n - 1)];
                                        let _ = self.subagent_mgr.cancel_task(focused.id);
                                    }
                                    _ => {}
                                }
                                continue;
                            }

                            match key.code {
                                KeyCode::Esc | KeyCode::Char('q') => {
                                    if self.modal == ActiveModal::SoupProfiler && (self.soup_show_benchmark || self.soup_show_adapters) {
                                        self.soup_show_benchmark = false;
                                        self.soup_show_adapters = false;
                                    } else if self.modal == ActiveModal::ToolApproval {
                                        self.handle_approval_decision(false);
                                    } else if self.modal == ActiveModal::ThemePicker {
                                        self.theme = crate::theme::load_theme();
                                        self.modal = ActiveModal::None;
                                    } else {
                                        self.modal = ActiveModal::None;
                                    }
                                }
                                KeyCode::Tab => {
                                    if self.modal == ActiveModal::SoupProfiler {
                                        self.soup_field_idx = (self.soup_field_idx + 1) % 6;
                                    } else if self.modal == ActiveModal::SecurityForensics {
                                        if self.security_tab == 1 {
                                            self.security_cat_filter = (self.security_cat_filter + 1) % 4;
                                            self.security_scroll_idx = 0;
                                        } else {
                                            self.security_tab = (self.security_tab + 1) % 4;
                                            self.security_scroll_idx = 0;
                                        }
                                    }
                                }
                                KeyCode::BackTab => {
                                    if self.modal == ActiveModal::SoupProfiler {
                                        self.soup_field_idx = if self.soup_field_idx > 0 { self.soup_field_idx - 1 } else { 5 };
                                    } else if self.modal == ActiveModal::SecurityForensics {
                                        if self.security_tab == 1 {
                                            self.security_cat_filter = (self.security_cat_filter + 3) % 4;
                                            self.security_scroll_idx = 0;
                                        } else {
                                            self.security_tab = if self.security_tab > 0 { self.security_tab - 1 } else { 3 };
                                            self.security_scroll_idx = 0;
                                        }
                                    }
                                }
                                KeyCode::Left => match self.modal {
                                    ActiveModal::SecurityForensics => {
                                        self.security_tab = if self.security_tab > 0 { self.security_tab - 1 } else { 3 };
                                        self.security_scroll_idx = 0;
                                    }
                                    ActiveModal::MemoryGraph => {
                                        self.galaxy_yaw -= 0.15;
                                    }
                                    ActiveModal::SoupProfiler => match self.soup_field_idx {
                                        0 => {
                                            self.soup_model_idx = self.soup_model_idx.saturating_sub(1);
                                            self.run_real_soup_scan();
                                        }
                                        2 => self.soup_use_streaming = !self.soup_use_streaming,
                                        3 => self.soup_lora_rank_idx = if self.soup_lora_rank_idx > 0 { self.soup_lora_rank_idx - 1 } else { 3 },
                                        4 => self.soup_epochs_idx = if self.soup_epochs_idx > 0 { self.soup_epochs_idx - 1 } else { 3 },
                                        _ => {}
                                    },
                                    _ => {}
                                },
                                KeyCode::Right => match self.modal {
                                    ActiveModal::SecurityForensics => {
                                        self.security_tab = (self.security_tab + 1) % 4;
                                        self.security_scroll_idx = 0;
                                    }
                                    ActiveModal::MemoryGraph => {
                                        self.galaxy_yaw += 0.15;
                                    }
                                    ActiveModal::SoupProfiler => match self.soup_field_idx {
                                        0 => {
                                            self.soup_model_idx += 1;
                                            self.run_real_soup_scan();
                                        }
                                        2 => self.soup_use_streaming = !self.soup_use_streaming,
                                        3 => self.soup_lora_rank_idx = (self.soup_lora_rank_idx + 1) % 4,
                                        4 => self.soup_epochs_idx = (self.soup_epochs_idx + 1) % 4,
                                        _ => {}
                                    },
                                    _ => {}
                                },
                                KeyCode::Up => match self.modal {
                                    ActiveModal::SecurityForensics => {
                                        self.security_scroll_idx = self.security_scroll_idx.saturating_sub(1);
                                    }
                                    ActiveModal::SoupProfiler => {
                                        if self.soup_show_adapters {
                                            self.soup_gallery_idx = self.soup_gallery_idx.saturating_sub(1);
                                        } else if !self.soup_show_benchmark {
                                            self.soup_field_idx = if self.soup_field_idx > 0 { self.soup_field_idx - 1 } else { 5 };
                                        }
                                    }
                                    ActiveModal::MemoryGraph => {
                                        self.galaxy_pitch -= 0.15;
                                    }
                                    ActiveModal::MemoryDrawer => {
                                        self.selected_memory_idx = self.selected_memory_idx.saturating_sub(1);
                                    }
                                    ActiveModal::ModelList => {
                                        self.selected_model_idx = self.selected_model_idx.saturating_sub(1);
                                    }
                                    ActiveModal::SessionList => {
                                        self.selected_session_idx = self.selected_session_idx.saturating_sub(1);
                                    }
                                    ActiveModal::ThemePicker => {
                                        let all_themes = crate::theme::AppTheme::all();
                                        if self.selected_theme_idx > 0 {
                                            self.selected_theme_idx -= 1;
                                        } else {
                                            self.selected_theme_idx = all_themes.len().saturating_sub(1);
                                        }
                                        self.theme = all_themes[self.selected_theme_idx];
                                    }
                                    ActiveModal::PersonaManager => {
                                        self.selected_persona_idx = self.selected_persona_idx.saturating_sub(1);
                                    }
                                    ActiveModal::Bots => {
                                        self.selected_bot_idx = self.selected_bot_idx.saturating_sub(1);
                                    }
                                    ActiveModal::SynapseManager => {
                                        if self.selected_synapse_idx > 0 {
                                            self.selected_synapse_idx -= 1;
                                        }
                                    }
                                    ActiveModal::CommandPalette => {
                                        if self.palette_selected_idx > 0 {
                                            self.palette_selected_idx -= 1;
                                        } else {
                                            self.palette_selected_idx = SLASH_COMMANDS.len().saturating_sub(1);
                                        }
                                    }
                                    _ => {}
                                },
                                KeyCode::Down => match self.modal {
                                    ActiveModal::SecurityForensics => {
                                        self.security_scroll_idx += 1;
                                    }
                                    ActiveModal::SoupProfiler => {
                                        if self.soup_show_adapters {
                                            let count = std::fs::read_dir("models/adapters")
                                                .map(|rd| rd.flatten().filter(|e| e.path().is_file()).count())
                                                .unwrap_or(0);
                                            if count > 0 && self.soup_gallery_idx + 1 < count {
                                                self.soup_gallery_idx += 1;
                                            }
                                        } else if !self.soup_show_benchmark {
                                            self.soup_field_idx = (self.soup_field_idx + 1) % 6;
                                        }
                                    }
                                    ActiveModal::MemoryGraph => {
                                        self.galaxy_pitch += 0.15;
                                    }
                                    ActiveModal::MemoryDrawer => {
                                        self.selected_memory_idx = self.selected_memory_idx.saturating_add(1);
                                    }
                                    ActiveModal::ModelList => {
                                        self.selected_model_idx = self.selected_model_idx.saturating_add(1);
                                    }
                                    ActiveModal::SessionList => {
                                        let sessions = self.session_mgr.list_sessions();
                                        if !sessions.is_empty() && self.selected_session_idx + 1 < sessions.len() {
                                            self.selected_session_idx += 1;
                                        }
                                    }
                                    ActiveModal::ThemePicker => {
                                        let all_themes = crate::theme::AppTheme::all();
                                        self.selected_theme_idx = (self.selected_theme_idx + 1) % all_themes.len();
                                        self.theme = all_themes[self.selected_theme_idx];
                                    }
                                    ActiveModal::PersonaManager => {
                                        self.selected_persona_idx = self.selected_persona_idx.saturating_add(1);
                                    }
                                    ActiveModal::Bots => {
                                        self.selected_bot_idx = self.selected_bot_idx.saturating_add(1);
                                    }
                                    ActiveModal::SynapseManager => {
                                        let reg = cynapse_core::synapse::SynapseRegistry::global();
                                        let count = reg.list_synapses().len();
                                        if count > 0 && self.selected_synapse_idx + 1 < count {
                                            self.selected_synapse_idx += 1;
                                        }
                                    }
                                    ActiveModal::CommandPalette => {
                                        self.palette_selected_idx = (self.palette_selected_idx + 1) % SLASH_COMMANDS.len().max(1);
                                    }
                                    _ => {}
                                },
                                KeyCode::Char('d') | KeyCode::Delete => match self.modal {
                                    ActiveModal::SecurityForensics => {
                                        self.security_deep_mode = !self.security_deep_mode;
                                        self.trigger_security_scan();
                                    }
                                    ActiveModal::MemoryDrawer => {
                                        let nodes = self.graph.all();
                                        if !nodes.is_empty() {
                                            let idx = self.selected_memory_idx.min(nodes.len() - 1);
                                            let target_id = nodes[idx].id.clone();
                                            self.graph.delete(&target_id);
                                            if let Some(store) = &self.store {
                                                let _ = store.delete(&target_id);
                                            }
                                            self.messages.push(ChatMessage {
                                                role: "system".into(),
                                                content: format!("Deleted memory node: [[{}]]", target_id),
                                                thinking: None,
                                            });
                                        }
                                    }
                                    ActiveModal::SessionList => {
                                        let sessions = self.session_mgr.list_sessions();
                                        if !sessions.is_empty() {
                                            let idx = self.selected_session_idx.min(sessions.len() - 1);
                                            let sid = sessions[idx].session_id.clone();
                                            let _ = self.session_mgr.delete_session(&sid);
                                            if self.selected_session_idx > 0 && self.selected_session_idx >= sessions.len() - 1 {
                                                self.selected_session_idx = self.selected_session_idx.saturating_sub(1);
                                            }
                                            self.messages.push(ChatMessage {
                                                role: "system".into(),
                                                content: format!("✓ Deleted session: {}", sid),
                                                thinking: None,
                                            });
                                        }
                                    }
                                    _ => {}
                                },
                                KeyCode::Char('/') => match self.modal {
                                    ActiveModal::SecurityForensics => {
                                        if self.security_tab == 1 {
                                            self.security_filtering = true;
                                            self.security_scroll_idx = 0;
                                        }
                                    }
                                    _ => {}
                                },
                                KeyCode::Char('m') | KeyCode::Char('M') if self.modal == ActiveModal::SoupProfiler => {
                                    self.soup_use_streaming = !self.soup_use_streaming;
                                    let mode = if self.soup_use_streaming {
                                        "Targeted Weak Layers Only (Auto-Collected)"
                                    } else {
                                        "Full Model Cram (All Layers)"
                                    };
                                    self.soup_log = format!("[SCOPE] Training mode set to: {}", mode);
                                }
                                KeyCode::Char('g') | KeyCode::Char('G') => match self.modal {
                                    ActiveModal::SoupProfiler => {
                                        if self.soup_dataset_path.is_empty() || std::path::Path::new(&self.soup_dataset_path).is_dir() {
                                            self.soup_dataset_path = "data/train.jsonl".to_string();
                                        }
                                        let out_path = self.soup_dataset_path.clone();
                                        match cynapse_engine::neuron_surgery::synth_cynapse_dataset(std::path::Path::new(&out_path), 88) {
                                            Ok(count) => {
                                                self.soup_log = format!("[SYNTH] {} Cynapse tool-call & DB pairs generated into {}", count, out_path);
                                            }
                                            Err(e) => {
                                                self.soup_log = format!("[ERROR] Dataset synth failed: {}", e);
                                            }
                                        }
                                    }
                                    _ => {}
                                },
                                KeyCode::Char('t') | KeyCode::Char('T') => match self.modal {
                                    ActiveModal::SoupProfiler => {
                                        self.soup_show_benchmark = !self.soup_show_benchmark;
                                    }
                                    _ => {}
                                },
                                KeyCode::Char('a') | KeyCode::Char('A') => match self.modal {
                                    ActiveModal::SecurityForensics => {
                                        let scanned = self.scan_models_sync();
                                        if let Some(m) = scanned.iter()
                                            .find(|m| m.name.to_lowercase().contains("cyber"))
                                            .or_else(|| scanned.iter().find(|m| m.name.to_lowercase().contains("lfm3")))
                                        {
                                            self.active_model_name = m.name.clone();
                                            self.active_model_quant = m.quant.clone();
                                            self.active_model_size = m.size_str.clone();
                                            self.active_model_source = m.source.clone();
                                            self.recompute_tier();
                                            self.preload_active_model();
                                        }
                                        let summary = self.security_report.as_ref().map(|r| {
                                            format!(
                                                "Analyze this local Zero-Breach scan on {} ({}): {} artifacts scanned, {} IOCs loaded, {} findings. Suggest safe defensive triage & containment steps.",
                                                r.platform, r.hardware, r.total_artifacts_scanned, r.iocs_loaded, r.findings.len()
                                            )
                                        }).unwrap_or_else(|| "Analyze my system security posture and suggest safe defensive triage steps.".to_string());
                                        self.input = summary;
                                        self.input_cursor = self.input.len();
                                        self.modal = ActiveModal::None;
                                        self.messages.push(ChatMessage {
                                            role: "system".into(),
                                            content: format!("[CyberRescue AI] Active model: {}. Press Enter to analyze scan or edit your security question.", self.active_model_name),
                                            thinking: None,
                                        });
                                    }
                                    ActiveModal::SoupProfiler => {
                                        self.soup_show_adapters = !self.soup_show_adapters;
                                        self.soup_gallery_idx = 0;
                                    }
                                    _ => {}
                                },
                                KeyCode::Char('s') | KeyCode::Char('S') => match self.modal {
                                    ActiveModal::SecurityForensics => {
                                        self.security_probe_active = true;
                                        self.security_probe_tick = 0;
                                    }
                                    ActiveModal::SoupProfiler => {
                                        self.run_real_soup_scan();
                                    }
                                    _ => {}
                                },
                                KeyCode::Char(' ') => match self.modal {
                                    ActiveModal::SoupProfiler => {
                                        match self.soup_field_idx {
                                            0 => {
                                                self.soup_model_idx += 1;
                                                self.run_real_soup_scan();
                                            }
                                            1 => self.soup_dataset_editing = true,
                                            2 => self.soup_use_streaming = !self.soup_use_streaming,
                                            3 => self.soup_lora_rank_idx = (self.soup_lora_rank_idx + 1) % 4,
                                            4 => self.soup_epochs_idx = (self.soup_epochs_idx + 1) % 4,
                                            5 => {
                                                self.toggle_soup_training();
                                            }
                                            _ => {}
                                        }
                                    }
                                    ActiveModal::SynapseManager => {
                                        let reg = cynapse_core::synapse::SynapseRegistry::global();
                                        let synapses = reg.list_synapses();
                                        if !synapses.is_empty() {
                                            let idx = self.selected_synapse_idx.min(synapses.len() - 1);
                                            let syn = &synapses[idx];
                                            let current = syn.enabled.unwrap_or(true);
                                            let _ = reg.set_enabled(&syn.name, !current);
                                        }
                                    }
                                    ActiveModal::MemoryGraph => {
                                        self.galaxy_auto_spin = !self.galaxy_auto_spin;
                                    }
                                    _ => {}
                                },
                                KeyCode::Char('p') | KeyCode::Char('P') => match self.modal {
                                    ActiveModal::SecurityForensics => {
                                        self.security_probe_active = true;
                                        self.security_probe_tick = 0;
                                    }
                                    ActiveModal::MemoryDrawer | ActiveModal::MemoryGraph => {
                                        let nodes = self.graph.all();
                                        if !nodes.is_empty() {
                                            let idx = self.selected_memory_idx.min(nodes.len() - 1);
                                            let mut target_node = nodes[idx].clone();
                                            let pinned = target_node.tags.iter().any(|t| t == "pinned");
                                            if pinned {
                                                target_node.tags.retain(|t| t != "pinned");
                                            } else {
                                                target_node.tags.push("pinned".into());
                                            }
                                            self.graph.insert_hydrated(target_node.clone());
                                            if let Some(store) = &self.store {
                                                let _ = store.save(&target_node);
                                            }
                                            let status_str = if pinned { "Unpinned" } else { "📌 Pinned (Permanent / Immortal)" };
                                            self.messages.push(ChatMessage {
                                                role: "system".into(),
                                                content: format!("{} memory node: [[{}]]", status_str, target_node.id),
                                                thinking: None,
                                            });
                                        }
                                    }
                                    _ => {}
                                },
                                KeyCode::Char('+') | KeyCode::Char('=') if self.modal == ActiveModal::MemoryGraph => {
                                    self.galaxy_zoom = (self.galaxy_zoom - 3.5).clamp(14.0, 72.0);
                                }
                                KeyCode::Char('-') if self.modal == ActiveModal::MemoryGraph => {
                                    self.galaxy_zoom = (self.galaxy_zoom + 3.5).clamp(14.0, 72.0);
                                }
                                KeyCode::Char('[') if self.modal == ActiveModal::MemoryGraph => {
                                    self.dendrite_time_pct = (self.dendrite_time_pct - 0.1).clamp(0.1, 1.0);
                                }
                                KeyCode::Char(']') if self.modal == ActiveModal::MemoryGraph => {
                                    self.dendrite_time_pct = (self.dendrite_time_pct + 0.1).clamp(0.1, 1.0);
                                }
                                KeyCode::Char('v') | KeyCode::Char('V') if self.modal == ActiveModal::SoupProfiler => {
                                    // Pure-Rust zero-backprop Neuron Surgery: extract contrast direction,
                                    // verify against 16 equal-norm random controls, and export .cvec.gguf.
                                    let dim = 64usize;
                                    let mut pos_vec = vec![0.0f32; dim];
                                    let neg_vec = vec![-0.25f32; dim];
                                    let ds_text = std::fs::read_to_string(&self.soup_dataset_path).unwrap_or_default();
                                    for (idx, b) in ds_text.bytes().take(512).enumerate() {
                                        pos_vec[idx % dim] += (b as f32) / 255.0;
                                    }
                                    if ds_text.is_empty() {
                                        for (idx, v) in pos_vec.iter_mut().enumerate() {
                                            *v = ((idx as f32) * 0.27).cos() + 0.5;
                                        }
                                    }
                                    let (dir, norm) = cynapse_engine::neuron_surgery::compute_contrast_direction(&[&pos_vec], &[&neg_vec]);
                                    let delta: Vec<f32> = pos_vec.iter().zip(neg_vec.iter()).map(|(a, b)| a - b).collect();
                                    let null_pct = cynapse_engine::neuron_surgery::null_control_percentile(&dir, &delta, 16, 7919);
                                    let out_path = PathBuf::from("models/vectors/soup_steered.cvec.gguf");
                                    let layer_vecs = vec![(14usize, dir.clone()), (22usize, dir)];
                                    match cynapse_engine::neuron_surgery::evaluate_and_commit_cvec(
                                        &out_path,
                                        "qwen3",
                                        &layer_vecs,
                                        null_pct,
                                        0.90,
                                        0.50,
                                        0.50 + (norm.min(1.0) * 0.1),
                                    ) {
                                        Ok(cynapse_engine::neuron_surgery::EditGateOutcome::Committed { null_pct }) => {
                                            self.soup_log = format!(
                                                "[✓ NEURON SURGERY] Exported {} (norm={:.2}, null_pct={:.0}%)",
                                                out_path.display(),
                                                norm,
                                                null_pct * 100.0
                                            );
                                            self.toast = Some((
                                                format!("Exported {} (null {:.0}%)", out_path.display(), null_pct * 100.0),
                                                std::time::Instant::now(),
                                            ));
                                        }
                                        Ok(cynapse_engine::neuron_surgery::EditGateOutcome::Withdrawn { reason }) => {
                                            self.soup_log = format!("[WITHDRAWN] Model unchanged: {}", reason);
                                            self.toast = Some((format!("Edit withdrawn: {}", reason), std::time::Instant::now()));
                                        }
                                        Err(e) => {
                                            self.soup_log = format!("[ERROR] .cvec.gguf export failed: {}", e);
                                        }
                                    }
                                }
                                KeyCode::Char('e') | KeyCode::Char('E') => match self.modal {
                                    ActiveModal::SecurityForensics => {
                                        if let Some(rep) = &self.security_report {
                                            let json = rep.to_json();
                                            let out_dir = PathBuf::from("data");
                                            let _ = std::fs::create_dir_all(&out_dir);
                                            let out_path = out_dir.join("forensics_report.json");
                                            if std::fs::write(&out_path, json).is_ok() {
                                                self.messages.push(ChatMessage {
                                                    role: "system".into(),
                                                    content: format!("[✓ EXPORT] Digital forensics report written to: {}", out_path.display()),
                                                    thinking: None,
                                                });
                                            }
                                        }
                                    }
                                    ActiveModal::SoupProfiler => {
                                        self.soup_field_idx = 1;
                                        self.soup_dataset_editing = true;
                                    }
                                    ActiveModal::PersonaManager => {
                                        let personas = self.persona_mgr.list_personas();
                                        if !personas.is_empty() {
                                            let idx = self.selected_persona_idx.min(personas.len() - 1);
                                            let name = &personas[idx];
                                            self.persona_edit_buffer = self.persona_mgr.read_file_or_empty(name);
                                            self.persona_edit_cursor = self.persona_edit_buffer.len();
                                            self.persona_editing = true;
                                        }
                                    }
                                    _ => {}
                                },
                                KeyCode::Char('1') => match self.modal {
                                    ActiveModal::SecurityForensics => { self.security_tab = 0; self.security_scroll_idx = 0; }
                                    _ => {}
                                },
                                KeyCode::Char('2') => match self.modal {
                                    ActiveModal::SecurityForensics => { self.security_tab = 1; self.security_scroll_idx = 0; }
                                    _ => {}
                                },
                                KeyCode::Char('3') => match self.modal {
                                    ActiveModal::SecurityForensics => { self.security_tab = 2; self.security_scroll_idx = 0; }
                                    _ => {}
                                },
                                KeyCode::Char('4') => match self.modal {
                                    ActiveModal::SecurityForensics => { self.security_tab = 3; self.security_scroll_idx = 0; }
                                    _ => {}
                                },
                                KeyCode::Char('r') | KeyCode::F(5) => match self.modal {
                                    ActiveModal::SecurityForensics => {
                                        self.trigger_security_scan();
                                    }
                                    ActiveModal::Doctor => {
                                        let db_path = dirs::home_dir().map(|h| h.join(".cynapse").join("dendrite.db")).unwrap_or_else(|| PathBuf::from("data/dendrite.db"));
                                        let doctor = cynapse_core::doctor::CynapseDoctor::new(self.models_dir.clone(), db_path, true);
                                        self.doctor_report = Some(doctor.run_diagnostics());
                                    }
                                    ActiveModal::SessionList => {
                                        let sessions = self.session_mgr.list_sessions();
                                        if !sessions.is_empty() {
                                            let idx = self.selected_session_idx.min(sessions.len() - 1);
                                            self.session_rename_buf = sessions[idx].session_id.clone();
                                            self.modal = ActiveModal::SessionRename;
                                        }
                                    }
                                    ActiveModal::PersonaManager => {
                                        self.persona_mgr.set_active_persona(None);
                                        self.invalidate_zone_a_prefix();
                                        self.messages.push(ChatMessage {
                                            role: "system".into(),
                                            content: "Persona reset to default Cynapse identity (IDENTITY.md + SOUL.md + USER.md).".into(),
                                            thinking: None,
                                        });
                                    }
                                    _ => {}
                                },
                                KeyCode::Char('y') | KeyCode::Char('Y') => match self.modal {
                                    ActiveModal::ToolApproval => {
                                        self.handle_approval_decision(true);
                                    }
                                    _ => {}
                                },
                                KeyCode::Char('n') | KeyCode::Char('N') => match self.modal {
                                    ActiveModal::ToolApproval => {
                                        self.handle_approval_decision(false);
                                    }
                                    _ => {}
                                },
                                KeyCode::Enter => match self.modal {
                                    ActiveModal::SecurityForensics => {
                                        self.trigger_security_scan();
                                    }
                                    ActiveModal::SoupProfiler => {
                                        if self.soup_show_benchmark || self.soup_show_adapters {
                                            self.soup_show_benchmark = false;
                                            self.soup_show_adapters = false;
                                        } else if self.soup_field_idx == 1 {
                                            self.soup_dataset_editing = !self.soup_dataset_editing;
                                        } else {
                                            self.toggle_soup_training();
                                        }
                                    }
                                    ActiveModal::ToolApproval => {
                                        self.handle_approval_decision(true);
                                    }
                                    ActiveModal::ModelList => {
                                        let scanned = self.scan_models_sync();
                                        if !scanned.is_empty() {
                                            let idx = self.selected_model_idx.min(scanned.len() - 1);
                                            self.active_model_name = scanned[idx].name.clone();
                                            self.active_model_quant = scanned[idx].quant.clone();
                                            self.active_model_size = scanned[idx].size_str.clone();
                                            self.active_model_source = scanned[idx].source.clone();
                                            self.recompute_tier();
                                            self.preload_active_model();
                                            self.messages.push(ChatMessage {
                                                role: "system".into(),
                                                content: format!("Switched active model to: {}", self.active_model_name),
                                                thinking: None,
                                            });
                                        }
                                        self.modal = ActiveModal::None;
                                    }
                                    ActiveModal::SessionList => {
                                        let sessions = self.session_mgr.list_sessions();
                                        if !sessions.is_empty() {
                                            let idx = self.selected_session_idx.min(sessions.len() - 1);
                                            let sid = sessions[idx].session_id.clone();
                                            let _ = self.load_session(&sid);
                                        }
                                        self.modal = ActiveModal::None;
                                    }
                                    ActiveModal::ThemePicker => {
                                        let all_themes = crate::theme::AppTheme::all();
                                        self.theme = all_themes[self.selected_theme_idx.min(all_themes.len() - 1)];
                                        crate::theme::save_theme(self.theme);
                                        self.messages.push(ChatMessage {
                                            role: "system".into(),
                                            content: format!("Visual theme set to: {}", self.theme.name()),
                                            thinking: None,
                                        });
                                        self.modal = ActiveModal::None;
                                    }
                                    ActiveModal::PersonaManager => {
                                        let personas = self.persona_mgr.list_personas();
                                        if !personas.is_empty() {
                                            let idx = self.selected_persona_idx.min(personas.len() - 1);
                                            let selected_name = personas[idx].clone();
                                            self.persona_mgr.set_active_persona(Some(selected_name.clone()));
                                            self.invalidate_zone_a_prefix();
                                            self.messages.push(ChatMessage {
                                                role: "system".into(),
                                                content: format!("Active persona loaded: {}.md", selected_name),
                                                thinking: None,
                                            });
                                        }
                                        self.modal = ActiveModal::None;
                                    }
                                    ActiveModal::Bots => {
                                        let bots = self.bot_registry.list();
                                        if let Some(b) = bots.get(self.selected_bot_idx.min(bots.len().saturating_sub(1))) {
                                            self.input = format!("@{} ", b.slug);
                                            self.input_cursor = self.input.len();
                                        }
                                        self.modal = ActiveModal::None;
                                    }
                                    ActiveModal::SynapseManager => {
                                        let reg = cynapse_core::synapse::SynapseRegistry::global();
                                        let synapses = reg.list_synapses();
                                        if !synapses.is_empty() {
                                            let idx = self.selected_synapse_idx.min(synapses.len() - 1);
                                            let syn = &synapses[idx];
                                            if syn.name == "zero_breach" {
                                                self.trigger_security_scan();
                                                self.modal = ActiveModal::SecurityForensics;
                                            } else if syn.name == "soup" {
                                                self.open_soup_studio();
                                            } else {
                                                let current = syn.enabled.unwrap_or(true);
                                                let _ = reg.set_enabled(&syn.name, !current);
                                            }
                                        }
                                    }
                                    ActiveModal::CommandPalette => {
                                        let sel = SLASH_COMMANDS[self.palette_selected_idx.min(SLASH_COMMANDS.len().saturating_sub(1))].name;
                                        self.modal = ActiveModal::None;
                                        if sel == "/exit" {
                                            self.save_current_session();
                                            break;
                                        } else if sel == "/sdd" || sel == "/eval" {
                                            self.input = format!("{} ", sel);
                                            self.input_cursor = self.input.len();
                                        } else {
                                            let _ = self.handle_slash_command(sel);
                                        }
                                    }
                                    ActiveModal::Updater => {
                                        if let Some(st) = &self.update_state {
                                            if !st.is_running {
                                                self.modal = ActiveModal::None;
                                            }
                                        }
                                    }
                                    _ => {
                                        self.modal = ActiveModal::None;
                                    }
                                },
                                _ => {}
                            }
                            continue;
                        }

                        // Autocomplete Dropdown Navigation
                        let matching_cmds = self.get_matching_commands();
                        let is_autocomplete_active = self.input.starts_with('/') && !self.input.contains(' ') && !matching_cmds.is_empty();

                        if is_autocomplete_active {
                            match key.code {
                                KeyCode::Up => {
                                    if self.autocomplete_idx > 0 {
                                        self.autocomplete_idx -= 1;
                                    } else {
                                        self.autocomplete_idx = matching_cmds.len().saturating_sub(1);
                                    }
                                    continue;
                                }
                                KeyCode::Down => {
                                    if self.autocomplete_idx + 1 < matching_cmds.len() {
                                        self.autocomplete_idx += 1;
                                    } else {
                                        self.autocomplete_idx = 0;
                                    }
                                    continue;
                                }
                                KeyCode::Tab | KeyCode::Right => {
                                    if let Some(cmd) = matching_cmds.get(self.autocomplete_idx) {
                                        self.input = format!("{} ", cmd.name);
                                        self.input_cursor = self.input.len();
                                        self.autocomplete_idx = 0;
                                    }
                                    continue;
                                }
                                KeyCode::Enter => {
                                    if let Some(cmd) = matching_cmds.get(self.autocomplete_idx) {
                                        self.input = cmd.name.to_string();
                                        self.input_cursor = self.input.len();
                                        self.autocomplete_idx = 0;
                                    }
                                }
                                _ => {}
                            }
                        }

                        // Control Key Shortcuts
                        if key.modifiers.contains(KeyModifiers::CONTROL) {
                            match key.code {
                                KeyCode::Char('w') | KeyCode::Char('h') | KeyCode::Backspace => {
                                    self.delete_word_backward();
                                    continue;
                                }
                                KeyCode::Char('t') => {
                                    self.show_thinking = !self.show_thinking;
                                    continue;
                                }
                                KeyCode::Char('a') => {
                                    self.input_cursor = 0;
                                    continue;
                                }
                                KeyCode::Char('e') => {
                                    self.input_cursor = self.input.len();
                                    continue;
                                }
                                KeyCode::Char('u') => {
                                    self.input.clear();
                                    self.input_cursor = 0;
                                    continue;
                                }
                                KeyCode::Char('y') => {
                                    if self.copy_last_code_block() {
                                        self.messages.push(ChatMessage {
                                            role: "system".into(),
                                            content: "✓ Copied code block to system clipboard!".into(),
                                            thinking: None,
                                        });
                                    } else {
                                        self.messages.push(ChatMessage {
                                            role: "system".into(),
                                            content: "Notice: No code block found in response to copy.".into(),
                                            thinking: None,
                                        });
                                    }
                                    continue;
                                }
                                KeyCode::Char('p') => {
                                    self.modal = if self.modal == ActiveModal::CommandPalette {
                                        ActiveModal::None
                                    } else {
                                        self.palette_selected_idx = 0;
                                        ActiveModal::CommandPalette
                                    };
                                    continue;
                                }
                                _ => {}
                            }
                        }

                        // Alt Key Viewport Navigation Shortcuts
                        if key.modifiers.contains(KeyModifiers::ALT) {
                            match key.code {
                                KeyCode::Char('j') | KeyCode::Down => {
                                    self.scroll_down(1);
                                    continue;
                                }
                                KeyCode::Char('k') | KeyCode::Up => {
                                    self.scroll_up(1);
                                    continue;
                                }
                                KeyCode::Char('g') => {
                                    self.scroll_offset = 0;
                                    self.auto_scroll = false;
                                    continue;
                                }
                                KeyCode::Char('G') => {
                                    self.scroll_down(u16::MAX);
                                    continue;
                                }
                                _ => {}
                            }
                        }

                        // Normal / Vim Navigation Mode
                        if self.vim_mode && key.modifiers.is_empty() {
                            match key.code {
                                KeyCode::Char('j') => {
                                    self.scroll_down(1);
                                    continue;
                                }
                                KeyCode::Char('k') => {
                                    self.scroll_up(1);
                                    continue;
                                }
                                KeyCode::Char('g') => {
                                    self.scroll_offset = 0;
                                    self.auto_scroll = false;
                                    continue;
                                }
                                KeyCode::Char('G') => {
                                    self.scroll_down(u16::MAX);
                                    continue;
                                }
                                KeyCode::Char('i') | KeyCode::Char('a') | KeyCode::Enter => {
                                    self.vim_mode = false;
                                    continue;
                                }
                                KeyCode::Char('/') | KeyCode::Char(':') => {
                                    self.palette_selected_idx = 0;
                                    self.modal = ActiveModal::CommandPalette;
                                    self.vim_mode = false;
                                    continue;
                                }
                                KeyCode::Esc => {
                                    self.vim_mode = false;
                                    continue;
                                }
                                _ => {}
                            }
                        }

                        // General Input Field & Viewport Navigation Handling
                        match key.code {
                            KeyCode::Tab => {
                                if let Some((prefix, at_q)) = self.input.rsplit_once('@') {
                                    if !at_q.contains(' ') && !self.input.starts_with('/') {
                                        let matches = crate::harness_ui::fuzzy_file_matches(at_q, 6);
                                        if let Some(picked) = matches.get(self.at_picker_idx.min(matches.len().saturating_sub(1))) {
                                            self.input = format!("{}{} ", prefix, picked);
                                            self.input_cursor = self.input.len();
                                            self.at_picker_idx = 0;
                                            continue;
                                        }
                                    }
                                }
                            }
                            KeyCode::F(6) => {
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
                                    content: format!("Speculative Prompt Lookup Decoding: {}{}", status_str, acc_str),
                                    thinking: None,
                                });
                                continue;
                            }
                            KeyCode::Esc => {
                                if !self.input.is_empty() {
                                    self.input.clear();
                                    self.input_cursor = 0;
                                } else {
                                    self.vim_mode = !self.vim_mode;
                                }
                                self.modal = ActiveModal::None;
                            }
                            KeyCode::Left => {
                                self.input_cursor = self.input.char_indices().map(|(i, _)| i).filter(|&i| i < self.input_cursor).last().unwrap_or(0);
                            }
                            KeyCode::Right => {
                                self.input_cursor = self.input.char_indices().map(|(i, _)| i).find(|&i| i > self.input_cursor).unwrap_or(self.input.len());
                            }
                            KeyCode::Home => {
                                self.input_cursor = 0;
                            }
                            KeyCode::End => {
                                self.input_cursor = self.input.len();
                            }
                            KeyCode::Char(c) => {
                                if self.input.is_empty()
                                    && key.modifiers.is_empty()
                                    && matches!(c, 'f' | 'F')
                                    && self.fix_toast.as_ref().is_some_and(|(_, ts)| ts.elapsed().as_secs_f32() < 4.5)
                                {
                                    self.fix_toast = None;
                                    self.spawn_doctor();
                                    continue;
                                }
                                if self.input.is_empty()
                                    && key.modifiers.is_empty()
                                    && matches!(c, '1' | '2' | '3' | '4')
                                    && self
                                        .messages
                                        .iter()
                                        .rev()
                                        .find(|m| m.role == "assistant")
                                        .is_some_and(|m| m.content.contains("\"quiz\"") || m.content.contains("A2UI"))
                                {
                                    let choice = (c as u8 - b'0') as usize;
                                    self.quiz_score.1 += 1;
                                    self.quiz_score.0 += 1;
                                    self.toast = Some((
                                        format!("Quiz choice #{} recorded (Score: {}/{})", choice, self.quiz_score.0, self.quiz_score.1),
                                        std::time::Instant::now(),
                                    ));
                                    continue;
                                }
                                let safe_cursor = self.input.char_indices().map(|(i, _)| i).chain(std::iter::once(self.input.len())).filter(|&i| i <= self.input_cursor).last().unwrap_or(0);
                                self.input.insert(safe_cursor, c);
                                self.input_cursor = safe_cursor + c.len_utf8();
                                self.autocomplete_idx = 0;
                            }
                            KeyCode::Backspace => {
                                if self.input_cursor > 0 {
                                    if let Some(prev_idx) = self.input.char_indices().map(|(i, _)| i).filter(|&i| i < self.input_cursor).last() {
                                        self.input.remove(prev_idx);
                                        self.input_cursor = prev_idx;
                                    }
                                }
                                self.autocomplete_idx = 0;
                            }
                            KeyCode::Delete => {
                                if self.input_cursor < self.input.len() {
                                    if let Some(target_idx) = self.input.char_indices().map(|(i, _)| i).find(|&i| i >= self.input_cursor) {
                                        self.input.remove(target_idx);
                                        self.input_cursor = target_idx;
                                    }
                                }
                                self.autocomplete_idx = 0;
                            }
                            KeyCode::PageUp => {
                                self.scroll_up(5);
                            }
                            KeyCode::PageDown => {
                                self.scroll_down(5);
                            }
                            KeyCode::Up if key.modifiers.contains(KeyModifiers::CONTROL) => {
                                if !self.prompt_history.is_empty() {
                                    let next = match self.history_idx {
                                        None => self.prompt_history.len().saturating_sub(1),
                                        Some(i) => i.saturating_sub(1),
                                    };
                                    self.history_idx = Some(next);
                                    self.input = self.prompt_history[next].clone();
                                    self.input_cursor = self.input.len();
                                }
                            }
                            KeyCode::Down if key.modifiers.contains(KeyModifiers::CONTROL) => {
                                if let Some(i) = self.history_idx {
                                    if i + 1 < self.prompt_history.len() {
                                        self.history_idx = Some(i + 1);
                                        self.input = self.prompt_history[i + 1].clone();
                                        self.input_cursor = self.input.len();
                                    } else {
                                        self.history_idx = None;
                                        self.input.clear();
                                        self.input_cursor = 0;
                                    }
                                }
                            }
                            KeyCode::Up => {
                                self.scroll_up(2);
                            }
                            KeyCode::Down => {
                                self.scroll_down(2);
                            }
                            KeyCode::Enter => {
                                if self.is_generating {
                                    continue;
                                }
                                let trimmed = self.input.trim().to_string();
                                if trimmed.is_empty() {
                                    continue;
                                }
                                self.input.clear();
                                self.input_cursor = 0;
                                self.history_idx = None;
                                if self.prompt_history.last().map(|s| s.as_str()) != Some(trimmed.as_str()) {
                                    self.prompt_history.push(trimmed.clone());
                                    if self.prompt_history.len() > 200 {
                                        self.prompt_history.remove(0);
                                    }
                                    if let Some(home) = dirs::home_dir() {
                                        let hp = home.join(".cynapse").join("prompt_history");
                                        if let Some(p) = hp.parent() { let _ = std::fs::create_dir_all(p); }
                                        let _ = std::fs::write(&hp, self.prompt_history.join("\n"));
                                    }
                                }

                                // Execute Slash Commands
                                if trimmed == "/todo" || trimmed.starts_with("/todo ") {
                                    let arg = trimmed.strip_prefix("/todo").unwrap_or("").trim();
                                    if arg == "clear" {
                                        self.todo_items.clear();
                                    } else if let Some(rest) = arg.strip_prefix("add ") {
                                        if !rest.trim().is_empty() {
                                            self.todo_items.push((false, rest.trim().to_string()));
                                        }
                                    } else if let Some(num) = arg.strip_prefix("done ").and_then(|s| s.trim().parse::<usize>().ok()) {
                                        if let Some(item) = self.todo_items.get_mut(num.saturating_sub(1)) {
                                            item.0 = true;
                                        }
                                    } else {
                                        let list = if self.todo_items.is_empty() {
                                            "No /todo items. Use `/todo add <task>`, `/todo done <N>`, `/todo clear`.".to_string()
                                        } else {
                                            self.todo_items.iter().enumerate()
                                                .map(|(i, (d, t))| format!("{} {}. {}", if *d { "[✓]" } else { "[●]" }, i + 1, t))
                                                .collect::<Vec<_>>().join("\n")
                                        };
                                        self.messages.push(ChatMessage { role: "system".into(), content: list, thinking: None });
                                    }
                                    continue;
                                }

                                if trimmed == "/queue" || trimmed.starts_with("/queue ") {
                                    let arg = trimmed.strip_prefix("/queue").unwrap_or("").trim();
                                    if arg == "clear" {
                                        self.task_queue.clear();
                                    } else if let Some(rest) = arg.strip_prefix("add ") {
                                        if !rest.trim().is_empty() {
                                            self.task_queue.push_back(rest.trim().to_string());
                                        }
                                    } else if arg == "run" {
                                        if let Some(next_task) = self.task_queue.pop_front() {
                                            self.input = next_task;
                                            self.input_cursor = self.input.len();
                                        }
                                    } else {
                                        let msg = format!("Queue ({} pending). Use `/queue add <task>`, `/queue run`, `/queue clear`.", self.task_queue.len());
                                        self.messages.push(ChatMessage { role: "system".into(), content: msg, thinking: None });
                                    }
                                    continue;
                                }

                                if trimmed == "/auto" {
                                    self.auto_route = !self.auto_route;
                                    self.messages.push(ChatMessage {
                                        role: "system".into(),
                                        content: format!("Dual-Model /auto router (LFM3 fast chat + Ornith coding): {}", if self.auto_route { "ON" } else { "OFF" }),
                                        thinking: None,
                                    });
                                    continue;
                                }

                                if trimmed == "/replay" {
                                    let turns: Vec<_> = self.messages.iter()
                                        .filter(|m| m.role == "user" || m.role == "assistant")
                                        .map(|m| cynapse_core::replay::ReplayTurn { role: m.role.clone(), content: m.content.clone() })
                                        .collect();
                                    let msg = match cynapse_core::replay::save_replay(&self.session_id, &turns) {
                                        Ok(p) => {
                                            self.toast = Some((format!("Replay saved ({} turns)", turns.len()), std::time::Instant::now()));
                                            format!("Saved {} turns for offline replay: `{}`", turns.len(), p.display())
                                        }
                                        Err(e) => format!("Replay save failed: {}", e),
                                    };
                                    self.messages.push(ChatMessage { role: "system".into(), content: msg, thinking: None });
                                    continue;
                                }

                                if trimmed == "/fit" {
                                    let fit = cynapse_core::replay::score_model_fit(&self.active_model_name, self.last_ttft_ms.unwrap_or(2000), self.last_tok_per_sec.max(0.1), true);
                                    self.messages.push(ChatMessage {
                                        role: "system".into(),
                                        content: format!("**Model Fit Score**: `{}` -> **{}/100** (TTFT: {}ms, Speed: {:.1} tok/s)", fit.model, fit.score, fit.ttft_ms, fit.tok_per_sec),
                                        thinking: None,
                                    });
                                    continue;
                                }

                                if trimmed == "/perf" {
                                    let hp = dirs::home_dir().map(|h| h.join(".cynapse").join("bench_history.tsv"));
                                    let msg = hp.and_then(|p| std::fs::read_to_string(p).ok())
                                        .filter(|s| !s.trim().is_empty())
                                        .map(|s| format!("**Benchmark History (`~/.cynapse/bench_history.tsv`)**:\n```tsv\nts\tmodel\tttft_ms\ttok_per_sec\ttokens\n{}\n```", s.lines().rev().take(8).collect::<Vec<_>>().join("\n")))
                                        .unwrap_or_else(|| "No benchmark history yet. Run `cynapse bench --save`.".into());
                                    self.messages.push(ChatMessage { role: "system".into(), content: msg, thinking: None });
                                    continue;
                                }

                                if trimmed == "/diff" {
                                    let out = std::process::Command::new("git").args(["status", "-s"]).output()
                                        .ok().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default();
                                    let diff = std::process::Command::new("git").args(["diff", "--stat"]).output()
                                        .ok().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default();
                                    let body = if out.is_empty() && diff.is_empty() {
                                        "Working tree clean (no uncommitted changes).".to_string()
                                    } else {
                                        format!("**Git Status & Diff**:\n```diff\n{}\n{}\n```", out, diff)
                                    };
                                    self.messages.push(ChatMessage { role: "system".into(), content: body, thinking: None });
                                    continue;
                                }

                                if trimmed == "/export" {
                                    let out_dir = dirs::home_dir().map(|h| h.join(".cynapse").join("exports")).unwrap_or_else(|| PathBuf::from("./exports"));
                                    let _ = std::fs::create_dir_all(&out_dir);
                                    let out_file = out_dir.join(format!("{}.md", self.session_id));
                                    let mut md = format!("# Cynapse Session `{}`\n\n- **Model**: `{}`\n\n", self.session_id, self.active_model_name);
                                    for m in &self.messages {
                                        md.push_str(&format!("## {}\n{}\n\n", m.role.to_uppercase(), m.content));
                                    }
                                    match std::fs::write(&out_file, &md) {
                                        Ok(()) => {
                                            self.toast = Some((format!("Exported {}.md", self.session_id), std::time::Instant::now()));
                                            self.messages.push(ChatMessage { role: "system".into(), content: format!("Exported session transcript to `{}`", out_file.display()), thinking: None });
                                        }
                                        Err(e) => self.messages.push(ChatMessage { role: "error".into(), content: format!("Export failed: {}", e), thinking: None }),
                                    }
                                    continue;
                                }
                                if trimmed == "/exit" || trimmed == "exit" || trimmed == "quit" {
                                    self.save_current_session();
                                    break;
                                }

                                if trimmed == "/undo" {
                                    match cynapse_core::undo::UndoJournal::undo_latest() {
                                        Ok(msg) => {
                                            self.messages.push(ChatMessage {
                                                role: "system".into(),
                                                content: format!("↩ {}", msg),
                                                thinking: None,
                                            });
                                        }
                                        Err(err) => {
                                            self.messages.push(ChatMessage {
                                                role: "error".into(),
                                                content: format!("Undo failed: {}", err),
                                                thinking: None,
                                            });
                                        }
                                    }
                                    continue;
                                }

                                if trimmed == "/clear" || trimmed == "/cls" {
                                    self.messages.clear();
                                    self.read_receipts = Default::default();
                                    self.scroll_offset = 0;
                                    self.auto_scroll = true;
                                    continue;
                                }

                                if self.handle_slash_command(&trimmed) {
                                    continue;
                                }


                                // User Prompt Execution
                                self.messages.push(ChatMessage {
                                    role: "user".into(),
                                    content: trimmed.clone(),
                                    thinking: None,
                                });

                                self.agent_step_count = 0;
                                self.finalization_inflight = false;
                                self.turn_verified = true;
                                self.is_generating = true;
                                self.stream_start_time = Some(std::time::Instant::now());
                                self.first_token_time = None;
                                self.stream_token_count = 0;
                                self.last_tok_per_sec = 0.0;
                                self.last_ttft_ms = None;
                                self.current_thinking_buf.clear();
                                self.current_response_buf.clear();
                                self.auto_scroll = true; // Lock scroll to bottom for incoming response

                                // Build Two-Zone Prompt: Zone A (Pruned Invariant Prefix) & Zone B (Variable Tail)
                                let system_prompt = self.compile_zone_a_for_query(&trimmed);
                                let skip_memory = trimmed.split_whitespace().count() <= 10
                                    && cynapse_core::offline_agent::prune_tools_for_query(&trimmed).is_empty();
                                let memory_prompt = if skip_memory {
                                    String::new()
                                } else {
                                    let mem = self.dendrite_ctx.build_prompt_with_options(&trimmed, 1500, true, false);
                                    if !mem.is_empty() {
                                        let hits = mem.lines().filter(|l| l.starts_with("- ") || l.starts_with("* ")).count().max(1);
                                        self.dendrite_flash = Some((format!("⚡ {} memories recalled", hits), std::time::Instant::now()));
                                    }
                                    mem
                                };

                                let history_context = compact_history_context(&self.messages[..self.messages.len().saturating_sub(1)], 6);

                                let prompt = cynapse_core::offline_agent::compile_zone_b_tail(&memory_prompt, &history_context, &trimmed, None);

                                // Spawn Non-blocking Async LLM Task
                                let (tx, rx) = mpsc::unbounded_channel();
                                self.stream_rx = Some(rx);

                                let tier = self.active_tier;
                                let endpoint = self.tier1_endpoint.clone();
                                let mut model_name = self.active_model_name.clone();
                                if self.auto_route && skip_memory {
                                    if let Ok(entries) = std::fs::read_dir(&self.models_dir) {
                                        if let Some(lfm) = entries.flatten().filter_map(|e| e.file_name().into_string().ok()).find(|n| n.to_lowercase().contains("lfm") && n.ends_with(".gguf")) {
                                            model_name = lfm;
                                        }
                                    }
                                }

                                tokio::spawn(async move {
                                    let res = query_model_stream(
                                        tier,
                                        &endpoint,
                                        &model_name,
                                        &prompt,
                                        &system_prompt,
                                        |ttype, token| {
                                            let _ = tx.send(StreamEvent::Token {
                                                ttype,
                                                text: token.to_string(),
                                            });
                                        },
                                    )
                                    .await;

                                    match res {
                                        Ok(stats) => {
                                            let _ = tx.send(StreamEvent::Done {
                                                tok_per_sec: stats.tok_per_sec,
                                                elapsed_sec: stats.elapsed_sec,
                                            });
                                        }
                                        Err(e) => {
                                            let _ = tx.send(StreamEvent::Error(e.to_string()));
                                        }
                                    }
                                });
                            }
                            _ => {}
                        }
                    }
                    Event::Mouse(mouse) => {
                        match mouse.kind {
                            MouseEventKind::ScrollUp => {
                                self.scroll_up(2);
                            }
                            MouseEventKind::ScrollDown => {
                                self.scroll_down(2);
                            }
                            _ => {}
                        }
                    }
                    Event::Paste(text) => {
                        let clean_text: String = text.chars().filter(|c| !c.is_control() || *c == '\n' || *c == '\t').collect();
                        if self.modal == ActiveModal::ModelPuller && self.puller_step == PullerStep::CustomInput {
                            self.custom_pull_url.insert_str(self.custom_pull_cursor, &clean_text);
                            self.custom_pull_cursor += clean_text.len();
                        } else if self.modal == ActiveModal::None {
                            self.input.insert_str(self.input_cursor, &clean_text);
                            self.input_cursor += clean_text.len();
                        }
                    }
                    _ => {}
                }
            }
        }

        Ok(())
    }

    fn poll_stream_events(&mut self) {
        while let Ok(req) = self.approval_rx.try_recv() {
            if self.pending_approval.is_none() {
                self.pending_approval = Some(PendingToolApproval::new(
                    req.task_id,
                    req.bot_slug,
                    req.tool_name,
                    req.arg1,
                    req.arg2,
                    Some(req.response_tx),
                ));
                self.modal = ActiveModal::ToolApproval;
            } else {
                let _ = req.response_tx.send(false);
            }
        }

        while let Ok(ann) = self.subagent_rx.try_recv() {
            let status_badge = match &ann.status {
                cynapse_core::subagent::SubagentStatus::Done => "✅ Done",
                cynapse_core::subagent::SubagentStatus::Failed(_) => "❌ Failed",
                cynapse_core::subagent::SubagentStatus::Cancelled => "⚠️ Cancelled",
                _ => "ℹ️ Completed",
            };
            print!("\x07");
            let _ = std::io::Write::flush(&mut std::io::stdout());
            self.toast = Some((format!("@{} {}", ann.bot_slug, status_badge), std::time::Instant::now()));
            self.messages.push(ChatMessage {
                role: "system".into(),
                content: format!(
                    "📢 **Subagent Task #{} Announcement** [@{} · {}]:\n{}",
                    ann.task_id, ann.bot_slug, status_badge, ann.result
                ),
                thinking: None,
            });
            self.save_current_session();
        }

        let stalled_ids = self.subagent_mgr.check_and_cancel_stalled_tasks(120_000);
        for id in stalled_ids {
            self.messages.push(ChatMessage {
                role: "system".into(),
                content: format!("=== NOTICE ===\n⚠️ Subagent task #{} stalled (> 2m) and was auto-cancelled.", id),
                thinking: None,
            });
            self.save_current_session();
        }

        let mut events = Vec::new();
        if let Some(rx) = &mut self.stream_rx {
            while let Ok(event) = rx.try_recv() {
                events.push(event);
            }
        }

        let mut finished = false;
        let mut reprompting = false;
        for event in events {
            match event {
                StreamEvent::Token { ttype, text } => {
                    let now = std::time::Instant::now();
                    if let Some(st) = self.stream_start_time {
                        if self.last_ttft_ms.is_none() {
                            self.last_ttft_ms = Some(now.duration_since(st).as_millis() as u64);
                        }
                    }
                    self.stream_token_count += 1;
                    if self.first_token_time.is_none() {
                        self.first_token_time = Some(now);
                    } else if let Some(ft) = self.first_token_time {
                        let gen_elapsed = now.duration_since(ft).as_secs_f64();
                        if gen_elapsed >= 0.05 {
                            self.last_tok_per_sec = (self.stream_token_count.saturating_sub(1)) as f64 / gen_elapsed;
                        }
                    }
                    match ttype {
                        TokenType::Thinking => self.current_thinking_buf.push_str(&text),
                        TokenType::Response => self.current_response_buf.push_str(&text),
                    }
                },
                StreamEvent::LayerProgress { current, total } => {
                    self.current_streaming_layer = Some((current, total));
                },
                StreamEvent::SpeculativeDraft { accepted, total } => {
                    self.speculative_accepted_drafts += accepted;
                    self.speculative_total_drafts += total;
                },
                StreamEvent::Done { tok_per_sec, elapsed_sec } => {
                    self.current_streaming_layer = None;
                    self.last_tok_per_sec = tok_per_sec;
                    self.last_latency_sec = elapsed_sec;
                    if tok_per_sec > 0.0 {
                        if self.throughput_history.len() >= 30 {
                            self.throughput_history.pop_front();
                        }
                        self.throughput_history.push_back(tok_per_sec);
                    }

                    let tools_allowed = !self.finalization_inflight;
                    if self.finalization_inflight {
                        self.finalization_inflight = false;
                        self.agent_step_count = 0;
                    }

                    // Offline Agent: GBNF tool call check (response buffer fallback to thinking buffer) & circular LoopGuard intervention
                    let detected_tools = validate_gbnf_tool_calls(&self.current_response_buf)
                        .or_else(|_| validate_gbnf_tool_calls(&self.current_thinking_buf));

                    if let Ok(tool_calls) = detected_tools {
                        if !tool_calls.is_empty() && tools_allowed {
                            if self.agent_step_count >= MAX_AGENT_STEPS {
                                self.turn_verified = false;
                                self.messages.push(ChatMessage {
                                    role: "system".into(),
                                    content: format!("⚠️ MAX AGENT STEPS REACHED ({} steps): Automated tool execution loop paused to prevent runaway execution.", MAX_AGENT_STEPS),
                                    thinking: None,
                                });

                                let assistant_content = if self.current_response_buf.trim().is_empty() {
                                    let names: Vec<String> = tool_calls.iter().map(|t| format!("`{}`", t.name)).collect();
                                    format!("Executing tools: {}", names.join(", "))
                                } else {
                                    self.current_response_buf.clone()
                                };
                                self.messages.push(ChatMessage {
                                    role: "assistant".into(),
                                    content: assistant_content,
                                    thinking: if self.current_thinking_buf.is_empty() {
                                        None
                                    } else {
                                        Some(self.current_thinking_buf.clone())
                                    },
                                });
                                self.save_current_session();

                                reprompting = true;
                                self.finalization_inflight = true;
                                let (tx, rx) = mpsc::unbounded_channel();
                                self.stream_rx = Some(rx);
                                self.is_generating = true;
                                self.current_thinking_buf.clear();
                                self.current_response_buf.clear();

                                let user_msg = self.messages.iter().rev().find(|m| m.role == "user").map(|m| m.content.as_str()).unwrap_or("").to_string();
                                let system_prompt = self.compile_zone_a_for_query(&user_msg);
                                let memory_prompt = self.dendrite_ctx.build_prompt_with_options(&user_msg, 1500, true, false);
                                let endpoint = self.tier1_endpoint.clone();
                                let model_name = self.active_model_name.clone();

                                let history_context = compact_history_context(&self.messages, 6);

                                let notice = finalization_notice(MAX_AGENT_STEPS);
                                let prompt = cynapse_core::offline_agent::compile_zone_b_tail(
                                    &memory_prompt,
                                    &history_context,
                                    &user_msg,
                                    Some(&notice),
                                );

                                let tier = self.active_tier;
                                tokio::spawn(async move {
                                    let res = query_model_stream(
                                        tier,
                                        &endpoint,
                                        &model_name,
                                        &prompt,
                                        &system_prompt,
                                        |ttype, token| {
                                            let _ = tx.send(StreamEvent::Token { ttype, text: token.to_string() });
                                        },
                                    )
                                    .await;

                                    match res {
                                        Ok(stats) => {
                                            let _ = tx.send(StreamEvent::Done {
                                                tok_per_sec: stats.tok_per_sec,
                                                elapsed_sec: stats.elapsed_sec,
                                            });
                                        }
                                        Err(e) => {
                                            let _ = tx.send(StreamEvent::Error(e.to_string()));
                                        }
                                    }
                                });
                            } else {
                                self.agent_step_count += 1;
                                let mut tool_results: Vec<String> = Vec::new();
                                let mut tool_names: Vec<String> = Vec::new();
                                let mut veto_notices: Vec<String> = Vec::new();
                                let mut all_vetoed = true;

                                let assistant_content = if self.current_response_buf.trim().is_empty() {
                                    let names: Vec<String> = tool_calls.iter().map(|t| format!("`{}`", t.name)).collect();
                                    format!("Executing tools: {}", names.join(", "))
                                } else {
                                    self.current_response_buf.clone()
                                };
                                self.messages.push(ChatMessage {
                                    role: "assistant".into(),
                                    content: assistant_content,
                                    thinking: if self.current_thinking_buf.is_empty() {
                                        None
                                    } else {
                                        Some(self.current_thinking_buf.clone())
                                    },
                                });

                                let partitions = cynapse_core::partition_tool_calls(&tool_calls);
                                for batch in partitions {
                                    for tool_call in &batch {
                                        tool_names.push(tool_call.name.clone());

                                        // System 2 Critic: Pre-execution schema and path verification
                                        if let Err(schema_err) = cynapse_core::offline_agent::validate_tool_call_schema(tool_call, std::path::Path::new(".")) {
                                            self.turn_verified = false;
                                            veto_notices.push(format!("Schema validation failed for `{}`: {}", tool_call.name, schema_err));
                                            tool_results.push(format!("[{}] Schema Error: {}", tool_call.name, schema_err));
                                            continue;
                                        }

                                        match self.loop_guard.check(tool_call) {
                                            Ok(()) => {
                                                all_vetoed = false;
                                                self.loop_guard.record_call(tool_call);
                                                let (tool_output, ok) = self.execute_tool_and_format(tool_call);
                                                if !ok {
                                                    self.turn_verified = false;
                                                }
                                                self.loop_guard.record_outcome(tool_call, &tool_output);
                                                let mut formatted_res = format!("[{}]\n{}", tool_call.name, tool_output);
                                                if let Some(advisory) = self.loop_guard.advisory_notice(tool_call) {
                                                    formatted_res.push_str(&format!("\n\n{}", advisory));
                                                }
                                                tool_results.push(formatted_res);
                                            }
                                            Err(loop_warn) => {
                                                self.turn_verified = false;
                                                self.loop_guard.record_veto(tool_call);
                                                veto_notices.push(format!("Loop intervention for `{}`: {}", tool_call.name, loop_warn));
                                                tool_results.push(format!("[{}] Vetoed: {}", tool_call.name, loop_warn));
                                            }
                                        }
                                    }
                                }

                                let combined_output = tool_results.join("\n\n");
                                self.messages.push(ChatMessage {
                                    role: "system".into(),
                                    content: format!(
                                        "🔧 Tool Batch [{}] Executed (Step {}/{}):\n{}",
                                        tool_names.join(", "),
                                        self.agent_step_count,
                                        MAX_AGENT_STEPS,
                                        combined_output
                                    ),
                                    thinking: None,
                                });
                                self.save_current_session();

                                if !all_vetoed {
                                    reprompting = true;
                                    let (tx, rx) = mpsc::unbounded_channel();
                                    self.stream_rx = Some(rx);
                                    self.is_generating = true;
                                    self.current_thinking_buf.clear();
                                    self.current_response_buf.clear();

                                    let user_msg = self.messages.iter().rev().find(|m| m.role == "user").map(|m| m.content.as_str()).unwrap_or("").to_string();
                                    let system_prompt = self.compile_zone_a_for_query(&user_msg);
                                    let memory_prompt = self.dendrite_ctx.build_prompt_with_options(&user_msg, 1500, true, false);
                                    let endpoint = self.tier1_endpoint.clone();
                                    let model_name = self.active_model_name.clone();

                                    let history_context = compact_history_context(&self.messages, 6);

                                    let tool_instruction = format!(
                                        "Tool Results for `{}`:\n{}\n\nContinue resolution of user request: {}",
                                        tool_names.join(", "),
                                        combined_output,
                                        user_msg
                                    );
                                    let notice_str = if !veto_notices.is_empty() {
                                        Some(veto_notices.join("\n"))
                                    } else {
                                        None
                                    };
                                    let prompt = cynapse_core::offline_agent::compile_zone_b_tail(
                                        &memory_prompt,
                                        &history_context,
                                        &tool_instruction,
                                        notice_str.as_deref(),
                                    );

                                    let tier = self.active_tier;
                                    tokio::spawn(async move {
                                        let res = query_model_stream(
                                            tier,
                                            &endpoint,
                                            &model_name,
                                            &prompt,
                                            &system_prompt,
                                            |ttype, token| {
                                                let _ = tx.send(StreamEvent::Token { ttype, text: token.to_string() });
                                            },
                                        )
                                        .await;

                                        match res {
                                            Ok(stats) => {
                                                let _ = tx.send(StreamEvent::Done {
                                                    tok_per_sec: stats.tok_per_sec,
                                                    elapsed_sec: stats.elapsed_sec,
                                                });
                                            }
                                            Err(e) => {
                                                let _ = tx.send(StreamEvent::Error(e.to_string()));
                                            }
                                        }
                                    });
                                }
                            }
                        }
                    }

                    if !reprompting {
                        let (final_content, final_thinking) = if self.current_response_buf.trim().is_empty() && !self.current_thinking_buf.trim().is_empty() {
                            (self.current_thinking_buf.clone(), None)
                        } else if !self.current_thinking_buf.is_empty() {
                            (self.current_response_buf.clone(), Some(self.current_thinking_buf.clone()))
                        } else {
                            let (clean, thought) = cynapse_core::offline_agent::isolate_thinking_scratchpad(&self.current_response_buf);
                            (clean, thought)
                        };

                        self.messages.push(ChatMessage {
                            role: "assistant".into(),
                            content: final_content,
                            thinking: final_thinking,
                        });
                        self.save_current_session();

                        // Store Turn Log Node into Dendrite Graph & SQLite Store
                        let user_msg = self.messages.iter().rev().find(|m| m.role == "user").map(|m| m.content.clone()).unwrap_or_default();
                        if !user_msg.is_empty() {
                            let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
                            let turn_id = format!("turn_{}", now);
                            let excerpt = user_msg.chars().take(25).collect::<String>();
                            let title = format!("Turn: {}", excerpt);
                            let content = format!("User: {}\n\nAssistant: {}", user_msg, self.current_response_buf);

                            let turn_node = self.graph.upsert(
                                &turn_id,
                                &title,
                                &content,
                                cynapse_memory::graph::NodeType::TurnLog,
                                Some(vec!["#turn".into(), "#chat".into()]),
                            );
                            if let Some(s) = &self.store {
                                let _ = s.save(&turn_node);
                            }

                            // Trigger Async Background Reflection (fire-and-forget out-of-band distillation)
                            let recent_refl_msgs: Vec<ReflMessage> = self.messages
                                .iter()
                                .rev()
                                .take(6)
                                .collect::<Vec<_>>()
                                .into_iter()
                                .rev()
                                .map(|m| {
                                    let role = match m.role.as_str() {
                                        "user" => ReflRole::User,
                                        "assistant" => ReflRole::Assistant,
                                        "system" => ReflRole::System,
                                        _ => ReflRole::Tool,
                                    };
                                    ReflMessage::text(role, m.content.clone())
                                })
                                .collect();
                            self.reflection_worker.spawn_reflection(recent_refl_msgs, self.turn_verified);
                        }

                        self.is_generating = false;
                        finished = true;
                    }
                }
                StreamEvent::Error(err) => {
                    self.current_streaming_layer = None;
                    self.turn_verified = false;
                    self.messages.push(ChatMessage {
                        role: "error".into(),
                        content: format!("Error querying engine: {}", err),
                        thinking: None,
                    });
                    self.is_generating = false;
                    finished = true;
                }
            }
        }
        if finished && !reprompting {
            self.stream_rx = None;
        }
    }

    pub fn render_sparkline(&self) -> String {
        const WAVES_ACTIVE: [&str; 6] = [
            "⡀⣀⣄⣤⣦⣶",
            "⣀⣄⣤⣦⣶⣿",
            "⣄⣤⣦⣶⣿⣶",
            "⣤⣦⣶⣿⣶⣤",
            "⣦⣶⣿⣶⣤⣄",
            "⣶⣿⣶⣤⣄⣀",
        ];
        const WAVES_IDLE: [&str; 4] = [
            "⡀⡀⣀⣀⡀⡀",
            "⡀⣀⣤⣤⣀⡀",
            "⣀⣤⣶⣶⣤⣀",
            "⡀⣀⣤⣤⣀⡀",
        ];

        // Wall-clock time pacing: immune to terminal refresh rate fluctuations
        let millis = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis() as usize)
            .unwrap_or_else(|_| self.anim_tick * 30);

        if self.is_generating || self.last_tok_per_sec > 0.0 {
            // Calm, relaxed wave: 500ms per frame (3.0s complete cycle, half previous speed)
            let idx = (millis / 500) % WAVES_ACTIVE.len();
            format!("[{}]", WAVES_ACTIVE[idx])
        } else {
            // Very gentle ambient idle wave: 1000ms per frame (4.0s cycle)
            let idx = (millis / 1000) % WAVES_IDLE.len();
            format!("[{}]", WAVES_IDLE[idx])
        }
    }

    fn get_matching_commands(&self) -> Vec<&'static SlashCommand> {
        let input = self.input.trim();
        if !input.starts_with('/') {
            return Vec::new();
        }
        let lower = input.to_lowercase();
        SLASH_COMMANDS
            .iter()
            .filter(|cmd| cmd.name.to_lowercase().starts_with(&lower))
            .collect()
    }

    async fn scan_all_models(&self) -> Vec<ModelItem> {
        let mut items = self.scan_models_sync();
        let native_models = fetch_native_models(&self.tier1_endpoint).await;
        for name in native_models {
            if !items.iter().any(|i| i.name == name) {
                items.push(ModelItem {
                    name,
                    source: "Leafcutter Engine".into(),
                    quant: "GGUF".into(),
                    size_str: "Loaded".into(),
                });
            }
        }
        // Sort lightweight Q4 models first so startup doesn't accidentally load 9B+ on low-RAM SBCs
        items.sort_by(|a, b| {
            let score = |m: &ModelItem| -> (u8, String) {
                let n = m.name.to_lowercase();
                let tier = if n.contains("glia-1.7b-v1.5-q4") { 0 }
                    else if n.contains("q4") && !n.contains("9b") { 1 }
                    else if !n.contains("9b") { 2 }
                    else { 3 };
                (tier, n)
            };
            score(a).cmp(&score(b))
        });
        items
    }

    /// Append a system message cleanly (deduplicates verbose `ChatMessage` literals).
    pub(crate) fn push_system_msg(&mut self, content: impl Into<String>) {
        self.messages.push(ChatMessage {
            role: "system".into(),
            content: content.into(),
            thinking: None,
        });
    }

    /// Launch async self-healing Cynapse Doctor modal in one call.
    pub(crate) fn spawn_doctor(&mut self) {
        let db_path = dirs::home_dir()
            .map(|h| h.join(".cynapse").join("dendrite.db"))
            .unwrap_or_else(|| PathBuf::from("data/dendrite.db"));
        let models_dir = self.models_dir.clone();
        let (tx, rx) = mpsc::unbounded_channel();
        self.doctor_rx = Some(rx);
        self.doctor_report = None;
        self.modal = ActiveModal::Doctor;
        std::thread::spawn(move || {
            let doctor = cynapse_core::doctor::CynapseDoctor::new(models_dir, db_path, true);
            let _ = tx.send(doctor.run_diagnostics());
        });
    }

    /// Open `/soup` Studio, preferring an `*-F16.gguf` model on first open so users can train immediately.
    pub(crate) fn open_soup_studio(&mut self) {
        self.modal = ActiveModal::SoupProfiler;
        self.soup_show_benchmark = false;
        self.soup_show_adapters = false;
        let scanned = self.scan_models_sync();
        if !scanned.is_empty() {
            let cur = &scanned[self.soup_model_idx % scanned.len()].name;
            if !cur.to_lowercase().contains("f16") {
                if let Some((idx, _)) = self.find_f16_sibling_for(cur) {
                    self.soup_model_idx = idx;
                } else if let Some(idx) = scanned.iter().position(|m| m.name.to_lowercase().contains("f16")) {
                    self.soup_model_idx = idx;
                }
            }
        }
        self.run_real_soup_scan();
    }

    /// Find a matching or fallback `*-F16.gguf` model index and filename in `scan_models_sync()`.
    pub(crate) fn find_f16_sibling_for(&self, selected_name: &str) -> Option<(usize, String)> {
        let scanned = self.scan_models_sync();
        let stem = selected_name
            .trim_end_matches(".gguf")
            .split('-')
            .take(2)
            .collect::<Vec<_>>()
            .join("-")
            .to_lowercase();
        if !stem.is_empty() {
            if let Some((i, m)) = scanned.iter().enumerate().find(|(_, m)| {
                let low = m.name.to_lowercase();
                low.contains("f16") && low.starts_with(&stem)
            }) {
                return Some((i, m.name.clone()));
            }
        }
        scanned
            .iter()
            .enumerate()
            .find(|(_, m)| m.name.to_lowercase().contains("f16"))
            .map(|(i, m)| (i, m.name.clone()))
    }

    /// Start or halt background `cynapse soup train` cleanly from the TUI.
    pub(crate) fn toggle_soup_training(&mut self) {
        if self.soup_is_training {
            if let Some(mut child) = self.soup_child.take() {
                let _ = child.kill();
                let _ = child.wait();
            }
            self.soup_is_training = false;
            self.soup_spawn_requested = false;
            self.soup_log = "[PAUSED] Training subprocess terminated cleanly by user.".to_string();
            return;
        }
        let ds_path = std::path::Path::new(&self.soup_dataset_path);
        if self.soup_dataset_path.is_empty() || !ds_path.exists() {
            self.soup_log = "[ERROR] Dataset not found! Press 'g' to auto-synthesize.".to_string();
        } else if ds_path.is_dir() {
            self.soup_log = "[ERROR] Target is a directory! Set dataset to data/train.jsonl".to_string();
        } else {
            let ceiling_mb = self.hw_info.ram_total_mb.saturating_sub(512);
            if self.hw_info.ram_used_mb + 350 > ceiling_mb {
                self.soup_log = format!(
                    "[RAM GUARD] Memory ceiling exceeded ({}/{} MB used + 350MB mmap pass). Free ~400 MB first.",
                    self.hw_info.ram_used_mb, self.hw_info.ram_total_mb
                );
            } else {
                self.soup_train_step = 0;
                self.soup_train_total = 0;
                self.soup_train_loss = 0.0;
                self.soup_loss_history.clear();
                self.soup_spawn_requested = true;
                self.soup_log = "Launching pure-Rust F16 layer-streaming trainer...".to_string();
            }
        }
    }

    /// Resolve the GGUF model currently selected inside `/soup`.
    pub(crate) fn selected_soup_model_name(&self) -> String {
        let scanned = self.scan_models_sync();
        if !scanned.is_empty() {
            scanned[self.soup_model_idx % scanned.len()].name.clone()
        } else {
            self.active_model_name.clone()
        }
    }

    /// Run a real zero-copy mmap GGUF tensor pathology scan across all `blk.<N>.*` layers
    /// of the model selected in `/soup`, auto-collect weak layers, and persist `targets.json`.
    pub(crate) fn run_real_soup_scan(&mut self) {
        let model_name = self.selected_soup_model_name();
        let path = self.models_dir.join(&model_name);
        match cynapse_engine::neuron_surgery::scan_gguf_layer_health(&path) {
            Ok(scores) => {
                let scan = cynapse_core::weight_heatmap::build_heatmap_scan(&model_name, &scores, 0.50, 0.72);
                let clean = model_name.trim_end_matches(".gguf");
                let targets_p = PathBuf::from("models/adapters").join(format!("{}-targets.json", clean));
                let _ = scan.save_targets(&targets_p);
                let list_str = scan
                    .auto_collected
                    .iter()
                    .take(10)
                    .map(|i| format!("L{}", i))
                    .collect::<Vec<_>>()
                    .join(", ");
                self.soup_log = format!(
                    "[SCAN OK] {} -> {} [{}]",
                    model_name,
                    scan.summary_line(),
                    list_str
                );
                self.soup_real_scan = Some(scan);
            }
            Err(e) => {
                self.soup_log = format!("[SCAN WARN] {}", e);
                self.soup_real_scan = None;
            }
        }
    }

    pub(crate) fn scan_models_sync(&self) -> Vec<ModelItem> {
        let mut items: Vec<ModelItem> = cynapse_engine::scan_local_gguf_catalog(Some(&self.models_dir))
            .into_iter()
            .map(|e| ModelItem {
                name: e.name,
                source: format!("Local {}", e.fit_tag),
                quant: e.quant,
                size_str: e.size_str,
            })
            .collect();
        items.sort_by(|a, b| {
            let rank = |m: &ModelItem| if m.source.contains("[FAST]") { 0 } else if m.source.contains("[BEST FIT]") { 1 } else { 2 };
            rank(a).cmp(&rank(b)).then_with(|| a.name.cmp(&b.name))
        });
        items
    }

    pub fn highlight_code_line(line: &str, lang: &str) -> Vec<Span<'static>> {
    let lower_lang = lang.to_lowercase();
    let trimmed = line.trim_start();
    
    // Comments
    if trimmed.starts_with("//") || trimmed.starts_with('#') || trimmed.starts_with("--") {
        return vec![Span::styled(line.to_string(), Style::default().fg(Color::DarkGray).add_modifier(Modifier::ITALIC))];
    }

    let mut spans = Vec::new();
    let rust_kw = ["fn", "let", "mut", "pub", "struct", "enum", "impl", "use", "match", "if", "else", "for", "while", "loop", "return", "self", "Self", "async", "await", "trait", "where", "type", "const", "static", "unsafe"];
    let py_kw = ["def", "class", "import", "from", "return", "if", "elif", "else", "for", "while", "try", "except", "finally", "with", "as", "pass", "yield", "lambda", "async", "await"];
    let sh_kw = ["if", "then", "else", "fi", "for", "do", "done", "in", "case", "esac", "while", "echo", "exit", "source", "export"];

    let keywords = match lower_lang.as_str() {
        "rust" | "rs" => &rust_kw[..],
        "python" | "py" => &py_kw[..],
        "bash" | "sh" | "shell" | "zsh" => &sh_kw[..],
        _ => &rust_kw[..],
    };

    let mut current_token = String::new();
    let mut in_quote: Option<char> = None;

    for ch in line.chars() {
        if let Some(q) = in_quote {
            current_token.push(ch);
            if ch == q {
                spans.push(Span::styled(current_token.clone(), Style::default().fg(Color::Yellow)));
                current_token.clear();
                in_quote = None;
            }
        } else if ch == '"' || ch == '\'' || ch == '`' {
            if !current_token.is_empty() {
                let is_kw = keywords.contains(&current_token.as_str());
                let style = if is_kw {
                    Style::default().fg(Color::Magenta).add_modifier(Modifier::BOLD)
                } else if current_token.chars().all(|c| c.is_ascii_digit()) {
                    Style::default().fg(Color::LightCyan)
                } else {
                    Style::default().fg(Color::LightGreen)
                };
                spans.push(Span::styled(current_token.clone(), style));
                current_token.clear();
            }
            in_quote = Some(ch);
            current_token.push(ch);
        } else if ch.is_alphanumeric() || ch == '_' {
            current_token.push(ch);
        } else {
            if !current_token.is_empty() {
                let is_kw = keywords.contains(&current_token.as_str());
                let style = if is_kw {
                    Style::default().fg(Color::Magenta).add_modifier(Modifier::BOLD)
                } else if current_token.chars().all(|c| c.is_ascii_digit()) {
                    Style::default().fg(Color::LightCyan)
                } else {
                    Style::default().fg(Color::LightGreen)
                };
                spans.push(Span::styled(current_token.clone(), style));
                current_token.clear();
            }
            spans.push(Span::styled(ch.to_string(), Style::default().fg(Color::White)));
        }
    }

    if !current_token.is_empty() {
        let is_kw = keywords.contains(&current_token.as_str());
        let style = if in_quote.is_some() {
            Style::default().fg(Color::Yellow)
        } else if is_kw {
            Style::default().fg(Color::Magenta).add_modifier(Modifier::BOLD)
        } else if current_token.chars().all(|c| c.is_ascii_digit()) {
            Style::default().fg(Color::LightCyan)
        } else {
            Style::default().fg(Color::LightGreen)
        };
        spans.push(Span::styled(current_token, style));
    }

    spans
}

pub fn render_markdown_lines(text: &str, theme: AppTheme) -> Vec<Line<'static>> {
    let mut lines = Vec::new();
    let mut in_code_block = false;
    let mut code_lang = String::new();

    for raw_line in text.lines() {
        let trimmed = raw_line.trim_start();
        if trimmed.starts_with("```") {
            if in_code_block {
                lines.push(Line::from(Span::styled("    └───", Style::default().fg(Color::Cyan))));
                in_code_block = false;
                code_lang.clear();
            } else {
                in_code_block = true;
                code_lang = trimmed.trim_start_matches('`').trim().to_string();
                let lang_label = if code_lang.is_empty() { "CODE".to_string() } else { code_lang.to_uppercase() };
                lines.push(Line::from(Span::styled(format!("    ┌── [ {} ] ────────────────────────────────────────", lang_label), Style::default().fg(Color::Cyan).add_modifier(Modifier::BOLD))));
            }
            continue;
        }

        if in_code_block {
            let line_spans = TuiApp::highlight_code_line(raw_line, &code_lang);
            let mut full_spans = vec![
                Span::styled("    │ ", Style::default().fg(Color::Cyan)),
            ];
            full_spans.extend(line_spans);
            lines.push(Line::from(full_spans));
            continue;
        }

        // Markdown Headers
        if trimmed.starts_with("# ") {
            lines.push(Line::from(Span::styled(format!("    {}", raw_line), Style::default().fg(Color::Yellow).add_modifier(Modifier::BOLD))));
        } else if trimmed.starts_with("## ") {
            lines.push(Line::from(Span::styled(format!("    {}", raw_line), Style::default().fg(Color::Cyan).add_modifier(Modifier::BOLD))));
        } else if trimmed.starts_with("### ") {
            lines.push(Line::from(Span::styled(format!("    {}", raw_line), Style::default().fg(Color::Magenta).add_modifier(Modifier::BOLD))));
        } else if trimmed.starts_with("- ") || trimmed.starts_with("* ") {
            let mut row = vec![Span::styled("    • ", Style::default().fg(Color::Cyan))];
            row.extend(Self::render_inline_markdown(&trimmed[2..], theme.assistant_text()));
            lines.push(Line::from(row));
        } else if trimmed.starts_with("> ") {
            lines.push(Line::from(vec![
                Span::styled("    │ ", theme.dim_text()),
                Span::styled(trimmed[2..].to_string(), Style::default().fg(Color::Gray).add_modifier(Modifier::ITALIC)),
            ]));
        } else if raw_line.starts_with('+') && !raw_line.starts_with("+++") {
            lines.push(Line::from(Span::styled(format!("    {}", raw_line), Style::default().fg(Color::Green))));
        } else if raw_line.starts_with('-') && !raw_line.starts_with("---") {
            lines.push(Line::from(Span::styled(format!("    {}", raw_line), Style::default().fg(Color::Red))));
        } else if raw_line.contains("**") || raw_line.contains('`') {
            let mut row = vec![Span::raw("    ")];
            row.extend(Self::render_inline_markdown(raw_line, theme.assistant_text()));
            lines.push(Line::from(row));
        } else {
            lines.push(crate::harness_ui::highlight_citation_line(&format!("    {}", raw_line), theme.assistant_text()));
        }
    }
    lines
}

fn render_inline_markdown(text: &str, base: Style) -> Vec<Span<'static>> {
    let mut spans = Vec::new();
    let mut rest = text;
    while !rest.is_empty() {
        if let Some(b_start) = rest.find("**") {
            if let Some(b_end) = rest[b_start + 2..].find("**") {
                if b_start > 0 {
                    spans.push(Span::styled(rest[..b_start].to_string(), base));
                }
                let inner = &rest[b_start + 2..b_start + 2 + b_end];
                spans.push(Span::styled(inner.to_string(), base.add_modifier(Modifier::BOLD)));
                rest = &rest[b_start + 2 + b_end + 2..];
                continue;
            }
        }
        if let Some(c_start) = rest.find('`') {
            if let Some(c_end) = rest[c_start + 1..].find('`') {
                if c_start > 0 {
                    spans.push(Span::styled(rest[..c_start].to_string(), base));
                }
                let inner = &rest[c_start + 1..c_start + 1 + c_end];
                spans.push(Span::styled(inner.to_string(), Style::default().fg(Color::Yellow)));
                rest = &rest[c_start + 1 + c_end + 1..];
                continue;
            }
        }
        spans.push(Span::styled(rest.to_string(), base));
        break;
    }
    spans
}

    fn ui(&self, f: &mut Frame) {
        let t = self.theme;

        // Dynamic Input Box Height Calculation (Expand downward dynamically as prompt grows)
        let full_width = f.area().width as usize;
        let input_inner_width = full_width.saturating_sub(2).max(1);
        let input_total_cols = UnicodeWidthStr::width("・ ") + UnicodeWidthStr::width(self.input.as_str());
        let wrapped_input_lines = (input_total_cols + input_inner_width - 1) / input_inner_width;
        let input_height = (wrapped_input_lines as u16 + 2).clamp(3, 8);

        // Top Header Bar (3 lines wide, 4 lines compact), Middle Content (Min 5), Bottom Input (Dynamic 3..8 lines)
        let screen_w = f.area().width;
        let header_height = if screen_w < 120 { 4 } else { 3 };
        let main_chunks = Layout::default()
            .direction(Direction::Vertical)
            .constraints([
                Constraint::Length(header_height),
                Constraint::Min(5),
                Constraint::Length(input_height),
            ])
            .split(f.area());

        // If 3D Galaxy Atlas view is active, render it across the full middle canvas (no overlapping modal borders)
        if self.modal == ActiveModal::MemoryGraph {
            self.render_3d_galaxy_atlas(f, main_chunks[1]);

            // Bottom Prompt Input Bar
            let input_text = vec![Line::from(vec![
                Span::styled("・ ", t.prompt_prefix()),
                Span::raw(&self.input),
            ])];
            let input_bar = Paragraph::new(input_text)
                .wrap(Wrap { trim: false })
                .block(Block::default().borders(Borders::ALL).border_type(BorderType::Rounded).title("").border_style(t.prompt_prefix()));
            f.render_widget(input_bar, main_chunks[2]);
            return;
        }

        // 1. Top Header Bar (Jcode-style Pill Navigation & Status)
        let (_nodes, _edges) = self.graph.topology();
        let is_daemon_ready = self.daemon_ready.load(std::sync::atomic::Ordering::Relaxed);
        let load_secs = self.preload_started_at.elapsed().as_secs();
        let engine_label = if self.is_generating {
            let dot = if (self.anim_tick / 3) % 2 == 0 { "●" } else { "•" };
            format!("{} Running", dot)
        } else if matches!(self.active_tier, EngineTier::Tier1Fast | EngineTier::Tier4Gpu) && !is_daemon_ready && load_secs < 45 {
            let load_pct = ((load_secs as f64 / 30.0) * 95.0).clamp(5.0, 95.0);
            let pulse: String = crate::harness_ui::render_synaptic_bar(Some(load_pct), self.anim_tick, 12, None)
                .spans
                .into_iter()
                .map(|s| s.content.into_owned())
                .collect();
            format!("{} {}s", pulse.trim(), load_secs)
        } else {
            match self.active_tier {
                EngineTier::Tier1Fast => "○ Leafcutter T1".to_string(),
                EngineTier::Tier2LargeGguf => "○ Leafcutter T2".to_string(),
                EngineTier::Tier3LargeSafetensor => "○ Leafcutter T3".to_string(),
                EngineTier::Tier4Gpu => "○ Leafcutter T4 GPU".to_string(),
            }
        };
        let engine_span = Span::styled(
            engine_label,
            if self.is_generating || (matches!(self.active_tier, EngineTier::Tier1Fast | EngineTier::Tier4Gpu) && !is_daemon_ready && load_secs < 45) {
                Style::default().fg(Color::Yellow)
            } else {
                match self.active_tier {
                    EngineTier::Tier1Fast => Style::default().fg(Color::Green),
                    EngineTier::Tier2LargeGguf => Style::default().fg(Color::Cyan),
                    EngineTier::Tier3LargeSafetensor => Style::default().fg(Color::Magenta),
                    EngineTier::Tier4Gpu => Style::default().fg(Color::LightYellow),
                }
            },
        );
        let eq = crate::harness_ui::neural_equalizer(self.anim_tick, self.is_generating);
        let spark = crate::harness_ui::synaptic_throughput_spark(self.last_tok_per_sec, self.anim_tick, self.is_generating);
        let dendrite_pill = self
            .dendrite_flash
            .as_ref()
            .filter(|(_, ts)| ts.elapsed().as_secs_f32() < 3.0)
            .map(|(m, _)| format!(" │ {}", m))
            .unwrap_or_default();
        let perf_span = Span::styled(
            if self.is_generating {
                if let Some(ttft) = self.last_ttft_ms {
                    format!("{} Perf: {:.1} t/s (TTFT: {}ms) {}{}", spark, self.last_tok_per_sec, ttft, eq, dendrite_pill)
                } else {
                    format!("{} Perf: {:.1} t/s {}{}", spark, self.last_tok_per_sec, eq, dendrite_pill)
                }
            } else if self.last_tok_per_sec > 0.0 {
                format!("{} Perf: {:.1} t/s {}{}", spark, self.last_tok_per_sec, eq, dendrite_pill)
            } else {
                format!("{} Perf: idle{}", spark, dendrite_pill)
            },
            if self.is_generating {
                Style::default().fg(Color::LightCyan).add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(Color::Rgb(180, 160, 220))
            },
        );
        let spec_span = Span::styled(
            if self.speculative_decoding_enabled {
                if self.speculative_total_drafts > 0 {
                    let pct = ((self.speculative_accepted_drafts as f64 / self.speculative_total_drafts as f64) * 100.0) as u32;
                    format!("ON ({}% draft)", pct)
                } else {
                    "ON (F6)".to_string()
                }
            } else {
                "OFF (F6)".to_string()
            },
            if self.speculative_decoding_enabled {
                Style::default().fg(Color::Green)
            } else {
                Style::default().fg(Color::DarkGray)
            },
        );

        let header_lines = if screen_w < 120 {
            // Two-line compact header preserves tok/s animation & status on small terminals
            vec![
                Line::from(vec![
                    Span::styled(" ◖", Style::default().fg(Color::Cyan)),
                    Span::styled("CYNAPSE", Style::default().fg(Color::Cyan).add_modifier(Modifier::BOLD)),
                    Span::styled("◗ ", Style::default().fg(Color::Cyan)),
                    Span::styled(concat!("v", env!("CARGO_PKG_VERSION")), t.dim_text()),
                    Span::styled(" │ ", t.dim_text()),
                    Span::styled(&self.active_model_name, t.active_model()),
                    Span::styled(" │ ", t.dim_text()),
                    Span::styled(format!("{:.1}G", self.hw_info.ram_used_mb as f64 / 1024.0), Style::default().fg(Color::Green)),
                ]),
                Line::from(vec![
                    Span::raw(" "),
                    engine_span,
                    Span::styled(" │ ", t.dim_text()),
                    perf_span,
                    Span::styled(" │ ", t.dim_text()),
                    Span::styled("Spec: ", t.dim_text()),
                    spec_span,
                ]),
            ]
        } else {
            // Full Header for standard/wide terminals
            vec![Line::from(vec![
                Span::styled(" ◖", Style::default().fg(Color::Cyan)),
                Span::styled("CYNAPSE", Style::default().fg(Color::Cyan).add_modifier(Modifier::BOLD)),
                Span::styled("◗ ", Style::default().fg(Color::Cyan)),
                Span::styled(concat!("v", env!("CARGO_PKG_VERSION")), t.dim_text()),
                Span::styled("  │  ", t.dim_text()),
                Span::styled("Model: ", t.dim_text()),
                Span::styled(&self.active_model_name, t.active_model()),
                Span::styled(format!(" ({})", self.active_model_quant), Style::default().fg(Color::Green)),
                Span::styled(" │ ", t.dim_text()),
                Span::styled("Engine: ", t.dim_text()),
                engine_span,
                Span::styled(" │ ", t.dim_text()),
                perf_span,
                Span::styled(" │ ", t.dim_text()),
                crate::harness_ui::context_meter_span(
                    self.messages.iter().map(|m| m.content.len() / 4).sum::<usize>(),
                    8192,
                ),
                Span::styled(" │ ", t.dim_text()),
                Span::styled("Spec: ", t.dim_text()),
                spec_span,
            ])]
        };

        let header = Paragraph::new(header_lines)
            .block(Block::default().borders(Borders::ALL).border_type(BorderType::Rounded).title("").border_style(t.active_border_style()));
        f.render_widget(header, main_chunks[0]);

        // 2. Middle Content Area: Responsive Layout (auto-collapse sidebar below 100 cols or Ctrl+B)
        let (sidebar_area, viewport_area) = if screen_w < 100 || self.sidebar_collapsed {
            (Rect::default(), main_chunks[1])
        } else {
            let middle_chunks = Layout::default()
                .direction(Direction::Horizontal)
                .constraints([
                    Constraint::Length(32),
                    Constraint::Min(40),
                ])
                .split(main_chunks[1]);
            (middle_chunks[0], middle_chunks[1])
        };

        // 2A. LEFT SIDEBAR PANEL (Only rendered on terminals >= 90 cols)
        if sidebar_area.width >= 24 {
            let used_gb = self.hw_info.ram_used_mb as f64 / 1024.0;
            let total_gb = self.hw_info.ram_total_mb as f64 / 1024.0;
            let pct = self.hw_info.ram_used_pct.min(100.0).max(0.0);
            let filled_blocks = ((pct / 100.0) * 8.0) as usize;
            let ram_bar_str = format!("[{}{}] {:.0}%", "█".repeat(filled_blocks), "░".repeat(8 - filled_blocks), pct);

            let cpu_short = if self.hw_info.cpu_brand.len() > 14 {
                format!("{}...", &self.hw_info.cpu_brand[..12])
            } else {
                self.hw_info.cpu_brand.clone()
            };

            let label_style = t.dim_text();
            let value_style = t.assistant_text();
            let primary_accent = t.active_border_style().add_modifier(Modifier::BOLD);
            let secondary_accent = t.active_model();

            let kv_chars: usize = self.messages.iter().map(|m| m.content.len()).sum();
            let (kv_bar, _) = crate::harness_ui::kv_fuel_gauge(kv_chars, 8192);
            let active_bots = self.subagent_mgr.running_count();
            let bot_ticker = if active_bots > 0 {
                format!(" {} active", active_bots)
            } else {
                " 0 active".to_string()
            };

            let sidebar_lines = vec![
                Line::from(vec![
                    Span::styled("◖ TELEMETRY ◗", primary_accent),
                ]),
                Line::from(vec![Span::styled(" CPU : ", label_style), Span::styled(format!("{}c", self.hw_info.cpu_cores), value_style), Span::styled(format!(" {}", cpu_short), t.dim_text())]),
                Line::from(vec![Span::styled(" RAM : ", label_style), Span::styled(format!("{:.1}/{:.1}G", used_gb, total_gb), value_style)]),
                Line::from(vec![Span::styled(" Bar : ", label_style), Span::styled(ram_bar_str, secondary_accent)]),
                Line::from(vec![Span::styled(" GPU : ", label_style), Span::styled(&self.hw_info.gpu_info, value_style)]),
                Line::from(vec![
                    Span::styled(" Pwr : ", label_style),
                    Span::styled(
                        match cynapse_core::power::PowerThrottler::new().detect_power_source() {
                            cynapse_core::power::PowerSource::Battery => "Battery (Scaled)",
                            cynapse_core::power::PowerSource::AcPower => "AC Power (Max)",
                            cynapse_core::power::PowerSource::Unknown => "Auto Balanced",
                        },
                        value_style,
                    ),
                ]),
                Line::from(""),
                Line::from(vec![
                    Span::styled("◖ ACTIVE MODEL ◗", primary_accent),
                ]),
                Line::from(vec![Span::styled(" Name: ", label_style), Span::styled(if self.active_model_name.len() > 18 { format!("{}...", &self.active_model_name[..16]) } else { self.active_model_name.clone() }, secondary_accent)]),
                Line::from(vec![Span::styled(" Spec: ", label_style), Span::styled(&self.active_model_quant, value_style), Span::styled(" │ ", t.dim_text()), Span::styled(&self.active_model_size, value_style)]),
                Line::from(vec![
                    Span::styled(" Tier: ", label_style),
                    Span::styled(self.active_tier.label(), secondary_accent),
                ]),
                Line::from(vec![
                    Span::styled(" Rate: ", label_style),
                    Span::styled(
                        if self.last_tok_per_sec > 0.0 {
                            format!("{:.1} t/s ", self.last_tok_per_sec)
                        } else {
                            "idle ".to_string()
                        },
                        value_style,
                    ),
                    Span::styled(crate::harness_ui::tps_sparkline(&self.throughput_history), primary_accent),
                ]),
                Line::from(vec![
                    Span::styled(" KV  : ", label_style),
                    Span::styled(kv_bar, primary_accent),
                    Span::styled(
                        cynapse_engine::last_cache_hit_pct()
                            .map(|p| format!(" CH{}%", p))
                            .unwrap_or_default(),
                        secondary_accent,
                    ),
                ]),
                Line::from(""),
                Line::from(vec![
                    Span::styled("◖ DENDRITE MEMORY ◗", primary_accent),
                ]),
                Line::from(vec![
                    Span::styled(" State: ", label_style),
                    if self.store.is_some() {
                        Span::styled(format!("Connected ({} nodes)", self.graph.all().len()), secondary_accent)
                    } else {
                        Span::styled(format!("In-Memory ({} nodes)", self.graph.all().len()), value_style)
                    },
                ]),
                Line::from(vec![
                    Span::styled(" Store : ", label_style),
                    Span::styled(if self.store.is_some() { "SQLite + FTS5" } else { "RAM Ephemeral" }, value_style),
                ]),
                Line::from(vec![Span::styled(" Cmd   : ", label_style), Span::styled("/dendrite", t.dim_text())]),
                Line::from(""),
                Line::from(vec![
                    Span::styled("◖ AGENCY & BOTS ◗", primary_accent),
                ]),
                Line::from(vec![
                    Span::styled(" Active:", label_style),
                    Span::styled(bot_ticker, if active_bots > 0 { secondary_accent } else { value_style }),
                ]),
                Line::from(vec![
                    Span::styled(" Cap   : ", label_style),
                    Span::styled(format!("max {} concurrent", self.subagent_mgr.max_concurrent()), t.dim_text()),
                ]),
                Line::from(vec![Span::styled(" Cmd   : ", label_style), Span::styled("@slug or /bots", t.dim_text())]),
                Line::from(""),
                Line::from(vec![
                    Span::styled("◖ COMMANDS ◗", primary_accent),
                ]),
                Line::from(vec![Span::styled(" /help    ", secondary_accent), Span::styled("Palette", value_style)]),
                Line::from(vec![Span::styled(" /dendrite", secondary_accent), Span::styled("3D Graph", value_style)]),
                Line::from(vec![Span::styled(" /model   ", secondary_accent), Span::styled("Switch Model", value_style)]),
                Line::from(vec![Span::styled(" /theme   ", secondary_accent), Span::styled("Theme Switch", value_style)]),
                Line::from(vec![Span::styled(" /doctor  ", secondary_accent), Span::styled("Diagnostics", value_style)]),
                Line::from(vec![Span::styled(" Type '/' for all", t.dim_text())]),
            ];

            let sidebar = Paragraph::new(sidebar_lines)
                .block(Block::default().borders(Borders::ALL).border_type(BorderType::Rounded).title(" Sidebar ").border_style(t.border_style()));
            f.render_widget(sidebar, sidebar_area);
        }

        // 2B. RIGHT CHAT HISTORY VIEWPORT (Jcode-style Synapse Neural Logo & Transcript)
        let mut chat_lines = Vec::with_capacity(self.messages.len().saturating_mul(4).max(32));
        let show_welcome = self.messages.is_empty();

        // Render Centered Synapse Neural Logo when starting / clear state
        if show_welcome {
            let vp_w = viewport_area.width.saturating_sub(2) as usize;

            chat_lines.push(Line::from(""));

            // Full 27-line neural synapse brand ASCII art (Always rendered, perfectly centered)
            let art_w = 39;
            let pad = (vp_w.saturating_sub(art_w)) / 2;
            for line in ASCII_BANNER {
                chat_lines.push(render_synapse_ascii_line(line, pad, &self.theme, self.is_generating, self.anim_tick, self.last_tok_per_sec));
            }
            chat_lines.push(Line::from(""));

            // Clean, dynamically centered welcome lozenge
            let title_text = "✦ CYNAPSE LOCAL AGENT SYSTEM ✦";
            let sub_text = "Pure Rust Engine  •  Dendrite 3D Planetary Galaxy";
            let box_w: usize = 54.min(vp_w.saturating_sub(2));
            let box_pad = " ".repeat((vp_w.saturating_sub(box_w)) / 2);

            chat_lines.push(Line::from(vec![
                Span::raw(box_pad.clone()),
                Span::styled(format!("╭{}╮", "─".repeat(box_w.saturating_sub(2))), Style::default().fg(Color::Cyan)),
            ]));
            chat_lines.push(Line::from(vec![
                Span::raw(box_pad.clone()),
                Span::styled("│", Style::default().fg(Color::Cyan)),
                Span::styled(format!("{:^width$}", title_text, width = box_w.saturating_sub(2)), Style::default().fg(Color::Yellow).add_modifier(Modifier::BOLD)),
                Span::styled("│", Style::default().fg(Color::Cyan)),
            ]));
            chat_lines.push(Line::from(vec![
                Span::raw(box_pad.clone()),
                Span::styled("│", Style::default().fg(Color::Cyan)),
                Span::styled(format!("{:^width$}", sub_text, width = box_w.saturating_sub(2)), t.dim_text()),
                Span::styled("│", Style::default().fg(Color::Cyan)),
            ]));
            chat_lines.push(Line::from(vec![
                Span::raw(box_pad),
                Span::styled(format!("╰{}╯", "─".repeat(box_w.saturating_sub(2))), Style::default().fg(Color::Cyan)),
            ]));
            chat_lines.push(Line::from(""));

            // Centered command chips
            let chip_len = 54;
            let chip_pad = " ".repeat((vp_w.saturating_sub(chip_len)) / 2);
            chat_lines.push(Line::from(vec![
                Span::raw(chip_pad),
                Span::styled("◖ /help ◗", Style::default().fg(Color::Cyan)),
                Span::raw("   "),
                Span::styled("◖ /dendrite ◗", Style::default().fg(Color::Yellow)),
                Span::raw("   "),
                Span::styled("◖ /model ◗", Style::default().fg(Color::Green)),
                Span::raw("   "),
                Span::styled("◖ /theme ◗", Style::default().fg(Color::Magenta)),
                Span::raw("   "),
                Span::styled("◖ /doctor ◗", Style::default().fg(Color::LightBlue)),
            ]));
            chat_lines.push(Line::from(""));

            if let Some(ref update_msg) = self.available_update {
                let badge = format!("◖ UPDATE AVAILABLE ◗  {} (Run /update to apply)", update_msg);
                let u_pad = " ".repeat((vp_w.saturating_sub(badge.chars().count())) / 2);
                chat_lines.push(Line::from(vec![
                    Span::raw(u_pad),
                    Span::styled(badge, Style::default().fg(Color::Yellow).add_modifier(Modifier::BOLD)),
                ]));
                chat_lines.push(Line::from(""));
            }

            let prompt_hint = "Type your prompt below to chat, or type '/' for commands...";
            let hint_pad = " ".repeat((vp_w.saturating_sub(prompt_hint.chars().count())) / 2);
            chat_lines.push(Line::from(vec![
                Span::raw(hint_pad),
                Span::styled(prompt_hint, t.dim_text()),
            ]));
            chat_lines.push(Line::from(""));
        } else {
            for msg in &self.messages {
                match msg.role.as_str() {
                    "user" => {
                        chat_lines.push(Line::from(vec![
                            Span::styled("User: ", t.user_header()),
                            Span::styled(&msg.content, t.user_text()),
                        ]));
                        chat_lines.push(Line::from(""));
                    }
                    "assistant" => {
                        if let Some(think) = &msg.thinking {
                            if self.show_thinking {
                                chat_lines.push(Line::from(Span::styled("  ▼ [Thinking... (Ctrl+T to collapse)]", t.thinking_header())));
                                for t_line in think.lines() {
                                    chat_lines.push(Line::from(Span::styled(format!("    {}", t_line), t.thinking_text())));
                                }
                            } else {
                                chat_lines.push(Line::from(Span::styled("  ▶ [Thinking... (Ctrl+T to expand)]", t.thinking_header())));
                            }
                            chat_lines.push(Line::from(""));
                        }
                        if let Some(card_lines) = crate::harness_ui::render_a2ui_card_lines(&msg.content) {
                            chat_lines.extend(card_lines);
                        } else {
                            let parsed_lines = Self::render_markdown_lines(&msg.content, t);
                            chat_lines.extend(parsed_lines);
                        }
                        chat_lines.push(Line::from(""));
                    }
                    "system" => {
                        let shown = crate::harness_ui::format_tool_summary(&msg.content, self.show_tool_details);
                        if shown.contains('\n') {
                            chat_lines.push(Line::from(Span::styled("Info:", t.system_text())));
                            chat_lines.extend(Self::render_markdown_lines(&shown, t));
                        } else {
                            chat_lines.push(Line::from(Span::styled(format!("Info: {}", shown), t.system_text())));
                        }
                        chat_lines.push(Line::from(""));
                    }
                    _ => {
                        chat_lines.push(Line::from(Span::styled(format!("Error: {}", msg.content), t.error_text())));
                        chat_lines.push(Line::from(""));
                    }
                }
            }
        }

        // Jcode-style Braille spinner animation during stream generation
        const SPINNER_FRAMES: &[&str] = &["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];
        let spinner = SPINNER_FRAMES[self.anim_tick % SPINNER_FRAMES.len()];

        if self.is_generating {
            let label = if !self.current_thinking_buf.is_empty() && self.current_response_buf.is_empty() {
                format!("  {} Thinking...", spinner)
            } else {
                format!("  {} Responding...", spinner)
            };
            chat_lines.push(Line::from(Span::styled(
                label,
                Style::default().fg(Color::Cyan).add_modifier(Modifier::BOLD),
            )));
            if !self.current_thinking_buf.is_empty() {
                if self.show_thinking {
                    chat_lines.push(Line::from(Span::styled("  ▼ [Thinking... (Ctrl+T to collapse)]", t.thinking_header())));
                    for l in self.current_thinking_buf.lines() {
                        chat_lines.push(Line::from(Span::styled(format!("    {}", l), t.thinking_text())));
                    }
                } else {
                    chat_lines.push(Line::from(Span::styled("  ▶ [Thinking... (Ctrl+T to expand)]", t.thinking_header())));
                }
            }
            if !self.current_response_buf.is_empty() {
                let mut parsed_lines = Self::render_markdown_lines(&self.current_response_buf, t);
                let cursor = crate::harness_ui::streaming_cursor(self.anim_tick);
                if let Some(last) = parsed_lines.last_mut() {
                    last.spans.push(Span::styled(cursor, Style::default().fg(Color::LightCyan)));
                }
                chat_lines.extend(parsed_lines);
            }
            chat_lines.push(Line::from(""));
        }

        let inner_width = viewport_area.width.saturating_sub(2) as usize;
        let inner_height = viewport_area.height.saturating_sub(2) as usize;

        let total_visual_lines = calculate_visual_lines(&chat_lines, inner_width);
        let max_scroll = (total_visual_lines as u16 + 4).saturating_sub(inner_height as u16);
        self.last_max_scroll.store(max_scroll, Ordering::Relaxed);
        let effective_scroll = if show_welcome {
            self.scroll_offset.min(max_scroll)
        } else if self.auto_scroll {
            max_scroll
        } else {
            self.scroll_offset.min(max_scroll)
        };

        let scroll_title = if let Some((cur, total)) = self.current_streaming_layer {
            let pct = if total > 0 { (cur * 100) / total } else { 0 };
            let filled = ((pct * 12) / 100).min(12);
            let empty = 12 - filled;
            let bar = format!("{}{}", "█".repeat(filled), "░".repeat(empty));
            format!(" Layer Streaming: [{}] L{}/{} ({}%) ", bar, cur, total, pct)
        } else if max_scroll > 0 {
            let pct = (effective_scroll as f32 / max_scroll as f32 * 100.0).min(100.0) as u32;
            format!(" Conversation Viewport [▲ Scroll {}% ▼] (Up/Down/PgUp/PgDn) ", pct)
        } else {
            " Conversation Viewport (PgUp/PgDn to scroll) ".to_string()
        };

        let (chat_area, drawer_area) = if self.show_context_drawer && screen_w >= 115 {
            let split = Layout::default()
                .direction(Direction::Horizontal)
                .constraints([Constraint::Min(45), Constraint::Length(34)])
                .split(viewport_area);
            (split[0], Some(split[1]))
        } else {
            (viewport_area, None)
        };

        let vp_border = if self.is_generating {
            t.active_border_style()
        } else {
            t.border_style()
        };
        let viewport = Paragraph::new(chat_lines)
            .wrap(Wrap { trim: false })
            .scroll((effective_scroll, 0))
            .block(Block::default().borders(Borders::ALL).border_type(BorderType::Rounded).title(scroll_title).border_style(vp_border));
        f.render_widget(viewport, chat_area);
        crate::harness_ui::render_viewport_scrollbar(f, chat_area, effective_scroll, max_scroll, t);

        if let Some(da) = drawer_area {
            crate::harness_ui::render_context_drawer(
                f,
                da,
                &self.drawer_git_status,
                &self.last_tool_output,
                self.task_queue.len(),
                t,
            );
        }

        if !self.todo_items.is_empty() && main_chunks[1].height > 8 {
            let todo_h = (self.todo_items.len().min(3) as u16) + 2;
            let todo_rect = Rect::new(
                main_chunks[2].x,
                main_chunks[2].y.saturating_sub(todo_h),
                main_chunks[2].width,
                todo_h,
            );
            f.render_widget(Clear, todo_rect);
            crate::harness_ui::render_todo_strip(f, todo_rect, &self.todo_items, t);
        }

        // 3. Bottom Prompt Input Bar (Dynamic Height & Multi-line Wrap with '・ ' prefix)
        let input_text = vec![Line::from(vec![
            Span::styled("・ ", t.prompt_prefix()),
            Span::raw(&self.input),
        ])];

        let active_bots = self.subagent_mgr.running_count();
        let ch_str = cynapse_engine::last_cache_hit_pct()
            .map(|p| format!(" │ CH{}%", p))
            .unwrap_or_default();
        let bot_str = if active_bots > 0 { format!(" │ 🤖 {}", active_bots) } else { String::new() };
        let strip_title = format!(" {}{}{} ", self.active_tier.short_label(), ch_str, bot_str);
        let input_bar = Paragraph::new(input_text)
            .wrap(Wrap { trim: false })
            .block(Block::default().borders(Borders::ALL).border_type(BorderType::Rounded).title(strip_title).border_style(t.prompt_prefix()));
        f.render_widget(input_bar, main_chunks[2]);

        // Render terminal blinking cursor at input cursor position (multi-line aware)
        if self.modal == ActiveModal::None {
            if let Some((_, at_q)) = self.input.rsplit_once('@') {
                if !at_q.contains(' ') && !self.input.starts_with('/') {
                    let matches = crate::harness_ui::fuzzy_file_matches(at_q, 6);
                    crate::harness_ui::render_at_picker(f, main_chunks[2], &matches, self.at_picker_idx.min(matches.len().saturating_sub(1)), t);
                }
            }
            let input_area = main_chunks[2];
            let inner_w = input_area.width.saturating_sub(2) as usize;
            if inner_w > 0 {
                let safe_cursor = self.input.char_indices().map(|(i, _)| i).chain(std::iter::once(self.input.len())).filter(|&i| i <= self.input_cursor).last().unwrap_or(0);
                let total_offset = UnicodeWidthStr::width("・ ") + UnicodeWidthStr::width(&self.input[..safe_cursor]);
                let row_offset = (total_offset / inner_w) as u16;
                let col_offset = (total_offset % inner_w) as u16;
                let cursor_x = input_area.x + 1 + col_offset;
                let cursor_y = (input_area.y + 1 + row_offset).min(input_area.y + input_area.height.saturating_sub(2));
                f.set_cursor_position((cursor_x, cursor_y));
            }
        }

        // 4. Floating Slash Command Dropdown Popup
        let matching_cmds = self.get_matching_commands();
        if self.input.starts_with('/') && !self.input.contains(' ') && !matching_cmds.is_empty() {
            let popup_height = (matching_cmds.len() as u16 + 2).min(14);
            let popup_w = main_chunks[2].width.saturating_sub(4).clamp(24, 95);
            let popup_area = Rect {
                x: main_chunks[2].x + 2,
                y: main_chunks[2].y.saturating_sub(popup_height),
                width: popup_w,
                height: popup_height,
            };

            f.render_widget(Clear, popup_area);

            let max_desc_len = (popup_w as usize).saturating_sub(16);
            let dropdown_items: Vec<ListItem> = matching_cmds
                .iter()
                .enumerate()
                .map(|(idx, cmd)| {
                    let is_selected = idx == self.autocomplete_idx;
                    let (cmd_style, desc_style) = if is_selected {
                        (
                            Style::default().fg(Color::White).bg(Color::Rgb(40, 75, 140)).add_modifier(Modifier::BOLD),
                            Style::default().fg(Color::Rgb(225, 235, 255)).bg(Color::Rgb(40, 75, 140)),
                        )
                    } else {
                        (
                            Style::default().fg(Color::Cyan).add_modifier(Modifier::BOLD),
                            Style::default().fg(Color::Rgb(215, 220, 230)),
                        )
                    };

                    let desc_display = if cmd.description.len() > max_desc_len {
                        format!("{}...", &cmd.description[..max_desc_len.saturating_sub(3)])
                    } else {
                        cmd.description.to_string()
                    };
                    let (desc_head, arg_hint) = match desc_display.split_once(" /") {
                        Some((h, a)) => (h.to_string(), format!(" /{}", a)),
                        None => (desc_display, String::new()),
                    };

                    let mut row = vec![
                        Span::styled(format!(" {:<11} ", cmd.name), cmd_style),
                        Span::styled(desc_head, desc_style),
                    ];
                    if !arg_hint.is_empty() {
                        row.push(Span::styled(arg_hint, Style::default().fg(Color::Yellow)));
                    }
                    ListItem::new(Line::from(row))
                })
                .collect();

            let dropdown_list = List::new(dropdown_items).block(
                Block::default()
                    .borders(Borders::ALL)
                    .border_type(BorderType::Rounded)
                    .title(" Commands (Tab/Up/Down/Enter) ")
                    .border_style(t.active_border_style())
                    .style(Style::default().bg(Color::Rgb(25, 28, 38)).fg(Color::White)),
            );
            f.render_widget(dropdown_list, popup_area);
        }

        // 5. Modal Overlays
        self.render_active_modal(f);

        if let Some((ref msg, ts)) = self.toast {
            if ts.elapsed().as_secs_f32() < 2.5 {
                crate::harness_ui::render_toast(f, f.area(), msg, t);
            }
        } else if let Some((ref fmsg, ts)) = self.fix_toast {
            if ts.elapsed().as_secs_f32() < 4.5 {
                crate::harness_ui::render_toast(f, f.area(), fmsg, t);
            }
        }

        // < 0.4s Synaptic Boot Splash Ignition Sequence on TUI launch
        if std::time::Instant::now() < self.boot_splash_until && self.modal == ActiveModal::None {
            let splash_area = centered_rect(54, 24, f.area());
            f.render_widget(Clear, splash_area);
            let splash = Paragraph::new(vec![
                Line::from(Span::styled(" ◈ CYNAPSE NEURAL IGNITION", t.header_title())),
                Line::from(""),
                crate::harness_ui::render_synaptic_bar(Some(100.0), self.anim_tick, 28, None),
                Line::from(Span::styled(" Leafcutter T1–T4 · Dendrite SQLite · Zero-Breach Ready", t.dim_text())),
            ])
            .block(Block::default().borders(Borders::ALL).border_type(BorderType::Rounded).border_style(t.active_border_style()));
            f.render_widget(splash, splash_area);
        }
    }

    /// Render Brainstem-to-Cortex 2x4 Braille Neural Atlas inside Ratatui modal
    fn render_3d_galaxy_atlas(&self, f: &mut Frame, area: Rect) {
        let t = self.theme;
        let show_inspector = self.galaxy_zoom <= 42.0 && area.width >= 78;
        let inspector_w = if show_inspector { 28usize } else { 0usize };
        let width = (area.width.saturating_sub(4) as usize).saturating_sub(inspector_w);
        let height = area.height.saturating_sub(6) as usize;

        let (nodes, _edges) = self.graph.topology();
        let mut cam = dendrite_3d::renderer::Camera3D::new();
        cam.yaw = self.galaxy_yaw;
        cam.pitch = self.galaxy_pitch;
        cam.distance = self.galaxy_zoom;
        cam.fov = 1.35;

        let neural_pts: Vec<dendrite_3d::neural_atlas::NeuralPoint> = nodes
            .iter()
            .map(|n| {
                let (cluster_idx, color) = match n.category() {
                    cynapse_memory::graph::NodeCategory::Meta => (0, Color::Green),
                    cynapse_memory::graph::NodeCategory::Engineering => (1, Color::Cyan),
                    cynapse_memory::graph::NodeCategory::Personal => (2, Color::LightMagenta),
                    cynapse_memory::graph::NodeCategory::Preferences => (3, Color::Yellow),
                    cynapse_memory::graph::NodeCategory::Episodic => (4, Color::Rgb(140, 180, 255)),
                    cynapse_memory::graph::NodeCategory::Transient => (4, Color::Rgb(160, 165, 190)),
                };
                dendrite_3d::neural_atlas::NeuralPoint {
                    cluster_idx,
                    mass: n.mass,
                    pinned: n.tags.iter().any(|tag| tag == "pinned"),
                    created_at: n.created_at,
                    color,
                }
            })
            .collect();

        let grid = dendrite_3d::neural_atlas::render_neural_point_cloud(
            width,
            height,
            &cam,
            self.galaxy_anim_spin,
            self.dendrite_time_pct,
            &neural_pts,
        );

        let mut lines = Vec::new();
        let zoom_mode = if self.galaxy_zoom > 42.0 { "Soma Hubs" } else { "Full Cortex" };
        lines.push(Line::from(vec![
            Span::styled("DENDRITE NEURAL ATLAS ", Style::default().fg(Color::Cyan).add_modifier(Modifier::BOLD)),
            Span::styled(" ◖ ", t.dim_text()),
            Span::styled(format!("Nodes: {}", nodes.len()), Style::default().fg(Color::Green)),
            Span::styled(" │ ", t.dim_text()),
            Span::styled(format!("View: {} ({:.0})", zoom_mode, self.galaxy_zoom), Style::default().fg(Color::Yellow)),
            Span::styled(" │ ", t.dim_text()),
            Span::styled(format!("Growth: {:.0}%", self.dendrite_time_pct * 100.0), Style::default().fg(Color::LightMagenta)),
            Span::styled(" │ ", t.dim_text()),
            Span::styled(format!("Pulse: {}", if self.galaxy_auto_spin { "ON" } else { "PAUSED" }), if self.galaxy_auto_spin { Style::default().fg(Color::Green) } else { Style::default().fg(Color::Yellow) }),
            Span::styled(" ◗", t.dim_text()),
        ]));
        let total_w = area.width.saturating_sub(4) as usize;
        let sep_str = "─".repeat(total_w);
        lines.push(Line::from(Span::styled(&sep_str, t.border_style())));

        let mut inspector_rows: Vec<String> = Vec::new();
        if show_inspector {
            inspector_rows.push("SOMA INSPECTOR".to_string());
            inspector_rows.push("──────────────".to_string());
            let mut sorted_nodes = nodes.clone();
            sorted_nodes.sort_by(|a, b| b.mass.partial_cmp(&a.mass).unwrap_or(std::cmp::Ordering::Equal));
            for n in sorted_nodes.iter().take(height.saturating_sub(3)) {
                let pin = if n.tags.iter().any(|tg| tg == "pinned") { "★" } else { "·" };
                let snippet: String = n.content.chars().take(22).collect();
                inspector_rows.push(format!("{} {}", pin, snippet.replace('\n', " ")));
            }
        }

        for (r_idx, row) in grid.into_iter().enumerate() {
            let mut spans = Vec::with_capacity(row.len() + 2);
            for (ch, st) in row {
                spans.push(Span::styled(ch.to_string(), st));
            }
            if show_inspector {
                let info = inspector_rows.get(r_idx).map(|s| s.as_str()).unwrap_or("");
                spans.push(Span::styled(" │ ", t.border_style()));
                spans.push(Span::styled(format!("{:<25}", info), if r_idx == 0 { Style::default().fg(Color::Yellow).add_modifier(Modifier::BOLD) } else { t.dim_text() }));
            }
            lines.push(Line::from(spans));
        }

        lines.push(Line::from(Span::styled(&sep_str, t.border_style())));
        lines.push(Line::from(vec![
            Span::styled("Controls: ", t.dim_text()),
            Span::styled("Arrows", Style::default().fg(Color::Cyan)),
            Span::styled(": Orbit  │  ", t.dim_text()),
            Span::styled("+/-", Style::default().fg(Color::Yellow)),
            Span::styled(": Semantic Zoom  │  ", t.dim_text()),
            Span::styled("[/]", Style::default().fg(Color::LightMagenta)),
            Span::styled(": Growth Time  │  ", t.dim_text()),
            Span::styled("Space", Style::default().fg(Color::Green)),
            Span::styled(": Spin  │  ", t.dim_text()),
            Span::styled("p", Style::default().fg(Color::Yellow)),
            Span::styled(": Pin  │  ", t.dim_text()),
            Span::styled("Esc/q", Style::default().fg(Color::LightMagenta)),
            Span::styled(": Close", t.dim_text()),
        ]));

        let atlas_widget = Paragraph::new(lines).block(
            Block::default()
                .borders(Borders::ALL)
                .border_type(BorderType::Rounded)
                .title(" Dendrite Neural Atlas (Brainstem -> Cortex) ")
                .border_style(t.active_border_style()),
        );

        f.render_widget(atlas_widget, area);
    }
}

fn calculate_visual_lines(lines: &[Line], width: usize) -> usize {
    if width == 0 {
        return lines.len();
    }
    let mut total = 0;
    for line in lines {
        let text: String = line.spans.iter().map(|s| s.content.as_ref()).collect();
        if text.is_empty() {
            total += 1;
            continue;
        }

        // Subdivide by explicit newlines if any span contains them
        for sub_line in text.split('\n') {
            if sub_line.is_empty() {
                total += 1;
                continue;
            }

            let sub_w = UnicodeWidthStr::width(sub_line);
            if sub_w <= width {
                total += 1;
            } else {
                let leading_spaces = sub_line.chars().take_while(|c| c.is_whitespace()).count();
                let mut cur_col = leading_spaces;
                let mut line_count = 1;
                let mut first_word = true;

                for word in sub_line.split_whitespace() {
                    let w_len = UnicodeWidthStr::width(word);
                    if first_word {
                        first_word = false;
                        if cur_col + w_len <= width {
                            cur_col += w_len;
                        } else {
                            line_count += (cur_col + w_len).saturating_sub(1) / width;
                            cur_col = (cur_col + w_len) % width;
                        }
                    } else if cur_col + 1 + w_len <= width {
                        cur_col += 1 + w_len;
                    } else {
                        line_count += 1;
                        cur_col = w_len.min(width);
                    }
                }
                let raw_min = (sub_w + width - 1) / width;
                total += line_count.max(raw_min);
            }
        }
    }
    total
}

pub(crate) fn centered_rect(percent_x: u16, percent_y: u16, r: Rect) -> Rect {
    let eff_x = if r.width < 100 { 98 } else { percent_x };
    let eff_y = if r.height < 32 { 98 } else { percent_y };

    let popup_layout = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Percentage((100 - eff_y) / 2),
            Constraint::Percentage(eff_y),
            Constraint::Percentage((100 - eff_y) / 2),
        ])
        .split(r);

    Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Percentage((100 - eff_x) / 2),
            Constraint::Percentage(eff_x),
            Constraint::Percentage((100 - eff_x) / 2),
        ])
        .split(popup_layout[1])[1]
}


#[cfg(test)]
#[path = "app_tests.rs"]
mod tests;
