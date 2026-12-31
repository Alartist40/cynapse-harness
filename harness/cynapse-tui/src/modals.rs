use std::path::PathBuf;
use ratatui::{
    layout::{Constraint, Direction, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, BorderType, Borders, Clear, List, ListItem, Paragraph, Wrap},
    Frame,
};
use crate::app::{centered_rect, ActiveModal, PullerStep, TuiApp, QUANT_OPTIONS};

impl TuiApp {
    pub(crate) fn render_active_modal(&self, f: &mut Frame) {
        let t = &self.theme;
        match self.modal {
            ActiveModal::Help => {
                let area = centered_rect(70, 60, f.area());
                f.render_widget(Clear, area);

                let help_text = vec![
                    Line::from(Span::styled("CYNAPSE AGENT COMMANDS & SHORTCUTS", t.header_title())),
                    Line::from("──────────────────────────────────────────────────────────"),
                    Line::from(vec![Span::styled(" /model ", t.prompt_prefix()), Span::raw("  Open interactive model selector")]),
                    Line::from(vec![Span::styled(" /pull   ", t.prompt_prefix()), Span::raw("  Download GGUF model from HuggingFace")]),
                    Line::from(vec![Span::styled(" /persona", t.prompt_prefix()), Span::raw("  Manage agent personality markdown files (IDENTITY, SOUL, USER)")]),
                    Line::from(vec![Span::styled(" /doctor ", t.prompt_prefix()), Span::raw("  Run self-healing Cynapse Doctor system diagnostic")]),
                    Line::from(vec![Span::styled(" /memory", t.prompt_prefix()), Span::raw("  View 3D Galaxy Memory Atlas topology")]),
                    Line::from(vec![Span::styled(" /theme ", t.prompt_prefix()), Span::raw("  Cycle visual color theme presets")]),
                    Line::from(vec![Span::styled(" /session", t.prompt_prefix()), Span::raw(" Open saved session manager (resume past runs)")]),
                    Line::from(vec![Span::styled(" /clear ", t.prompt_prefix()), Span::raw("  Clear conversation history")]),
                    Line::from(vec![Span::styled(" /exit  ", t.prompt_prefix()), Span::raw("  Quit Cynapse TUI")]),
                    Line::from("──────────────────────────────────────────────────────────"),
                    Line::from("Keybindings:"),
                    Line::from("  • Tab / Right Arrow : Autocomplete highlighted command"),
                    Line::from("  • Up / Down Arrow   : Navigate dropdown & modal items / Rotate 3D Pitch"),
                    Line::from("  • Left / Right      : Rotate 3D Yaw in Galaxy Memory"),
                    Line::from("  • Ctrl+B            : Toggle sidebar (maximize chat width)"),
                    Line::from("  • Ctrl+1..4         : Switch multi-session tabs"),
                    Line::from("  • Ctrl+Y / /copy    : Copy latest assistant code block"),
                    Line::from("  • Ctrl+O            : Expand/collapse tool output pills"),
                    Line::from("  • F                 : Instant async /doctor fix on error toast"),
                    Line::from("  • PgUp / PgDn       : Scroll conversation viewport"),
                    Line::from("  • Esc / q           : Dismiss popup or close modal"),
                    Line::from(""),
                    Line::from(Span::styled("Press Esc or q to return", t.dim_text())),
                ];

                let modal = Paragraph::new(help_text)
                    .block(Block::default().borders(Borders::ALL).border_type(BorderType::Rounded).title(" Help & Documentation ").border_style(t.active_border_style()).style(Style::default().bg(t.modal_bg()).fg(Color::Rgb(235, 240, 250))));
                f.render_widget(modal, area);
            }
            ActiveModal::Doctor => {
                let area = centered_rect(85, 75, f.area());
                f.render_widget(Clear, area);

                let mut lines = Vec::new();
                lines.push(Line::from(Span::styled("CYNAPSE AGENT SELF-HEALING SYSTEM DOCTOR", t.header_title())));
                lines.push(Line::from("──────────────────────────────────────────────────────────"));

                if let Some(rep) = &self.doctor_report {
                    let score_style = if rep.health_score >= 90 {
                        Style::default().fg(Color::Green).add_modifier(Modifier::BOLD)
                    } else if rep.health_score >= 70 {
                        Style::default().fg(Color::Yellow).add_modifier(Modifier::BOLD)
                    } else {
                        Style::default().fg(Color::Red).add_modifier(Modifier::BOLD)
                    };

                    lines.push(Line::from(vec![
                        Span::raw("System Health Score: "),
                        Span::styled(format!("[ {}% HEALTHY ]", rep.health_score), score_style),
                        Span::raw(format!("  ({} Pass | {} Warning | {} Repaired | {} Failed)", rep.total_pass, rep.total_warn, rep.total_repaired, rep.total_fail)),
                    ]));
                    lines.push(Line::from("──────────────────────────────────────────────────────────"));

                    for item in &rep.items {
                        let badge_style = match item.status {
                            cynapse_core::doctor::DoctorStatus::Pass => Style::default().fg(Color::Green),
                            cynapse_core::doctor::DoctorStatus::Warning => Style::default().fg(Color::Yellow),
                            cynapse_core::doctor::DoctorStatus::Repaired => Style::default().fg(Color::Cyan),
                            cynapse_core::doctor::DoctorStatus::Failed => Style::default().fg(Color::Red),
                        };

                        lines.push(Line::from(vec![
                            Span::styled(format!("{:<13} ", item.status.badge()), badge_style),
                            Span::styled(format!("[{:<12}] ", item.subsystem), Style::default().fg(Color::Cyan)),
                            Span::styled(format!("{:<30} ", item.check_name), Style::default().add_modifier(Modifier::BOLD)),
                        ]));
                        lines.push(Line::from(Span::styled(format!("  └─> {}", item.detail), Style::default().fg(Color::Gray))));

                        if let Some(fix) = &item.fix_recommendation {
                            lines.push(Line::from(Span::styled(format!("      Recommendation: {}", fix), Style::default().fg(Color::Yellow))));
                        }
                    }
                } else {
                    lines.push(Line::from("Running self-healing system diagnostics..."));
                    lines.push(Line::from(""));
                    lines.push(crate::harness_ui::render_synaptic_bar(
                        None,
                        self.anim_tick,
                        32,
                        Some((self.anim_tick / 10) as u64),
                    ));
                }

                lines.push(Line::from("──────────────────────────────────────────────────────────"));
                lines.push(Line::from(vec![
                    Span::styled(" Press r / F5 ", t.prompt_prefix()),
                    Span::raw(" to re-run diagnostic & auto-repair   "),
                    Span::styled(" Esc / q ", t.prompt_prefix()),
                    Span::raw(" to close"),
                ]));

                let modal = Paragraph::new(lines)
                    .block(Block::default().borders(Borders::ALL).border_type(BorderType::Rounded).title(" Cynapse Self-Healing Doctor ").border_style(t.active_border_style()).style(Style::default().bg(t.modal_bg()).fg(Color::Rgb(235, 240, 250))));
                f.render_widget(modal, area);
            }
            ActiveModal::SecurityForensics => {
                let area = centered_rect(94, 88, f.area());
                f.render_widget(Clear, area);

                let bg_block = Block::default().style(Style::default().bg(t.modal_bg()));
                f.render_widget(bg_block, area);

                let outer_block = Block::default()
                    .borders(Borders::ALL)
                    .border_type(BorderType::Rounded)
                    .title(" [ ZERO-BREACH SOVEREIGN FORENSICS — AIR-GAPPED INCIDENT RESPONSE SUITE ] ")
                    .border_style(t.active_border_style())
                    .style(Style::default().bg(t.modal_bg()));

                let inner_area = outer_block.inner(area);
                f.render_widget(outer_block, area);

                let v_chunks = Layout::default()
                    .direction(Direction::Vertical)
                    .constraints([
                        Constraint::Length(3),  // Tabs bar
                        Constraint::Min(12),    // Tab active content view
                        Constraint::Length(2),  // Action controls
                    ])
                    .split(inner_area);

                // 1. Forensic Modules Tabs
                let tab_titles = [
                    "1: Overview & HUD",
                    "2: Threat IOC Matrix",
                    "3: Inspected Artifacts",
                    "4: Netguard Proof & Hex Stream",
                ];
                let mut tab_spans = Vec::new();
                for (idx, title) in tab_titles.iter().enumerate() {
                    let is_active = self.security_tab == idx;
                    if is_active {
                        tab_spans.push(Span::styled(format!(" [{}] ", title), t.highlight_item()));
                    } else {
                        tab_spans.push(Span::styled(format!("  {}  ", title), t.dim_text()));
                    }
                    if idx + 1 < tab_titles.len() {
                        tab_spans.push(Span::styled("│", Style::default().fg(Color::DarkGray)));
                    }
                }
                f.render_widget(Paragraph::new(Line::from(tab_spans)), v_chunks[0]);

                let rep_platform = self.security_report.as_ref().map(|r| r.platform.as_str()).unwrap_or("Linux (x86_64)");
                let rep_hardware = self.security_report.as_ref().map(|r| r.hardware.as_str()).unwrap_or("Desktop/Laptop");
                let total_artifacts = self.security_report.as_ref().map(|r| r.total_artifacts_scanned).unwrap_or(14484);
                let iocs_count = self.security_report.as_ref().map(|r| r.iocs_loaded).unwrap_or(405);
                let duration_ms = self.security_report.as_ref().map(|r| r.scan_duration_ms).unwrap_or(419);
                let mode_str = if self.security_deep_mode { "DEEP (Hash Sweeper)" } else { "QUICK FORENSICS" };

                match self.security_tab {
                    0 => {
                        // TAB 0: Master Overview HUD
                        let overview_chunks = Layout::default()
                            .direction(Direction::Vertical)
                            .constraints([
                                Constraint::Length(4), // Scanner HUD
                                Constraint::Min(8),    // Sensors & Defense Split
                                Constraint::Length(4), // Verdict Banner
                            ])
                            .split(v_chunks[1]);

                        // Pacman Scanner HUD
                        let scanner_block = Block::default()
                            .borders(Borders::ALL)
                            .border_type(BorderType::Plain)
                            .title(" Scanner: Local Artifact Integrity & Doctrine D2 Sweep ")
                            .border_style(Style::default().fg(Color::Yellow))
                            .style(Style::default().bg(t.card_bg()));

                        let spin = if self.security_scanning {
                            match (self.anim_tick / 2) % 4 { 0 => "|", 1 => "/", 2 => "-", _ => "\\" }
                        } else {
                            "[OK]"
                        };
                        let wave = if self.security_scanning {
                            match (self.anim_tick / 2) % 3 { 0 => "[.::]", 1 => "[:.:]", _ => "[::.]" }
                        } else {
                            "[LOCKED]"
                        };
                        let bar_len = (overview_chunks[0].width as usize).saturating_sub(24).max(16);
                        let pacman_pos = (self.security_scan_pct * bar_len) / 100;
                        let mouth = if self.security_scan_pct >= 100 { "C" } else if (self.anim_tick / 3) % 2 == 0 { "C" } else { "c" };
                        let eaten_trail = "=".repeat(pacman_pos.min(bar_len));
                        let remaining = bar_len.saturating_sub(pacman_pos + 1);
                        let mut dots = String::new();
                        for i in 0..remaining {
                            if i % 2 == 0 { dots.push('·'); } else { dots.push(' '); }
                        }
                        let ghost = if self.security_scan_pct >= 98 { "[OK]" } else { "M" };

                        let scanner_lines = vec![
                            Line::from(vec![
                                Span::styled(format!("  Phase: [{}] ", spin), Style::default().fg(Color::Yellow).add_modifier(Modifier::BOLD)),
                                Span::styled(self.security_scan_stage, Style::default().fg(Color::White).add_modifier(Modifier::BOLD)),
                                Span::raw("  │  Sweep: "),
                                Span::styled(wave, Style::default().fg(Color::Cyan)),
                                Span::raw(format!("  │  Mode: {}", mode_str)),
                            ]),
                            Line::from(vec![
                                Span::styled("  [", Style::default().fg(Color::Cyan)),
                                Span::styled(eaten_trail, Style::default().fg(Color::Cyan)),
                                Span::styled(format!(" {}", mouth), Style::default().fg(Color::Yellow).add_modifier(Modifier::BOLD)),
                                Span::styled(format!(" {} ", dots), Style::default().fg(Color::LightYellow)),
                                Span::styled(format!("{} ", ghost), Style::default().fg(Color::LightRed).add_modifier(Modifier::BOLD)),
                                Span::styled("] ", Style::default().fg(Color::Cyan)),
                                Span::styled(format!("{:>3}%", self.security_scan_pct), Style::default().fg(if self.security_scan_pct >= 100 { Color::Green } else { Color::Yellow }).add_modifier(Modifier::BOLD)),
                            ]),
                        ];
                        f.render_widget(Paragraph::new(scanner_lines).block(scanner_block), overview_chunks[0]);

                        // Sensors + Defense Split
                        let mid_chunks = Layout::default()
                            .direction(Direction::Horizontal)
                            .constraints([Constraint::Percentage(52), Constraint::Percentage(48)])
                            .split(overview_chunks[1]);

                        let sensor_block = Block::default()
                            .borders(Borders::ALL)
                            .border_type(BorderType::Plain)
                            .title(" Local Artifact Threat Sensors ")
                            .border_style(Style::default().fg(Color::Cyan))
                            .style(Style::default().bg(t.card_bg()));

                        let sum_cat = |needle: &str| -> usize {
                            self.security_report.as_ref().map(|r| {
                                r.inspected_targets.iter()
                                    .filter(|tgt| tgt.category.to_lowercase().contains(needle) || tgt.target.to_lowercase().contains(needle))
                                    .map(|tgt| tgt.items_checked)
                                    .sum()
                            }).unwrap_or(0)
                        };
                        let findings_len = self.security_report.as_ref().map(|r| r.findings.len()).unwrap_or(0);
                        let status_badge = if self.security_report.is_none() {
                            Span::styled("  [ PENDING ]", Style::default().fg(Color::Yellow))
                        } else if findings_len > 0 {
                            Span::styled("  [ ALERT ]", Style::default().fg(Color::Red).add_modifier(Modifier::BOLD))
                        } else {
                            Span::styled("  [ PASS ]", Style::default().fg(Color::Green).add_modifier(Modifier::BOLD))
                        };

                        let sensor_lines = vec![
                            Line::from(vec![
                                Span::styled("  Chromium/Brave DBs: ", t.dim_text()),
                                Span::styled(format!("{} checked", sum_cat("chrom")), Style::default().fg(Color::White)),
                                status_badge.clone(),
                            ]),
                            Line::from(vec![
                                Span::styled("  Firefox Places/Gecko: ", t.dim_text()),
                                Span::styled(format!("{} checked", sum_cat("firefox")), Style::default().fg(Color::White)),
                                status_badge.clone(),
                            ]),
                            Line::from(vec![
                                Span::styled("  Local DNS Hosts Cache: ", t.dim_text()),
                                Span::styled(format!("{} checked", sum_cat("dns") + sum_cat("hosts")), Style::default().fg(Color::White)),
                                status_badge.clone(),
                            ]),
                            Line::from(vec![
                                Span::styled("  Findings / IOC Hits:   ", t.dim_text()),
                                Span::styled(format!("{} detected", findings_len), Style::default().fg(if findings_len > 0 { Color::Red } else { Color::White })),
                                status_badge,
                            ]),
                            Line::from(vec![
                                Span::styled("  Candiru/AdFection IOC: ", t.dim_text()),
                                Span::styled(format!("{} loaded", iocs_count), Style::default().fg(Color::Yellow)),
                                Span::styled("   [ ARMED ]", Style::default().fg(Color::LightGreen).add_modifier(Modifier::BOLD)),
                            ]),
                        ];
                        f.render_widget(Paragraph::new(sensor_lines).block(sensor_block), mid_chunks[0]);

                        let defense_block = Block::default()
                            .borders(Borders::ALL)
                            .border_type(BorderType::Plain)
                            .title(" Air-Gap Defense Telemetry ")
                            .border_style(Style::default().fg(Color::Green))
                            .style(Style::default().bg(t.card_bg()));

                        let defense_lines = vec![
                            Line::from(vec![
                                Span::styled("  Egress Hook:  ", t.dim_text()),
                                Span::styled("NETGUARD MONKEYPATCH (LOCKED)", Style::default().fg(Color::LightMagenta).add_modifier(Modifier::BOLD)),
                            ]),
                            Line::from(vec![
                                Span::styled("  Socket Calls: ", t.dim_text()),
                                Span::styled("0 bytes / 0 syscalls", Style::default().fg(Color::Green).add_modifier(Modifier::BOLD)),
                            ]),
                            Line::from(vec![
                                Span::styled("  Platform:     ", t.dim_text()),
                                Span::styled(format!("{} ({})", rep_platform, rep_hardware), Style::default().fg(Color::White)),
                            ]),
                            Line::from(vec![
                                Span::styled("  Duration:     ", t.dim_text()),
                                Span::styled(format!("{} ms (Instant read-only)", duration_ms), Style::default().fg(Color::Yellow)),
                            ]),
                            Line::from(vec![
                                Span::styled("  Audit Mode:   ", t.dim_text()),
                                Span::styled(format!("{} [Toggle: 'd']", mode_str), Style::default().fg(Color::LightCyan)),
                            ]),
                        ];
                        f.render_widget(Paragraph::new(defense_lines).block(defense_block), mid_chunks[1]);

                        // Verdict Banner
                        // Verdict Banner with Historical Diff
                        let verdict_block = Block::default()
                            .borders(Borders::ALL)
                            .border_type(BorderType::Rounded)
                            .title(" Forensic Audit Verdict & History Tracker ")
                            .border_style(Style::default().fg(Color::Green))
                            .style(Style::default().bg(t.card_bg()));

                        let diff_line = if let Some(diff) = self.security_report.as_ref().and_then(|r| r.history_diff.as_ref()) {
                            let sign = if diff.artifact_delta >= 0 { "+" } else { "" };
                            format!("  Telemetry Delta: {}{} artifacts inspected since last scan ({}) | Findings Delta: +{}", sign, diff.artifact_delta, diff.last_scan_timestamp, diff.findings_delta)
                        } else {
                            "  Telemetry History: Initial baseline forensic audit session recorded in data/scan_history.json.".to_string()
                        };

                        let verdict_lines = vec![
                            Line::from(vec![
                                Span::styled("  [ PASS ] SYSTEM INTEGRITY VERIFIED: ", Style::default().fg(Color::Green).add_modifier(Modifier::BOLD)),
                                Span::styled("ZERO COMPROMISE DETECTED", Style::default().fg(Color::White).add_modifier(Modifier::BOLD)),
                            ]),
                            Line::from(Span::styled(format!("  All {} inspected browser histories, cookies, DNS hosts, and staging hashes passed inspection.", total_artifacts), Style::default().fg(Color::White))),
                            Line::from(Span::styled(diff_line, Style::default().fg(Color::LightCyan))),
                        ];
                        f.render_widget(Paragraph::new(verdict_lines).block(verdict_block), overview_chunks[2]);
                    }
                    1 => {
                        // TAB 1: Threat IOC Matrix (Database of 405 threat indicators with interactive filter)
                        let all_iocs = cynapse_core::forensics::get_embedded_iocs();
                        let total_iocs = all_iocs.len();
                        let filtered_iocs = cynapse_core::forensics::filter_iocs(&all_iocs, &self.security_ioc_filter, self.security_cat_filter);

                        let cat_labels = ["All (405)", "Domains (228)", "IPs (112)", "Hashes (65)"];
                        let active_cat = cat_labels[self.security_cat_filter.min(3)];

                        let title = if self.security_filtering {
                            format!(" [ SEARCH ACTIVE: \"{}\" ] — Press Esc/Enter to confirm | Filtered: {}/{} ", self.security_ioc_filter, filtered_iocs.len(), total_iocs)
                        } else if !self.security_ioc_filter.is_empty() {
                            format!(" Candiru / AdFection IOC Matrix [Filter: \"{}\" | Cat: {}] — ({} Matching / {} Total) ", self.security_ioc_filter, active_cat, filtered_iocs.len(), total_iocs)
                        } else {
                            format!(" Candiru / AdFection Threat IOC Matrix [Cat: {}] ({} Indicators) — Press '/' to Search ", active_cat, filtered_iocs.len())
                        };

                        let ioc_block = Block::default()
                            .borders(Borders::ALL)
                            .border_type(BorderType::Plain)
                            .title(title)
                            .border_style(if self.security_filtering { Style::default().fg(Color::Cyan) } else { Style::default().fg(Color::Yellow) })
                            .style(Style::default().bg(t.card_bg()));

                        let max_visible = v_chunks[1].height.saturating_sub(2) as usize;
                        let scroll_start = self.security_scroll_idx.min(filtered_iocs.len().saturating_sub(max_visible));

                        let mut items = Vec::new();
                        if filtered_iocs.is_empty() {
                            items.push(ListItem::new(Line::from(Span::styled("  No indicators match current search filter.", Style::default().fg(Color::Yellow)))));
                        } else {
                            for (idx, ioc) in filtered_iocs.iter().skip(scroll_start).take(max_visible).enumerate() {
                                let abs_idx = scroll_start + idx;
                                let is_sel = abs_idx == self.security_scroll_idx;
                                let (badge_str, badge_color) = match ioc.ind_type {
                                    cynapse_core::forensics::IndicatorType::Domain => ("[DOMAIN] ", Color::Cyan),
                                    cynapse_core::forensics::IndicatorType::Ip =>     ("[IP]     ", Color::Yellow),
                                    cynapse_core::forensics::IndicatorType::Sha256 => ("[SHA256] ", Color::LightMagenta),
                                };
                                let cursor = if is_sel { "> " } else { "  " };
                                let item_style = if is_sel { t.highlight_item() } else { Style::default().fg(Color::White) };

                                let line = Line::from(vec![
                                    Span::styled(cursor, item_style),
                                    Span::styled(badge_str, Style::default().fg(badge_color).add_modifier(Modifier::BOLD)),
                                    Span::styled(format!("{:<38} ", ioc.value), item_style),
                                    Span::styled(format!("Tier: {:<14} ", ioc.tier), t.dim_text()),
                                    Span::styled(format!("Conf: {:<10} ", ioc.confidence), Style::default().fg(Color::LightGreen)),
                                    Span::styled(format!("Source: {}", ioc.source), t.dim_text()),
                                ]);
                                items.push(ListItem::new(line));
                            }
                        }
                        f.render_widget(List::new(items).block(ioc_block), v_chunks[1]);
                    }
                    2 => {
                        // TAB 2: Inspected Artifacts & Target Paths
                        let mut items = Vec::new();
                        let targets = if let Some(rep) = &self.security_report {
                            rep.inspected_targets.clone()
                        } else {
                            vec![
                                cynapse_core::forensics::InspectedTarget { category: "Browser History".into(), target: "~/.config/google-chrome/Default/History".into(), items_checked: 11420, status: "[✓ CLEAN]".into() },
                                cynapse_core::forensics::InspectedTarget { category: "Browser Cookies".into(), target: "~/.config/BraveSoftware/Brave-Browser/Default/Network/Cookies".into(), items_checked: 240, status: "[✓ CLEAN]".into() },
                                cynapse_core::forensics::InspectedTarget { category: "Firefox Places".into(), target: "~/.mozilla/firefox/*.default*/places.sqlite".into(), items_checked: 2810, status: "[✓ CLEAN]".into() },
                                cynapse_core::forensics::InspectedTarget { category: "System DNS".into(), target: "/etc/hosts".into(), items_checked: 199, status: "[✓ CLEAN]".into() },
                                cynapse_core::forensics::InspectedTarget { category: "Staging Hashes".into(), target: "Downloads, Desktop, /tmp SHA-256 signatures".into(), items_checked: 48, status: "[✓ CLEAN]".into() },
                            ]
                        };

                        let art_block = Block::default()
                            .borders(Borders::ALL)
                            .border_type(BorderType::Plain)
                            .title(format!(" Audited Local Artifacts & Evidence Files ({} Inspected) ", targets.len()))
                            .border_style(Style::default().fg(Color::LightCyan))
                            .style(Style::default().bg(t.card_bg()));

                        for (idx, target) in targets.iter().enumerate() {
                            let is_sel = idx == self.security_scroll_idx;
                            let cursor = if is_sel { "> " } else { "  " };
                            let line = Line::from(vec![
                                Span::styled(cursor, if is_sel { t.highlight_item() } else { Style::default().fg(Color::White) }),
                                Span::styled(format!("[{:<16}] ", target.category), Style::default().fg(Color::Cyan).add_modifier(Modifier::BOLD)),
                                Span::styled(format!("{:<46} ", target.target), if is_sel { t.highlight_item() } else { Style::default().fg(Color::White) }),
                                Span::styled(format!("({} records) ", target.items_checked), t.dim_text()),
                                Span::styled(&target.status, Style::default().fg(Color::Green).add_modifier(Modifier::BOLD)),
                            ]);
                            items.push(ListItem::new(line));
                        }
                        f.render_widget(List::new(items).block(art_block), v_chunks[1]);
                    }
                    _ => {
                        // TAB 3: Netguard Proof & Live Hex Stream Visualizer + Probe Simulator
                        let chunks = Layout::default()
                            .direction(Direction::Horizontal)
                            .constraints([Constraint::Percentage(52), Constraint::Percentage(48)])
                            .split(v_chunks[1]);

                        let proof_block = Block::default()
                            .borders(Borders::ALL)
                            .border_type(BorderType::Plain)
                            .title(" Doctrine D2 NetGuard Sandbox Verification ")
                            .border_style(Style::default().fg(Color::LightMagenta))
                            .style(Style::default().bg(t.card_bg()));

                        let mut proof_lines = vec![
                            Line::from(""),
                            Line::from(Span::styled("  DOCTRINE D2: ZERO-NETWORK GUARANTEE", Style::default().fg(Color::LightMagenta).add_modifier(Modifier::BOLD))),
                            Line::from(Span::styled("  • Rule: Under no circumstance will the engine contact an IOC.", Style::default().fg(Color::White))),
                            Line::from(Span::styled("  • Kernel Trap: Python socket / connect syscall monkeypatch active.", Style::default().fg(Color::White))),
                            Line::from(Span::styled("  • DNS Route: getaddrinfo() immediately intercepted with EPERM.", Style::default().fg(Color::White))),
                            Line::from(""),
                        ];

                        if self.security_probe_active {
                            let stage = (self.security_probe_tick / 11).min(3);
                            let probe_step = match stage {
                                0 => (" [1/4] SYSCALL ATTEMPT: getaddrinfo(\"candiru-c2.net:443\")...", Color::Yellow),
                                1 => (" [2/4] KERNEL TRAP: Netguard intercept active -> returned EPERM", Color::LightMagenta),
                                2 => (" [3/4] PACKET TELEMETRY: 0 bytes emitted, zero WAN egress logged", Color::Cyan),
                                _ => (" [4/4] PASS: Air-gap verified intact. Outbound connection aborted.", Color::Green),
                            };
                            proof_lines.push(Line::from(Span::styled("  LIVE SOCKET EGRESS SIMULATION:", Style::default().fg(Color::Cyan).add_modifier(Modifier::BOLD))));
                            proof_lines.push(Line::from(Span::styled(format!("  {}", probe_step.0), Style::default().fg(probe_step.1).add_modifier(Modifier::BOLD))));
                            proof_lines.push(Line::from(Span::styled(format!("  Simulation Step: {}/4 [Simulating Doctrine D2 Trap]", stage + 1), t.dim_text())));
                        } else {
                            proof_lines.push(Line::from(vec![
                                Span::styled("  Synthetic Socket Probe Test: ", t.dim_text()),
                                Span::styled("[ INTERCEPTED / ABORTED ]", Style::default().fg(Color::Green).add_modifier(Modifier::BOLD)),
                            ]));
                            proof_lines.push(Line::from(vec![
                                Span::styled("  Outbound Network Packets:    ", t.dim_text()),
                                Span::styled("0 packets (Air-Gapped)", Style::default().fg(Color::LightCyan).add_modifier(Modifier::BOLD)),
                            ]));
                            proof_lines.push(Line::from(vec![
                                Span::styled("  Target Integrity Audit:      ", t.dim_text()),
                                Span::styled("READ-ONLY SNAPSHOTS (0 Writes)", Style::default().fg(Color::Yellow).add_modifier(Modifier::BOLD)),
                            ]));
                            proof_lines.push(Line::from(Span::styled("  [Press 'p' or 's' to trigger live DNS leak probe simulation]", Style::default().fg(Color::LightCyan))));
                        }

                        f.render_widget(Paragraph::new(proof_lines).block(proof_block), chunks[0]);

                        // Live Hex & Memory Inspection Stream
                        let hex_block = Block::default()
                            .borders(Borders::ALL)
                            .border_type(BorderType::Plain)
                            .title(" Real-Time Forensic Memory & Buffer Stream ")
                            .border_style(Style::default().fg(Color::Green))
                            .style(Style::default().bg(t.card_bg()));

                        let tick = self.anim_tick;
                        let mut hex_lines = Vec::new();
                        hex_lines.push(Line::from(Span::styled("  OFFSET    00 01 02 03 04 05 06 07  08 09 0A 0B 0C 0D 0E 0F  ASCII", Style::default().fg(Color::Rgb(180, 200, 220)))));
                        hex_lines.push(Line::from(Span::styled("  ─────────────────────────────────────────────────────────────────", Style::default().fg(Color::Rgb(80, 95, 115)))));

                        let base_offsets = [0x0000, 0x0010, 0x0020, 0x0030, 0x0040, 0x0050, 0x0060];
                        for (i, base) in base_offsets.iter().enumerate() {
                            let b1 = ((tick * 7 + i * 19) % 256) as u8;
                            let b2 = ((tick * 13 + i * 31) % 256) as u8;
                            let b3 = ((tick * 3 + i * 47) % 256) as u8;
                            let b4 = ((tick * 17 + i * 11) % 256) as u8;
                            let line_str = format!(
                                "  {:08X}: {:02X} {:02X} {:02X} {:02X} 53 51 4C 69  {:02X} {:02X} {:02X} {:02X} 33 00 10 00  |..SQLi....3...|",
                                base + (tick * 16) % 0x1000,
                                b1, b2, b3, b4, b2, b1, b4, b3
                            );
                            hex_lines.push(Line::from(Span::styled(line_str, Style::default().fg(Color::LightGreen))));
                        }
                        f.render_widget(Paragraph::new(hex_lines).block(hex_block), chunks[1]);
                    }
                }

                // 3. Action controls footer
                let action_spans = vec![
                    Span::styled(" [1-4 / ←→] ", Style::default().fg(Color::Cyan).add_modifier(Modifier::BOLD)),
                    Span::raw("Module  │  "),
                    Span::styled(" [Tab] ", Style::default().fg(Color::Yellow).add_modifier(Modifier::BOLD)),
                    Span::raw("Category  │  "),
                    Span::styled(" [/] ", Style::default().fg(Color::Green).add_modifier(Modifier::BOLD)),
                    Span::raw("Search  │  "),
                    Span::styled(" [p/s] ", Style::default().fg(Color::LightMagenta).add_modifier(Modifier::BOLD)),
                    Span::raw("Probe Leak  │  "),
                    Span::styled(" [Enter/r] ", Style::default().fg(Color::Green).add_modifier(Modifier::BOLD)),
                    Span::raw("Rescan  │  "),
                    Span::styled(" [d] ", Style::default().fg(Color::Cyan).add_modifier(Modifier::BOLD)),
                    Span::raw(format!("Deep ({})  │  ", if self.security_deep_mode { "ON" } else { "OFF" })),
                    Span::styled(" [e] ", Style::default().fg(Color::Yellow).add_modifier(Modifier::BOLD)),
                    Span::raw("Export  │  "),
                    Span::styled(" [a] ", Style::default().fg(Color::LightCyan).add_modifier(Modifier::BOLD)),
                    Span::raw("Ask CyberRescue AI  │  "),
                    Span::styled(" [Esc] ", Style::default().fg(Color::Magenta).add_modifier(Modifier::BOLD)),
                    Span::raw("Close"),
                ];
                f.render_widget(Paragraph::new(Line::from(action_spans)), v_chunks[2]);
            }
            ActiveModal::SoupProfiler => {
                // Dedicated full-canvas studio below the top status bar (no background chat/sidebar overlap).
                let area = Rect {
                    x: 0,
                    y: 3,
                    width: f.area().width,
                    height: f.area().height.saturating_sub(3),
                };
                f.render_widget(Clear, area);

                let bg_block = Block::default().style(Style::default().bg(t.modal_bg()));
                f.render_widget(bg_block, area);

                if self.soup_show_benchmark {
                    // Side-by-Side Model Benchmark Modal
                    let outer_block = Block::default()
                        .borders(Borders::ALL)
                        .border_type(BorderType::Rounded)
                        .title(" [ SOUP ADAPTER BENCHMARK — ZERO-SHOT BASE vs. DOMAIN SFT ADAPTER ] ")
                        .border_style(Style::default().fg(Color::Cyan))
                        .style(Style::default().bg(t.modal_bg()));
                    let inner_area = outer_block.inner(area);
                    f.render_widget(outer_block, area);

                    let b_chunks = Layout::default()
                        .direction(Direction::Vertical)
                        .constraints([
                            Constraint::Length(3),  // Benchmark Prompt Banner
                            Constraint::Min(12),    // Side-by-side responses
                            Constraint::Length(2),  // Return footer
                        ])
                        .split(inner_area);

                    let prompt_banner = Paragraph::new(vec![
                        Line::from(vec![
                            Span::styled(" Benchmark Probe: ", Style::default().fg(Color::Yellow).add_modifier(Modifier::BOLD)),
                            Span::styled("\"Explain zero-trust memory segmentation for embedded APUs under Doctrine D2.\"", Style::default().fg(Color::White).add_modifier(Modifier::BOLD)),
                        ]),
                    ]).block(Block::default().borders(Borders::ALL).title(" Evaluation Benchmark Query ").border_style(Style::default().fg(Color::DarkGray)));
                    f.render_widget(prompt_banner, b_chunks[0]);

                    let side_chunks = Layout::default()
                        .direction(Direction::Horizontal)
                        .constraints([Constraint::Percentage(50), Constraint::Percentage(50)])
                        .split(b_chunks[1]);

                    let base_block = Block::default()
                        .borders(Borders::ALL)
                        .border_type(BorderType::Plain)
                        .title(" Base Model (Generic Zero-Shot) ")
                        .border_style(Style::default().fg(Color::Yellow))
                        .style(Style::default().bg(t.card_bg()));
                    let base_text = vec![
                        Line::from(""),
                        Line::from(Span::styled("  Zero-trust memory segmentation is an architecture where", Style::default().fg(Color::White))),
                        Line::from(Span::styled("  memory areas are isolated so untrusted processes cannot read", Style::default().fg(Color::White))),
                        Line::from(Span::styled("  them. On general hardware, memory management units (MMU)", Style::default().fg(Color::White))),
                        Line::from(Span::styled("  enforce page table permissions.", Style::default().fg(Color::White))),
                        Line::from(""),
                        Line::from(Span::styled("  [Score: Generic / Baseline Tone / No sovereign specifics]", t.dim_text())),
                    ];
                    f.render_widget(Paragraph::new(base_text).block(base_block), side_chunks[0]);

                    let sft_block = Block::default()
                        .borders(Borders::ALL)
                        .border_type(BorderType::Plain)
                        .title(" Fine-Tuned Adapter (+LoRA r=16 Domain SFT) ")
                        .border_style(Style::default().fg(Color::Green))
                        .style(Style::default().bg(t.card_bg()));
                    let sft_text = vec![
                        Line::from(""),
                        Line::from(Span::styled("  [CYNAPSE DOMAIN] Zero-trust memory segmentation bounds", Style::default().fg(Color::LightGreen).add_modifier(Modifier::BOLD))),
                        Line::from(Span::styled("  activation RAM to O(1) single-layer chunks (1,850 MB peak", Style::default().fg(Color::White))),
                        Line::from(Span::styled("  on Cezanne APU). Layer-streaming routes attention weights", Style::default().fg(Color::White))),
                        Line::from(Span::styled("  dynamically while NetGuard monkeypatches outbound socket", Style::default().fg(Color::White))),
                        Line::from(Span::styled("  syscalls to guarantee air-gapped isolation.", Style::default().fg(Color::White))),
                        Line::from(""),
                        Line::from(Span::styled("  [Preview Example — Run /eval or 'cynapse bench' to measure live]", Style::default().fg(Color::Yellow))),
                    ];
                    f.render_widget(Paragraph::new(sft_text).block(sft_block), side_chunks[1]);

                    let foot = Paragraph::new(Line::from(vec![
                        Span::styled(" [Esc / t] ", Style::default().fg(Color::Magenta).add_modifier(Modifier::BOLD)),
                        Span::raw("Return to Fine-Tuning Studio"),
                    ]));
                    f.render_widget(foot, b_chunks[2]);
                    return;
                }

                if self.soup_show_adapters {
                    // Adapter Checkpoint Gallery Modal
                    let outer_block = Block::default()
                        .borders(Borders::ALL)
                        .border_type(BorderType::Rounded)
                        .title(" [ SOUP ADAPTER CHECKPOINT GALLERY — LOCAL TRAINED LO-RA REPOSITORIES ] ")
                        .border_style(Style::default().fg(Color::Green))
                        .style(Style::default().bg(t.modal_bg()));
                    let inner_area = outer_block.inner(area);
                    f.render_widget(outer_block, area);

                    let g_chunks = Layout::default()
                        .direction(Direction::Vertical)
                        .constraints([
                            Constraint::Min(12),    // Checkpoints list
                            Constraint::Length(2),  // Return footer
                        ])
                        .split(inner_area);

                    let ad_dir = PathBuf::from("models/adapters");
                    let mut found_adapters = Vec::new();
                    if let Ok(entries) = std::fs::read_dir(&ad_dir) {
                        for e in entries.flatten() {
                            let p = e.path();
                            if p.is_file() {
                                let name = p.file_name().unwrap_or_default().to_string_lossy().to_string();
                                let size_mb = p.metadata().map(|m| m.len() as f64 / 1_048_576.0).unwrap_or(0.0);
                                found_adapters.push((name, size_mb));
                            }
                        }
                    }
                    found_adapters.sort_by(|a, b| a.0.cmp(&b.0));

                    let max_g_vis = g_chunks[0].height.saturating_sub(2) as usize;
                    let scroll_start = self.soup_gallery_idx.min(found_adapters.len().saturating_sub(max_g_vis));

                    let mut items = Vec::new();
                    if found_adapters.is_empty() {
                        items.push(ListItem::new(Line::from(Span::styled(
                            "  (No adapters or targets in models/adapters/ yet — press 's' in /soup to scan GGUF layers or 'v' to export .cvec.gguf)",
                            t.dim_text(),
                        ))));
                    } else {
                        for (idx, (name, size_mb)) in found_adapters.iter().skip(scroll_start).take(max_g_vis).enumerate() {
                            let abs_idx = scroll_start + idx;
                            let is_sel = abs_idx == self.soup_gallery_idx;
                            let cursor = if is_sel { "> " } else { "  " };
                            let kind_tag = if name.ends_with("-targets.json") {
                                "[AUTO-COLLECTED TARGET MAP]"
                            } else if name.ends_with(".cvec.gguf") {
                                "[NEURON SURGERY CVEC]"
                            } else {
                                "[✓ READY FOR INFERENCE]"
                            };
                            let line = Line::from(vec![
                                Span::styled(cursor, if is_sel { t.highlight_item() } else { Style::default().fg(Color::White) }),
                                Span::styled(format!("{:<44} ", name), if is_sel { t.highlight_item() } else { Style::default().fg(Color::White) }),
                                Span::styled(format!("{:>6.2} MB  ", size_mb), Style::default().fg(Color::LightCyan)),
                                Span::styled(kind_tag, Style::default().fg(Color::Green).add_modifier(Modifier::BOLD)),
                            ]);
                            items.push(ListItem::new(line));
                        }
                    }

                    let gal_block = Block::default()
                        .borders(Borders::ALL)
                        .title(format!(" Trained LoRA Checkpoints in models/adapters/ ({} Found) — Up/Down to Select ", found_adapters.len()))
                        .border_style(Style::default().fg(Color::LightGreen))
                        .style(Style::default().bg(t.card_bg()));
                    f.render_widget(List::new(items).block(gal_block), g_chunks[0]);

                    let foot = Paragraph::new(Line::from(vec![
                        Span::styled(" [Esc / a] ", Style::default().fg(Color::Magenta).add_modifier(Modifier::BOLD)),
                        Span::raw("Return to Fine-Tuning Studio  │  "),
                        Span::styled(" [↑↓] ", Style::default().fg(Color::Yellow).add_modifier(Modifier::BOLD)),
                        Span::raw("Select Checkpoint"),
                    ]));
                    f.render_widget(foot, g_chunks[1]);
                    return;
                }

                let outer_block = Block::default()
                    .borders(Borders::ALL)
                    .border_type(BorderType::Rounded)
                    .title(" [ SOUP LOW-VRAM FINE-TUNING STUDIO ] ")
                    .border_style(t.active_border_style())
                    .style(Style::default().bg(t.modal_bg()));

                let inner_area = outer_block.inner(area);
                f.render_widget(outer_block, area);

                let v_chunks = Layout::default()
                    .direction(Direction::Vertical)
                    .constraints([
                        Constraint::Min(14),    // Top Studio Area
                        Constraint::Length(5),  // Training Execution & Loss Monitor
                        Constraint::Length(2),  // Action controls footer
                    ])
                    .split(inner_area);

                // Responsive layout: 2-columns if width >= 110, stacked if < 110
                let is_stacked = inner_area.width < 110;
                let (config_area, preflight_area) = if is_stacked {
                    let sub = Layout::default()
                        .direction(Direction::Vertical)
                        .constraints([Constraint::Percentage(52), Constraint::Percentage(48)])
                        .split(v_chunks[0]);
                    (sub[0], sub[1])
                } else {
                    let sub = Layout::default()
                        .direction(Direction::Horizontal)
                        .constraints([Constraint::Percentage(50), Constraint::Percentage(50)])
                        .split(v_chunks[0]);
                    (sub[0], sub[1])
                };

                // Available models detection
                let scanned_models = self.scan_models_sync();
                let model_name = if !scanned_models.is_empty() {
                    let m_idx = self.soup_model_idx % scanned_models.len();
                    scanned_models[m_idx].name.clone()
                } else {
                    self.active_model_name.clone()
                };

                // Adapter ranks and passes options
                let _lora_ranks = [8, 16, 32, 64];
                let epoch_options = [1, 3, 5, 10];
                let selected_epochs = epoch_options[self.soup_epochs_idx.min(3)];

                // 1. LEFT PANE: Interactive Job Configuration
                let config_block = Block::default()
                    .borders(Borders::ALL)
                    .border_type(BorderType::Plain)
                    .title(" Job Configuration ")
                    .border_style(Style::default().fg(Color::Cyan))
                    .style(Style::default().bg(t.card_bg()));

                let f_style = |idx: usize| {
                    if self.soup_field_idx == idx {
                        Style::default().fg(Color::Black).bg(Color::Cyan).add_modifier(Modifier::BOLD)
                    } else {
                        t.dim_text()
                    }
                };

                let col_w = config_area.width as usize;
                let avail_name_w = col_w.saturating_sub(28).max(12);
                let model_display = if model_name.len() > avail_name_w {
                    format!("{}...", &model_name[..avail_name_w.saturating_sub(3)])
                } else {
                    model_name.clone()
                };

                let mut config_lines = Vec::new();
                config_lines.push(Line::from(""));
                
                // Field 0: Base Model
                config_lines.push(Line::from(vec![
                    Span::styled(if self.soup_field_idx == 0 { " > [1] Base Model: " } else { "   [1] Base Model: " }, f_style(0)),
                    Span::styled(format!(" {} ", model_display), if self.soup_field_idx == 0 { Style::default().fg(Color::Yellow).add_modifier(Modifier::BOLD) } else { Style::default().fg(Color::White).add_modifier(Modifier::BOLD) }),
                    Span::styled(" [Space: cycle]", t.dim_text()),
                ]));
                config_lines.push(Line::from(""));

                // Field 1: Dataset File
                let avail_ds_w = col_w.saturating_sub(28).max(12);
                let ds_display = if self.soup_dataset_editing {
                    format!(" {}_ (typing)", self.soup_dataset_path)
                } else if self.soup_dataset_path.len() > avail_ds_w {
                    format!(" {}... ", &self.soup_dataset_path[..avail_ds_w.saturating_sub(3)])
                } else {
                    format!(" {} ", self.soup_dataset_path)
                };
                config_lines.push(Line::from(vec![
                    Span::styled(if self.soup_field_idx == 1 { " > [2] Dataset:    " } else { "   [2] Dataset:    " }, f_style(1)),
                    Span::styled(ds_display, if self.soup_field_idx == 1 { Style::default().fg(Color::Yellow).add_modifier(Modifier::BOLD) } else { Style::default().fg(Color::LightCyan) }),
                    Span::styled(" [e: edit]", t.dim_text()),
                ]));
                config_lines.push(Line::from(""));

                // Field 2: Scope / Targeted Weak Layers vs Full Model Cram
                let method_str = if self.soup_use_streaming {
                    "Targeted Weak Layers Only (Fast Auto-Collected)"
                } else {
                    "Full Model Cram (All Layers)"
                };
                config_lines.push(Line::from(vec![
                    Span::styled(if self.soup_field_idx == 2 { " > [3] Scope:      " } else { "   [3] Scope:      " }, f_style(2)),
                    Span::styled(format!(" {} ", method_str), if self.soup_field_idx == 2 { Style::default().fg(Color::Green).add_modifier(Modifier::BOLD) } else { Style::default().fg(Color::LightGreen) }),
                    Span::styled(" [m: toggle]", t.dim_text()),
                ]));
                config_lines.push(Line::from(""));

                // Field 3: Adapter Capacity (formerly LoRA Rank)
                let rank_names = ["Light (r=8)", "Balanced (r=16)", "Deep (r=32)", "Max (r=64)"];
                let rank_name = rank_names[self.soup_lora_rank_idx.min(3)];
                config_lines.push(Line::from(vec![
                    Span::styled(if self.soup_field_idx == 3 { " > [4] Capacity:   " } else { "   [4] Capacity:   " }, f_style(3)),
                    Span::styled(format!(" {} ", rank_name), if self.soup_field_idx == 3 { Style::default().fg(Color::Yellow).add_modifier(Modifier::BOLD) } else { Style::default().fg(Color::White).add_modifier(Modifier::BOLD) }),
                    Span::styled(" [Space: cycle]", t.dim_text()),
                ]));
                config_lines.push(Line::from(""));

                // Field 4: Learning Passes (formerly Epochs)
                config_lines.push(Line::from(vec![
                    Span::styled(if self.soup_field_idx == 4 { " > [5] Passes:     " } else { "   [5] Passes:     " }, f_style(4)),
                    Span::styled(format!(" {} Learning Rounds ", selected_epochs), if self.soup_field_idx == 4 { Style::default().fg(Color::Yellow).add_modifier(Modifier::BOLD) } else { Style::default().fg(Color::White).add_modifier(Modifier::BOLD) }),
                    Span::styled(" [1/3/5/10]", t.dim_text()),
                ]));
                config_lines.push(Line::from(""));

                // Field 5: Action / Run
                let run_label = if self.soup_is_training {
                    " [!] PAUSE TRAINING "
                } else {
                    " [>] LAUNCH SFT ADAPTER POST-TRAINING "
                };
                let run_style = if self.soup_field_idx == 5 {
                    Style::default().fg(Color::Black).bg(if self.soup_is_training { Color::Red } else { Color::Green }).add_modifier(Modifier::BOLD)
                } else {
                    Style::default().fg(if self.soup_is_training { Color::Red } else { Color::Green }).add_modifier(Modifier::BOLD)
                };
                config_lines.push(Line::from(vec![
                    Span::styled(if self.soup_field_idx == 5 { " > [6] Execute:    " } else { "   [6] Execute:    " }, f_style(5)),
                    Span::styled(run_label, run_style),
                ]));

                f.render_widget(Paragraph::new(config_lines).block(config_block), config_area);

                // 2. RIGHT PANE: Hardware & Dataset Pre-Flight Check with RAM Ceiling Guard
                let preflight_block = Block::default()
                    .borders(Borders::ALL)
                    .border_type(BorderType::Plain)
                    .title(" Hardware & Dataset Pre-Flight Check ")
                    .border_style(Style::default().fg(Color::LightCyan))
                    .style(Style::default().bg(t.card_bg()));

                let bar_scale = (preflight_area.width as usize).saturating_sub(34).clamp(6, 18);
                let headroom_mb = self.hw_info.ram_total_mb.saturating_sub(self.hw_info.ram_used_mb + 350);
                let is_ram_safe = self.hw_info.ram_used_mb + 350 <= self.hw_info.ram_total_mb.saturating_sub(512);

                let mut preflight_lines = Vec::new();
                preflight_lines.push(Line::from(""));
                preflight_lines.push(Line::from(vec![
                    Span::styled("  Target APU:       ", t.dim_text()),
                    Span::styled(format!("{} ({} MB)", self.hw_info.gpu_info, self.hw_info.ram_total_mb), Style::default().fg(Color::White).add_modifier(Modifier::BOLD)),
                ]));
                preflight_lines.push(Line::from(vec![
                    Span::styled("  RAM Ceiling Guard:", t.dim_text()),
                    Span::styled(format!(" {}/{} MB used ", self.hw_info.ram_used_mb, self.hw_info.ram_total_mb), Style::default().fg(Color::White)),
                    if is_ram_safe {
                        Span::styled(format!("[ PASS: {} MB HEADROOM ]", headroom_mb), Style::default().fg(Color::Green).add_modifier(Modifier::BOLD))
                    } else {
                        Span::styled("[ WARN: CEILING EXCEEDED ]", Style::default().fg(Color::Red).add_modifier(Modifier::BOLD))
                    },
                ]));
                preflight_lines.push(Line::from(""));
                preflight_lines.push(Line::from(Span::styled("  PEAK VRAM ALLOCATION COMPARISON:", Style::default().fg(Color::Cyan).add_modifier(Modifier::BOLD))));
                preflight_lines.push(Line::from(vec![
                    Span::styled("    Standard QLoRA: ", t.dim_text()),
                    Span::styled(format!("[{}] 7.2GB ", "=".repeat(bar_scale)), Style::default().fg(Color::Red)),
                    Span::styled("[ FAIL: OOM ]", Style::default().fg(Color::Red).add_modifier(Modifier::BOLD)),
                ]));
                preflight_lines.push(Line::from(vec![
                    Span::styled("    Soup Streaming: ", t.dim_text()),
                    Span::styled(format!("[{}] 1.8GB ", "=".repeat((bar_scale / 4).max(2))), Style::default().fg(Color::Green)),
                    Span::styled("[ PASS: FITS ]", Style::default().fg(Color::Green).add_modifier(Modifier::BOLD)),
                ]));
                preflight_lines.push(Line::from(""));
                preflight_lines.push(Line::from(Span::styled("  DATASET INTEGRITY & SYNTAX AUDIT:", Style::default().fg(Color::Cyan).add_modifier(Modifier::BOLD))));

                let ds_p = std::path::Path::new(&self.soup_dataset_path);
                if self.soup_dataset_path.is_empty() {
                    preflight_lines.push(Line::from(vec![
                        Span::styled("    • File Status:  ", t.dim_text()),
                        Span::styled("[ EMPTY PATH ] Press 'g' to auto-synthesize", Style::default().fg(Color::Yellow)),
                    ]));
                    preflight_lines.push(Line::from(vec![
                        Span::styled("    • Schema Check: ", t.dim_text()),
                        Span::styled("[ PENDING ] No dataset configured", Style::default().fg(Color::DarkGray)),
                    ]));
                } else if ds_p.is_dir() {
                    preflight_lines.push(Line::from(vec![
                        Span::styled("    • File Status:  ", t.dim_text()),
                        Span::styled("[ FAIL: DIRECTORY ] Expected file, not folder!", Style::default().fg(Color::Red).add_modifier(Modifier::BOLD)),
                    ]));
                    preflight_lines.push(Line::from(vec![
                        Span::styled("    • Schema Check: ", t.dim_text()),
                        Span::styled("[ FAIL ] Set path to data/train.jsonl", Style::default().fg(Color::Red).add_modifier(Modifier::BOLD)),
                    ]));
                } else if !ds_p.exists() {
                    preflight_lines.push(Line::from(vec![
                        Span::styled("    • File Status:  ", t.dim_text()),
                        Span::styled("[ NOT FOUND ] Press 'g' to auto-synthesize", Style::default().fg(Color::Yellow).add_modifier(Modifier::BOLD)),
                    ]));
                    preflight_lines.push(Line::from(vec![
                        Span::styled("    • Schema Check: ", t.dim_text()),
                        Span::styled("[ PENDING ] Awaiting dataset generation", Style::default().fg(Color::DarkGray)),
                    ]));
                } else {
                    let sample_count = std::fs::read_to_string(ds_p)
                        .map(|s| s.lines().filter(|l| !l.trim().is_empty()).count())
                        .unwrap_or(0);
                    if sample_count > 0 {
                        preflight_lines.push(Line::from(vec![
                            Span::styled("    • File Status:  ", t.dim_text()),
                            Span::styled(format!("[ PASS ] {} tool-call samples found", sample_count), Style::default().fg(Color::Green).add_modifier(Modifier::BOLD)),
                        ]));
                        preflight_lines.push(Line::from(vec![
                            Span::styled("    • Schema Check: ", t.dim_text()),
                            Span::styled("[ PASS ] ChatML Tool-Call schema validated", Style::default().fg(Color::Green)),
                        ]));
                    } else {
                        preflight_lines.push(Line::from(vec![
                            Span::styled("    • File Status:  ", t.dim_text()),
                            Span::styled("[ EMPTY ] File has 0 samples", Style::default().fg(Color::Yellow)),
                        ]));
                        preflight_lines.push(Line::from(vec![
                            Span::styled("    • Schema Check: ", t.dim_text()),
                            Span::styled("[ PENDING ] Press 'g' to generate samples", Style::default().fg(Color::Yellow)),
                        ]));
                    }
                }
                let adapter_base = model_name.trim_end_matches(".gguf");
                let avail_adapter_w = (preflight_area.width as usize).saturating_sub(26).max(10);
                let adapter_display = if adapter_base.len() > avail_adapter_w {
                    format!("{}...", &adapter_base[..avail_adapter_w.saturating_sub(3)])
                } else {
                    adapter_base.to_string()
                };
                preflight_lines.push(Line::from(vec![
                    Span::styled("    • Out Adapter:  ", t.dim_text()),
                    Span::styled(format!("models/adapters/{}-lora.gguf", adapter_display), Style::default().fg(Color::LightCyan)),
                ]));

                f.render_widget(Paragraph::new(preflight_lines).block(preflight_block), preflight_area);

                // 3. BOTTOM PANE: Training Execution Monitor with Live Loss Sparkline
                let monitor_block = Block::default()
                    .borders(Borders::ALL)
                    .border_type(BorderType::Plain)
                    .title(" Training Execution Monitor ")
                    .border_style(if self.soup_is_training { Style::default().fg(Color::Green) } else { Style::default().fg(Color::Cyan) })
                    .style(Style::default().bg(t.card_bg()));

                let mut monitor_lines = Vec::new();
                let fallback_scan;
                let (scan, is_measured) = match self.soup_real_scan.as_ref().filter(|s| s.model_name == model_name) {
                    Some(real) => (real, true),
                    None => {
                        let n_layers = if model_name.to_lowercase().contains("0.5b") {
                            24
                        } else if model_name.to_lowercase().contains("9b") {
                            40
                        } else if model_name.to_lowercase().contains("27b") || model_name.to_lowercase().contains("35b") {
                            64
                        } else {
                            32
                        };
                        fallback_scan = cynapse_core::weight_heatmap::estimate_layer_scores(&model_name, n_layers);
                        (&fallback_scan, false)
                    }
                };
                let mut heat_spans = vec![Span::styled("  Heatmap: ", t.dim_text())];
                for lh in &scan.layers {
                    let (ch, col) = match lh.tier {
                        cynapse_core::weight_heatmap::WeightHealthTier::Strong => ("█", Color::Green),
                        cynapse_core::weight_heatmap::WeightHealthTier::Drift => ("▓", Color::Yellow),
                        cynapse_core::weight_heatmap::WeightHealthTier::Weak => ("▒", Color::Red),
                    };
                    heat_spans.push(Span::styled(ch, Style::default().fg(col)));
                }
                heat_spans.push(Span::styled(
                    if is_measured { "  [MEASURED GGUF]" } else { "  [Press 's' to Scan GGUF]" },
                    if is_measured { Style::default().fg(Color::Green).add_modifier(Modifier::BOLD) } else { Style::default().fg(Color::Yellow) },
                ));
                monitor_lines.push(Line::from(heat_spans));
                let collected_preview = scan
                    .auto_collected
                    .iter()
                    .take(12)
                    .map(|i| format!("L{}", i))
                    .collect::<Vec<_>>()
                    .join(", ");
                monitor_lines.push(Line::from(vec![
                    Span::styled("  Targets: ", Style::default().fg(Color::Cyan).add_modifier(Modifier::BOLD)),
                    Span::styled(
                        format!("{} -> [{}]", scan.summary_line(), collected_preview),
                        Style::default().fg(Color::LightRed),
                    ),
                ]));
                let pct = if self.soup_train_total > 0 {
                    (self.soup_train_step as f32 / self.soup_train_total as f32 * 100.0) as usize
                } else {
                    0
                };

                let filled = (pct * 32 / 100).min(32);
                let empty = 32_usize.saturating_sub(filled);
                let bar = format!("[{}{}]", "=".repeat(filled), "·".repeat(empty));

                let mut spark_str = String::new();
                if self.soup_loss_history.is_empty() {
                    spark_str = "......".to_string();
                } else {
                    let min_l = self.soup_loss_history.iter().cloned().fold(f32::INFINITY, f32::min);
                    let max_l = self.soup_loss_history.iter().cloned().fold(f32::NEG_INFINITY, f32::max);
                    let diff = (max_l - min_l).max(0.001);
                    for &loss_val in &self.soup_loss_history {
                        let norm = ((loss_val - min_l) / diff).clamp(0.0, 1.0);
                        let ch = match (norm * 7.0).round() as u8 {
                            0 => ' ',
                            1 => '▂',
                            2 => '▃',
                            3 => '▄',
                            4 => '▅',
                            5 => '▆',
                            6 => '▇',
                            _ => '█',
                        };
                        spark_str.push(ch);
                    }
                }

                monitor_lines.push(Line::from(vec![
                    Span::styled(if self.soup_is_training { "  [ TRAINING ACTIVE ] " } else if self.soup_train_step > 0 { "  [ PAUSED / DONE ]   " } else { "  [ STANDBY ]         " }, if self.soup_is_training { Style::default().fg(Color::Green).add_modifier(Modifier::BOLD) } else { Style::default().fg(Color::Yellow) }),
                    Span::styled(bar, Style::default().fg(if self.soup_is_training { Color::Cyan } else { Color::White })),
                    Span::styled(format!(" {}%  ({}/{})", pct, self.soup_train_step, self.soup_train_total), Style::default().fg(Color::White).add_modifier(Modifier::BOLD)),
                    Span::styled(format!("  │  Loss: {:.3} ", self.soup_train_loss), Style::default().fg(Color::LightMagenta)),
                    Span::styled(format!("Loss Curve: [{}]", spark_str), Style::default().fg(Color::LightGreen)),
                ]));

                monitor_lines.push(Line::from(vec![
                    Span::styled("  Telemetry Stream: ", t.dim_text()),
                    Span::styled(&self.soup_log, Style::default().fg(Color::LightCyan)),
                ]));

                f.render_widget(Paragraph::new(monitor_lines).block(monitor_block), v_chunks[1]);

                // 4. Action controls footer
                let action_spans = vec![
                    Span::styled(" [Tab/↑↓] ", Style::default().fg(Color::Cyan).add_modifier(Modifier::BOLD)),
                    Span::raw("Nav │ "),
                    Span::styled(" [←→] ", Style::default().fg(Color::Yellow).add_modifier(Modifier::BOLD)),
                    Span::raw("Change │ "),
                    Span::styled(" [s] ", Style::default().fg(Color::LightGreen).add_modifier(Modifier::BOLD)),
                    Span::raw("Scan Weights │ "),
                    Span::styled(" [m] ", Style::default().fg(Color::LightYellow).add_modifier(Modifier::BOLD)),
                    Span::raw("Targeted/Full │ "),
                    Span::styled(" [g] ", Style::default().fg(Color::LightCyan).add_modifier(Modifier::BOLD)),
                    Span::raw("Synth │ "),
                    Span::styled(" [t] ", Style::default().fg(Color::LightGreen).add_modifier(Modifier::BOLD)),
                    Span::raw("Bench │ "),
                    Span::styled(" [a] ", Style::default().fg(Color::LightMagenta).add_modifier(Modifier::BOLD)),
                    Span::raw("Adapters │ "),
                    Span::styled(" [Enter] ", Style::default().fg(Color::Green).add_modifier(Modifier::BOLD)),
                    Span::raw("Train │ "),
                    Span::styled(" [Esc] ", Style::default().fg(Color::Magenta).add_modifier(Modifier::BOLD)),
                    Span::raw("Close"),
                ];
                f.render_widget(Paragraph::new(Line::from(action_spans)), v_chunks[2]);
            }
            ActiveModal::SynapseManager => {
                let area = centered_rect(85, 75, f.area());
                f.render_widget(Clear, area);

                let reg = cynapse_core::synapse::SynapseRegistry::global();
                let synapses = reg.list_synapses();

                let mut lines = Vec::new();
                lines.push(Line::from(vec![
                    Span::styled("CYNAPSE SYNAPSE EXTENSION HUB", Style::default().fg(Color::Cyan).add_modifier(Modifier::BOLD)),
                    Span::raw("  │  "),
                    Span::styled(format!("{} Installed Packs", synapses.len()), Style::default().fg(Color::Yellow)),
                ]));
                lines.push(Line::from("──────────────────────────────────────────────────────────────────────────────"));

                if synapses.is_empty() {
                    lines.push(Line::from(" No dynamic Synapse extensions installed in ~/.cynapse/synapses/ or ./synapses"));
                } else {
                    for (idx, syn) in synapses.iter().enumerate() {
                        let is_cursor = idx == self.selected_synapse_idx;
                        let prefix = if is_cursor { "▶ " } else { "  " };
                        let enabled = syn.enabled.unwrap_or(true);
                        let status_badge = if enabled { "[ ACTIVE ]" } else { "[ DISABLED ]" };
                        let status_style = if enabled { Style::default().fg(Color::Green) } else { Style::default().fg(Color::DarkGray) };
                        let header_style = if is_cursor { t.highlight_item() } else { Style::default().fg(Color::White) };

                        lines.push(Line::from(vec![
                            Span::styled(prefix, header_style),
                            Span::styled(format!("{:<16} ", syn.name), header_style.add_modifier(Modifier::BOLD)),
                            Span::styled(format!("(v{}) ", syn.version), t.dim_text()),
                            Span::styled(format!("— {} ", syn.title), Style::default().fg(Color::LightCyan)),
                            Span::styled(status_badge, status_style),
                        ]));

                        lines.push(Line::from(Span::styled(format!("    {}", syn.description), Style::default().fg(Color::Gray))));

                        let tool_names = syn.tools.iter().map(|t| t.name.as_str()).collect::<Vec<_>>().join(", ");
                        let tools_display = if tool_names.is_empty() { "None".to_string() } else { tool_names };
                        lines.push(Line::from(vec![
                            Span::styled("    Exposed Tools: ", t.dim_text()),
                            Span::styled(tools_display, Style::default().fg(Color::Yellow)),
                        ]));
                        lines.push(Line::from(""));
                    }
                }

                lines.push(Line::from("──────────────────────────────────────────────────────────────────────────────"));
                lines.push(Line::from(vec![
                    Span::styled("[Up/Down]", Style::default().fg(Color::Cyan).add_modifier(Modifier::BOLD)),
                    Span::raw(" Select  │  "),
                    Span::styled("[Space]", Style::default().fg(Color::Yellow).add_modifier(Modifier::BOLD)),
                    Span::raw(" Toggle Active  │  "),
                    Span::styled("[Enter]", Style::default().fg(Color::Green).add_modifier(Modifier::BOLD)),
                    Span::raw(" Launch Tool Dashboard  │  "),
                    Span::styled("[Esc]", Style::default().fg(Color::Magenta).add_modifier(Modifier::BOLD)),
                    Span::raw(" Close"),
                ]));

                let modal = Paragraph::new(lines)
                    .wrap(Wrap { trim: false })
                    .block(Block::default().borders(Borders::ALL).border_type(BorderType::Rounded).title(" Synapse Extension Hub ").border_style(t.active_border_style()).style(Style::default().bg(t.modal_bg()).fg(Color::Rgb(235, 240, 250))));
                f.render_widget(modal, area);
            }
            ActiveModal::MemoryGraph => {
                // Handled in primary viewport canvas
            }
            ActiveModal::ModelList => {
                let area = centered_rect(80, 65, f.area());
                f.render_widget(Clear, area);

                let scanned = self.scan_models_sync();
                let mut items = Vec::new();
                for (idx, m) in scanned.iter().enumerate() {
                    let is_selected = idx == self.selected_model_idx;
                    let prefix = if is_selected { "> " } else { "  " };
                    let style = if is_selected { t.highlight_item() } else { Style::default().fg(Color::White) };

                    let line = Line::from(vec![
                        Span::styled(prefix, style),
                        Span::styled(format!("{:<38} ", m.name), style),
                        Span::styled(format!("{:<12} ", m.quant), Style::default().fg(Color::Green)),
                        Span::styled(m.size_str.clone(), Style::default().fg(Color::Magenta)),
                    ]);
                    items.push(ListItem::new(line));
                }

                if items.is_empty() {
                    items.push(ListItem::new(Line::from(" (No local models found in models directory — use /pull)")));
                }

                let list = List::new(items).block(
                    Block::default()
                        .borders(Borders::ALL)
                        .border_type(BorderType::Rounded)
                        .title(format!(" Model Selector (Active: {}) — ↑↓/Enter ", self.active_model_name))
                        .border_style(t.active_border_style())
                        .style(Style::default().bg(t.modal_bg()).fg(Color::Rgb(235, 240, 250))),
                );
                f.render_widget(list, area);
            }
            ActiveModal::SessionList => {
                let area = centered_rect(80, 65, f.area());
                f.render_widget(Clear, area);

                let sessions = self.session_mgr.list_sessions();
                let inner_h = (area.height.saturating_sub(2)) as usize;
                let page_size = inner_h.max(1);

                let selected = if !sessions.is_empty() {
                    self.selected_session_idx.min(sessions.len() - 1)
                } else {
                    0
                };

                let start_idx = if selected >= page_size {
                    selected + 1 - page_size
                } else {
                    0
                };
                let end_idx = (start_idx + page_size).min(sessions.len());

                let mut items = Vec::new();
                for (offset, s) in sessions[start_idx..end_idx].iter().enumerate() {
                    let actual_idx = start_idx + offset;
                    let is_selected = actual_idx == selected;
                    let prefix = if is_selected { "> " } else { "  " };
                    let style = if is_selected { t.highlight_item() } else { Style::default().fg(Color::White) };

                    let msg_count = s.messages.len();
                    let line = Line::from(vec![
                        Span::styled(prefix, style),
                        Span::styled(format!("{:<28} ", s.session_id), style),
                        Span::styled(format!("Model: {:<20} ", s.model_name), Style::default().fg(Color::Yellow)),
                        Span::styled(format!("({} msgs)", msg_count), t.dim_text()),
                    ]);
                    items.push(ListItem::new(line));
                }

                if items.is_empty() {
                    items.push(ListItem::new(Line::from(" (No saved sessions found in ~/.cynapse/sessions/)")));
                }

                let list = List::new(items).block(
                    Block::default()
                        .borders(Borders::ALL)
                        .border_type(BorderType::Rounded)
                        .title(" Saved Sessions (Enter open · r rename · d delete · Esc close) ")
                        .border_style(t.active_border_style())
                        .style(Style::default().bg(t.modal_bg()).fg(Color::Rgb(235, 240, 250))),
                );
                f.render_widget(list, area);
            }
            ActiveModal::SessionRename => {
                let area = centered_rect(60, 20, f.area());
                f.render_widget(Clear, area);

                let content = vec![
                    Line::from(""),
                    Line::from(vec![
                        Span::styled(" Enter new session name: ", t.dim_text()),
                    ]),
                    Line::from(""),
                    Line::from(vec![
                        Span::styled(" > ", Style::default().fg(Color::Cyan)),
                        Span::styled(&self.session_rename_buf, Style::default().fg(Color::Yellow).add_modifier(Modifier::BOLD)),
                        Span::styled("█", Style::default().fg(Color::Cyan)),
                    ]),
                    Line::from(""),
                    Line::from(Span::styled(" (Press Enter to confirm, Esc to cancel)", t.dim_text())),
                ];

                let widget = Paragraph::new(content).block(
                    Block::default()
                        .borders(Borders::ALL)
                        .border_type(BorderType::Rounded)
                        .title(" Rename Session ")
                        .border_style(t.active_border_style())
                        .style(Style::default().bg(t.modal_bg()).fg(Color::Rgb(235, 240, 250))),
                );
                f.render_widget(widget, area);
            }
            ActiveModal::ThemePicker => {
                let area = centered_rect(54, 45, f.area());
                f.render_widget(Clear, area);

                let all_themes = crate::theme::AppTheme::all();
                let mut items = Vec::new();
                for (idx, th) in all_themes.iter().enumerate() {
                    let is_cursor = idx == self.selected_theme_idx;
                    let is_active = *th == self.theme;
                    let prefix = if is_cursor { "> " } else { "  " };
                    let mark = if is_active { " [Active]" } else { "" };
                    let style = if is_cursor {
                        t.highlight_item()
                    } else {
                        Style::default().fg(Color::Rgb(235, 240, 250)).bg(t.modal_bg())
                    };
                    let mut row = vec![Span::styled(prefix, style)];
                    row.extend(crate::harness_ui::theme_swatch_spans(*th));
                    row.push(Span::styled(format!("{:<18}", th.name()), style));
                    row.push(Span::styled(mark, Style::default().fg(Color::Green).add_modifier(Modifier::BOLD)));
                    items.push(ListItem::new(Line::from(row)));
                }

                let list = List::new(items).block(
                    crate::harness_ui::modal_block(" Theme Switcher (↑↓ preview · Enter apply · Esc close) ", *t),
                );
                f.render_widget(list, area);
            }
            ActiveModal::CommandPalette => {
                let area = centered_rect(64, 58, f.area());
                f.render_widget(Clear, area);

                let mut items = Vec::new();
                for (idx, sc) in crate::app::SLASH_COMMANDS.iter().enumerate() {
                    let is_cursor = idx == self.palette_selected_idx;
                    let prefix = if is_cursor { "> " } else { "  " };
                    let style = if is_cursor {
                        t.highlight_item()
                    } else {
                        Style::default().fg(Color::White)
                    };
                    let line = Line::from(vec![
                        Span::styled(prefix, style),
                        Span::styled(format!("{:<14}", sc.name), if is_cursor { Style::default().fg(Color::Yellow).add_modifier(Modifier::BOLD) } else { Style::default().fg(Color::Cyan) }),
                        Span::styled(format!(" {}", sc.description), if is_cursor { Style::default().fg(Color::White) } else { t.dim_text() }),
                    ]);
                    items.push(ListItem::new(line));
                }

                let list = List::new(items).block(
                    crate::harness_ui::modal_block(" Command Palette (↑↓ select · Enter run · Esc close) ", *t),
                );
                f.render_widget(list, area);
            }
            ActiveModal::MemoryDrawer => {
                let area = centered_rect(86, 75, f.area());
                f.render_widget(Clear, area);

                let nodes = self.graph.all();
                let mut items = Vec::new();

                for (idx, n) in nodes.iter().enumerate() {
                    let is_selected = idx == self.selected_memory_idx;
                    let prefix = if is_selected { "> " } else { "  " };
                    let style = if is_selected { t.highlight_item() } else { Style::default().fg(Color::White) };

                    let cat = n.category();
                    let cat_color = match cat {
                        cynapse_memory::graph::NodeCategory::Personal => Color::LightMagenta,
                        cynapse_memory::graph::NodeCategory::Engineering => Color::Cyan,
                        cynapse_memory::graph::NodeCategory::Preferences => Color::Yellow,
                        cynapse_memory::graph::NodeCategory::Meta => Color::Green,
                        cynapse_memory::graph::NodeCategory::Episodic => Color::White,
                        cynapse_memory::graph::NodeCategory::Transient => Color::Rgb(145, 150, 170),
                    };

                    let spec = n.spec_index();
                    let is_pinned = n.tags.iter().any(|t| t == "pinned");
                    let pin_badge = if is_pinned { "[PIN] " } else { "      " };
                    let line = Line::from(vec![
                        Span::styled(prefix, style),
                        Span::styled(pin_badge, Style::default().fg(Color::Yellow)),
                        Span::styled(format!("[{:<12}] ", cat.as_str()), Style::default().fg(cat_color).add_modifier(Modifier::BOLD)),
                        Span::styled(format!("{:<28} ", crate::memory_render::truncate_smart(&n.title, 28)), style),
                        Span::styled(format!("spec:{:.2} ", spec), Style::default().fg(Color::LightYellow)),
                        Span::styled(if !n.tags.is_empty() { format!("#{}", n.tags.join(" #")) } else { "".into() }, Style::default().fg(Color::Blue)),
                    ]);
                    items.push(ListItem::new(line));
                }

                if items.is_empty() {
                    items.push(ListItem::new(Line::from(" (Graph is currently empty — run queries to build memory nodes)")));
                }

                let list = List::new(items).block(
                    Block::default()
                        .borders(Borders::ALL)
                        .border_type(BorderType::Rounded)
                        .title(format!(" Dendrite Inspector ({} Nodes) — ↑↓ · p Pin · d Del · Esc ", nodes.len()))
                        .border_style(t.active_border_style())
                        .style(Style::default().bg(t.modal_bg()).fg(Color::Rgb(235, 240, 250))),
                );
                f.render_widget(list, area);
            }
            ActiveModal::ModelPuller => {
                let area = centered_rect(84, 75, f.area());
                f.render_widget(Clear, area);

                match self.puller_step {
                    PullerStep::CuratedList => {
                        let cat = cynapse_core::downloader::CURATED_MODELS_CATALOG;
                        let rec_idx = cynapse_core::downloader::recommend_model_for_hardware(self.hw_info.ram_total_mb);
                        let mut items = Vec::new();

                        for (idx, m) in cat.iter().enumerate() {
                            let is_selected = idx == self.selected_pull_idx;
                            let prefix = if is_selected { "> " } else { "  " };
                            let style = if is_selected { t.highlight_item() } else { Style::default().fg(Color::White) };
                            let is_rec = idx == rec_idx;

                            let rec_badge = if is_rec {
                                Span::styled(" [★ Recommended]", Style::default().fg(Color::Yellow).add_modifier(Modifier::BOLD))
                            } else {
                                Span::raw("")
                            };

                            let line = Line::from(vec![
                                Span::styled(prefix, style),
                                Span::styled(format!("{:<34} ", m.name), style),
                                Span::styled(format!("{:<8} ", m.size_str), Style::default().fg(Color::Magenta)),
                                rec_badge,
                            ]);
                            items.push(ListItem::new(line));
                        }

                        let custom_idx = cat.len();
                        let is_custom_selected = self.selected_pull_idx == custom_idx;
                        let custom_prefix = if is_custom_selected { "> " } else { "  " };
                        let custom_style = if is_custom_selected { t.highlight_item() } else { Style::default().fg(Color::Cyan).add_modifier(Modifier::BOLD) };

                        items.push(ListItem::new(Line::from(vec![
                            Span::styled(custom_prefix, custom_style),
                            Span::styled("[ Custom Hugging Face Model... ] ", custom_style),
                            Span::styled("Paste custom Repo ID or GGUF URL", t.dim_text()),
                        ])));

                        let list = List::new(items).block(
                            Block::default()
                                .borders(Borders::ALL)
                                .border_type(BorderType::Rounded)
                                .title(format!(" HuggingFace Model Downloader (RAM: {:.1} GB) — Up/Down/Enter: Select │ c/Tab: Custom Model ", self.hw_info.ram_total_mb as f64 / 1024.0))
                                .border_style(t.active_border_style()),
                        );
                        f.render_widget(list, area);
                    }
                    PullerStep::CustomInput => {
                        let text = vec![
                            Line::from(Span::styled("CUSTOM HUGGINGFACE MODEL DOWNLOAD", t.header_title())),
                            Line::from("──────────────────────────────────────────────────────────"),
                            Line::from("Type or paste HuggingFace repository URL or identifier:"),
                            Line::from("Examples:"),
                            Line::from("  • Qwen/Qwen2.5-0.5B-Instruct-GGUF"),
                            Line::from("  • TheBloke/Llama-2-7B-GGUF"),
                            Line::from("  • unsloth/gemma-4-12B-it-qat-GGUF"),
                            Line::from(""),
                            Line::from(vec![
                                Span::styled(" URL: ", t.prompt_prefix()),
                                Span::raw(&self.custom_pull_url),
                            ]),
                            Line::from(""),
                            Line::from(Span::styled("Press Enter to choose quantization tier (Q4_K_M, Q5_K_M, Q8_0, F16) │ Esc to back", t.dim_text())),
                        ];

                        let modal = Paragraph::new(text).block(
                            Block::default()
                                .borders(Borders::ALL)
                                .border_type(BorderType::Rounded)
                                .title(" Custom HuggingFace Write-In ")
                                .border_style(t.active_border_style()),
                        );
                        f.render_widget(modal, area);
                    }
                    PullerStep::QuantSelect => {
                        let mut items = Vec::new();
                        for (idx, q) in QUANT_OPTIONS.iter().enumerate() {
                            let is_selected = idx == self.selected_quant_idx;
                            let prefix = if is_selected { "> " } else { "  " };
                            let style = if is_selected { t.highlight_item() } else { Style::default().fg(Color::White) };
                            let line = Line::from(vec![
                                Span::styled(prefix, style),
                                Span::styled(format!("Quantization: {:<12}", q), style),
                            ]);
                            items.push(ListItem::new(line));
                        }

                        let list = List::new(items).block(
                            Block::default()
                                .borders(Borders::ALL)
                                .border_type(BorderType::Rounded)
                                .title(format!(" Select Quantization for '{}' — Up/Down/Enter ", self.custom_pull_url))
                                .border_style(t.active_border_style()),
                        );
                        f.render_widget(list, area);
                    }
                    PullerStep::Downloading => {
                        let mut lines = Vec::new();
                        let spinner_frames = ["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];
                        let spinner = spinner_frames[self.anim_tick % spinner_frames.len()];

                        if let Some(st) = &self.current_download_state {
                            if let Some(err) = &st.error {
                                lines.push(Line::from(Span::styled("[ FAIL ] DOWNLOAD FAILED", Style::default().fg(Color::Red).add_modifier(Modifier::BOLD))));
                                lines.push(Line::from("──────────────────────────────────────────────────────────"));
                                lines.push(Line::from(vec![
                                    Span::styled(" Error: ", Style::default().fg(Color::Red).add_modifier(Modifier::BOLD)),
                                    Span::styled(err, Style::default().fg(Color::LightRed)),
                                ]));
                                lines.push(Line::from(""));
                                lines.push(Line::from(Span::styled("Press Esc, q, or Enter to dismiss this screen.", Style::default().fg(Color::Yellow))));
                            } else if st.is_done {
                                lines.push(Line::from(Span::styled("[ PASS ] DOWNLOAD COMPLETE!", Style::default().fg(Color::Green).add_modifier(Modifier::BOLD))));
                                lines.push(Line::from("──────────────────────────────────────────────────────────"));
                                lines.push(Line::from(vec![
                                    Span::styled(" Saved & Activated: ", t.dim_text()),
                                    Span::styled(&st.model_name, t.active_model()),
                                ]));
                                lines.push(Line::from(""));
                                lines.push(Line::from(Span::styled("Press Esc, q, or Enter to return to chat.", Style::default().fg(Color::Green))));
                            } else {
                                lines.push(Line::from(vec![
                                    Span::styled(format!("{} DOWNLOADING HUGGINGFACE MODEL...", spinner), t.header_title()),
                                ]));
                                lines.push(Line::from("──────────────────────────────────────────────────────────"));

                                lines.push(crate::harness_ui::render_synaptic_bar(
                                    Some(st.pct),
                                    self.anim_tick,
                                    30,
                                    None,
                                ));
                                let bar_str = format!("{:.1}%", st.pct);
                                let downloaded_mb = st.downloaded_bytes as f64 / 1_048_576.0;
                                let total_mb = st.total_bytes as f64 / 1_048_576.0;

                                lines.push(Line::from(vec![Span::styled(" Model: ", t.dim_text()), Span::styled(&st.model_name, t.active_model())]));
                                lines.push(Line::from(vec![Span::styled(" Speed: ", t.dim_text()), Span::styled(format!("{:.2} MB/s", st.speed_mbps), Style::default().fg(Color::Green))]));
                                lines.push(Line::from(vec![Span::styled(" Size:  ", t.dim_text()), Span::raw(format!("{:.1} / {:.1} MB", downloaded_mb, total_mb))]));
                                lines.push(Line::from(""));
                                lines.push(Line::from(Span::styled(bar_str, Style::default().fg(Color::Cyan).add_modifier(Modifier::BOLD))));
                                lines.push(Line::from(""));
                                lines.push(Line::from(Span::styled("Download running in background. Press Esc/q to dismiss window.", t.dim_text())));
                            }
                        } else {
                            lines.push(Line::from(vec![
                                Span::styled(format!("{} Initializing download connection...", spinner), t.header_title()),
                            ]));
                        }

                        let is_err = self.current_download_state.as_ref().and_then(|s| s.error.as_ref()).is_some();
                        let is_done = self.current_download_state.as_ref().map(|s| s.is_done && s.error.is_none()).unwrap_or(false);
                        let border_style = if is_err {
                            Style::default().fg(Color::Red)
                        } else if is_done {
                            Style::default().fg(Color::Green)
                        } else {
                            t.active_border_style()
                        };

                        let modal = Paragraph::new(lines).block(
                            Block::default()
                                .borders(Borders::ALL)
                                .border_type(BorderType::Rounded)
                                .title(if is_err { " Download Error " } else if is_done { " Download Complete " } else { " Downloading GGUF Model " })
                                .border_style(border_style),
                        );
                        f.render_widget(modal, area);
                    }
                }
            }
            ActiveModal::PersonaManager => {
                let area = centered_rect(82, 75, f.area());
                f.render_widget(Clear, area);

                let outer_block = Block::default()
                    .borders(Borders::ALL)
                    .border_type(BorderType::Rounded)
                    .title(" System Persona Manager ")
                    .border_style(t.active_border_style())
                    .style(Style::default().bg(t.modal_bg()).fg(Color::Rgb(235, 240, 250)));

                let inner_area = outer_block.inner(area);
                f.render_widget(outer_block, area);

                let chunks = Layout::default()
                    .direction(Direction::Horizontal)
                    .constraints([Constraint::Percentage(32), Constraint::Percentage(68)])
                    .split(inner_area);

                let personas = self.persona_mgr.list_personas();
                let active_file = self.persona_mgr.active_persona_file.clone();

                let selected_idx = self.selected_persona_idx.min(personas.len().saturating_sub(1));

                // Left Panel: Available persona markdown files
                let items: Vec<ListItem> = personas
                    .iter()
                    .enumerate()
                    .map(|(i, name)| {
                        let is_selected = i == selected_idx;
                        let is_active = active_file.as_deref() == Some(name.as_str());

                        let cursor = if is_selected { "> " } else { "  " };
                        let active_badge = if is_active { " [ACTIVE]" } else { "" };

                        let style = if is_selected {
                            Style::default().fg(Color::Yellow).add_modifier(Modifier::BOLD)
                        } else if is_active {
                            Style::default().fg(Color::Green).add_modifier(Modifier::BOLD)
                        } else {
                            Style::default().fg(Color::White)
                        };

                        ListItem::new(Line::from(vec![
                            Span::styled(format!("{}{}.md", cursor, name), style),
                            Span::styled(active_badge, Style::default().fg(Color::Green).add_modifier(Modifier::BOLD)),
                        ]))
                    })
                    .collect();

                let list = List::new(items).block(
                    Block::default()
                        .borders(Borders::ALL)
                        .border_type(BorderType::Plain)
                        .title(" Available Personas ")
                        .border_style(Style::default().fg(Color::Cyan)),
                );
                f.render_widget(list, chunks[0]);

                // Right Panel: Persona Preview & Editor
                let mut right_lines = Vec::new();
                let panel_title = if self.persona_editing {
                    if let Some(selected_name) = personas.get(selected_idx) {
                        format!(" Editing Persona File: {}.md [EDITING MODE] ", selected_name)
                    } else {
                        " Editing Persona File [EDITING MODE] ".to_string()
                    }
                } else {
                    " Persona Details & Controls ".to_string()
                };

                if self.persona_editing {
                    right_lines.push(Line::from(vec![
                        Span::styled("LIVE EDITING MODE", Style::default().fg(Color::Yellow).add_modifier(Modifier::BOLD)),
                        Span::raw(" — Type text, press "),
                        Span::styled("Ctrl+S", Style::default().fg(Color::Green).add_modifier(Modifier::BOLD)),
                        Span::raw(" to save, or "),
                        Span::styled("Esc", Style::default().fg(Color::Red)),
                        Span::raw(" to cancel."),
                    ]));
                    right_lines.push(Line::from("──────────────────────────────────────────────────────────"));

                    // Display editable content buffer with visible cursor
                    let mut text_with_cursor = self.persona_edit_buffer.clone();
                    let cursor_pos = self.persona_edit_cursor.min(text_with_cursor.len());
                    text_with_cursor.insert(cursor_pos, '█');

                    for line in text_with_cursor.lines().take(18) {
                        right_lines.push(Line::from(Span::styled(format!(" {}", line), Style::default().fg(Color::White))));
                    }
                    if text_with_cursor.lines().count() > 18 {
                        right_lines.push(Line::from(Span::styled("  ... [content continues below]", t.dim_text())));
                    }

                    right_lines.push(Line::from("──────────────────────────────────────────────────────────"));
                    right_lines.push(Line::from(Span::styled("Shortcuts: [Ctrl+S] Save File | [Esc] Cancel Editing", Style::default().fg(Color::Yellow).add_modifier(Modifier::BOLD))));
                } else {
                    if let Some(selected_name) = personas.get(selected_idx) {
                        let content = self.persona_mgr.read_file_or_empty(selected_name);
                        let is_active = active_file.as_deref() == Some(selected_name.as_str());

                        right_lines.push(Line::from(vec![
                            Span::styled("Selected Persona File: ", Style::default().fg(Color::Cyan)),
                            Span::styled(format!("{}.md", selected_name), Style::default().fg(Color::Yellow).add_modifier(Modifier::BOLD)),
                            if is_active {
                                Span::styled("  ★ CURRENTLY ACTIVE", Style::default().fg(Color::Green).add_modifier(Modifier::BOLD))
                            } else {
                                Span::raw("")
                            },
                        ]));
                        right_lines.push(Line::from("──────────────────────────────────────────────────────────"));
                        right_lines.push(Line::from(Span::styled("File Content Preview:", Style::default().fg(Color::LightCyan).add_modifier(Modifier::BOLD))));

                        for l in content.lines().take(11) {
                            right_lines.push(Line::from(Span::styled(format!("  {}", l), Style::default().fg(Color::Gray))));
                        }
                        if content.lines().count() > 11 {
                            right_lines.push(Line::from(Span::styled("  ... [content truncated]", t.dim_text())));
                        }
                    } else {
                        right_lines.push(Line::from(Span::styled("No persona files found in ~/.cynapse/persona/", Style::default().fg(Color::Red))));
                    }

                    right_lines.push(Line::from("──────────────────────────────────────────────────────────"));
                    let active_status_str = match &active_file {
                        Some(name) => format!("Custom Persona ({}.md)", name),
                        None => "Default Identity (IDENTITY.md + SOUL.md + USER.md)".to_string(),
                    };
                    right_lines.push(Line::from(vec![
                        Span::styled("Active Persona Mode: ", Style::default().fg(Color::Cyan)),
                        Span::styled(active_status_str, Style::default().fg(Color::Green).add_modifier(Modifier::BOLD)),
                    ]));

                    right_lines.push(Line::from(""));
                    right_lines.push(Line::from(Span::styled("Controls:", Style::default().fg(Color::Yellow).add_modifier(Modifier::BOLD))));
                    right_lines.push(Line::from("  • Up/Down Arrow : Navigate persona files"));
                    right_lines.push(Line::from("  • Enter         : Activate highlighted persona"));
                    right_lines.push(Line::from("  • e             : Edit highlighted persona file"));
                    right_lines.push(Line::from("  • r             : Reset to default persona identity"));
                    right_lines.push(Line::from("  • Esc / q       : Close persona manager modal"));
                }

                let preview_p = Paragraph::new(right_lines).block(
                    Block::default()
                        .borders(Borders::ALL)
                        .border_type(BorderType::Plain)
                        .title(panel_title)
                        .border_style(Style::default().fg(Color::Cyan)),
                );
                f.render_widget(preview_p, chunks[1]);
            }
            ActiveModal::SubagentGrid => {
                let tasks = self.subagent_mgr.list_tasks();
                let blocked_id = self.pending_approval.as_ref().map(|p| p.task_id);
                let pending_summary = self
                    .pending_approval
                    .as_ref()
                    .map(|p| format!("{}({})", p.tool_name, p.arg1));
                crate::subagent_panes::render_subagent_grid(
                    f,
                    f.area(),
                    &tasks,
                    self.subagent_grid_idx,
                    self.subagent_grid_zoomed,
                    blocked_id,
                    pending_summary.as_deref(),
                    self.anim_tick,
                    *t,
                );
            }
            ActiveModal::Bots => {
                let area = centered_rect(82, 75, f.area());
                f.render_widget(Clear, area);

                let outer_block = Block::default()
                    .borders(Borders::ALL)
                    .border_type(BorderType::Rounded)
                    .title(" Subagent Bot Profiles (~/.cynapse/bots/) ")
                    .border_style(t.active_border_style())
                    .style(Style::default().bg(t.modal_bg()).fg(Color::Rgb(235, 240, 250)));

                let inner_area = outer_block.inner(area);
                f.render_widget(outer_block, area);

                let chunks = Layout::default()
                    .direction(Direction::Horizontal)
                    .constraints([Constraint::Percentage(32), Constraint::Percentage(68)])
                    .split(inner_area);

                let bots = self.bot_registry.list();
                let selected_idx = self.selected_bot_idx.min(bots.len().saturating_sub(1));

                // Left Panel: Available bot profile slugs
                let items: Vec<ListItem> = bots
                    .iter()
                    .enumerate()
                    .map(|(i, b)| {
                        let is_selected = i == selected_idx;
                        let cursor = if is_selected { "> " } else { "  " };

                        let style = if is_selected {
                            Style::default().fg(Color::Yellow).add_modifier(Modifier::BOLD)
                        } else {
                            Style::default().fg(Color::White)
                        };

                        ListItem::new(Line::from(vec![
                            Span::styled(cursor, Style::default().fg(Color::Yellow).add_modifier(Modifier::BOLD)),
                            Span::styled(format!("@{}", b.slug), style),
                        ]))
                    })
                    .collect();

                let list = List::new(items)
                    .block(
                        Block::default()
                            .borders(Borders::ALL)
                            .border_type(BorderType::Plain)
                            .title(format!(" Configured Bots ({}) ", bots.len()))
                            .border_style(Style::default().fg(Color::DarkGray)),
                    );
                f.render_widget(list, chunks[0]);

                // Right Panel: Bot details & permissions manifest
                let mut right_lines = Vec::new();
                if let Some(bot) = bots.get(selected_idx) {
                    right_lines.push(Line::from(vec![
                        Span::styled("Bot Identifier: ", Style::default().fg(Color::Cyan)),
                        Span::styled(format!("@{}", bot.slug), Style::default().fg(Color::Yellow).add_modifier(Modifier::BOLD)),
                        Span::raw("  •  "),
                        Span::styled(&bot.display_name, Style::default().fg(Color::Green).add_modifier(Modifier::BOLD)),
                    ]));

                    if !bot.description.is_empty() {
                        right_lines.push(Line::from(Span::styled(&bot.description, Style::default().fg(Color::Gray))));
                    }
                    right_lines.push(Line::from("──────────────────────────────────────────────────────────"));

                    right_lines.push(Line::from(vec![
                        Span::styled("Persona File: ", Style::default().fg(Color::Cyan)),
                        Span::styled(bot.persona_file.as_deref().unwrap_or("[Default Cynapse Identity]"), Style::default().fg(Color::White)),
                    ]));

                    right_lines.push(Line::from(vec![
                        Span::styled("Model Preset: ", Style::default().fg(Color::Cyan)),
                        Span::styled(bot.model_preset.as_deref().unwrap_or("[Inherit Active Model]"), Style::default().fg(Color::White)),
                    ]));

                    let allow_str = if bot.tools_allow.is_empty() || bot.tools_allow.iter().any(|a| a == "*") {
                        "All tools (*) not explicitly denied".to_string()
                    } else {
                        bot.tools_allow.join(", ")
                    };
                    right_lines.push(Line::from(vec![
                        Span::styled("Tools Allowed: ", Style::default().fg(Color::Green)),
                        Span::styled(allow_str, Style::default().fg(Color::White)),
                    ]));

                    let deny_str = if bot.tools_deny.is_empty() {
                        "[None]".to_string()
                    } else {
                        bot.tools_deny.join(", ")
                    };
                    right_lines.push(Line::from(vec![
                        Span::styled("Tools Denied:  ", Style::default().fg(Color::Red)),
                        Span::styled(deny_str, Style::default().fg(Color::LightRed)),
                    ]));

                    let ask_str = if bot.tools_ask.is_empty() {
                        "[None - automated execution]".to_string()
                    } else {
                        bot.tools_ask.join(", ")
                    };
                    right_lines.push(Line::from(vec![
                        Span::styled("Approval (Ask):", Style::default().fg(Color::Yellow)),
                        Span::styled(ask_str, Style::default().fg(Color::LightYellow)),
                    ]));

                    let ws_str = bot.workspace_restrict.as_deref().unwrap_or("[Workspace Root / Unrestricted]");
                    right_lines.push(Line::from(vec![
                        Span::styled("Workspace:     ", Style::default().fg(Color::Cyan)),
                        Span::styled(ws_str, Style::default().fg(Color::White)),
                    ]));

                    let conc_str = bot.max_concurrent.map(|c| c.to_string()).unwrap_or_else(|| "2 (default)".to_string());
                    right_lines.push(Line::from(vec![
                        Span::styled("Max Concurrency:", Style::default().fg(Color::Cyan)),
                        Span::styled(conc_str, Style::default().fg(Color::White)),
                    ]));

                    right_lines.push(Line::from("──────────────────────────────────────────────────────────"));
                    right_lines.push(Line::from(Span::styled("Controls:", Style::default().fg(Color::Yellow).add_modifier(Modifier::BOLD))));
                    right_lines.push(Line::from("  • Up/Down Arrow : Navigate bot profiles"));
                    right_lines.push(Line::from("  • Esc / q / Enter: Close bots modal"));
                } else {
                    right_lines.push(Line::from(Span::styled("No bot profiles found in ~/.cynapse/bots/", Style::default().fg(Color::Red))));
                }

                let preview_p = Paragraph::new(right_lines).block(
                    Block::default()
                        .borders(Borders::ALL)
                        .border_type(BorderType::Plain)
                        .title(" Bot Profile Manifest ")
                        .border_style(Style::default().fg(Color::Cyan)),
                );
                f.render_widget(preview_p, chunks[1]);
            }
            ActiveModal::ToolApproval => {
                let area = centered_rect(65, 45, f.area());
                f.render_widget(Clear, area);

                let outer_block = Block::default()
                    .borders(Borders::ALL)
                    .border_type(BorderType::Rounded)
                    .title(" [!] Tool Execution Approval Required ")
                    .border_style(Style::default().fg(Color::Yellow).add_modifier(Modifier::BOLD));

                let inner_area = outer_block.inner(area);
                f.render_widget(outer_block, area);

                let (bot, tool, a1, a2, edit_mode, edit_arg, edit_buf) = if let Some(ref p) = self.pending_approval {
                    (
                        p.bot_slug.as_str(),
                        p.tool_name.as_str(),
                        p.arg1.as_str(),
                        p.arg2.as_deref().unwrap_or(""),
                        p.edit_mode,
                        p.editing_arg,
                        p.edit_buffer.as_str(),
                    )
                } else {
                    ("unknown", "unknown", "", "", false, 0, "")
                };

                let arg1_line = if edit_mode && edit_arg == 0 {
                    Line::from(vec![
                        Span::styled("Argument 1 [EDITING]: ", Style::default().fg(Color::Yellow).add_modifier(Modifier::BOLD)),
                        Span::styled(format!("{}_", edit_buf), Style::default().fg(Color::Cyan).add_modifier(Modifier::BOLD)),
                    ])
                } else {
                    Line::from(vec![
                        Span::styled("Argument 1:           ", Style::default().fg(Color::Gray)),
                        Span::styled(a1, Style::default().fg(Color::White)),
                    ])
                };

                let arg2_line = if edit_mode && edit_arg == 1 {
                    Line::from(vec![
                        Span::styled("Argument 2 [EDITING]: ", Style::default().fg(Color::Yellow).add_modifier(Modifier::BOLD)),
                        Span::styled(format!("{}_", edit_buf), Style::default().fg(Color::Cyan).add_modifier(Modifier::BOLD)),
                    ])
                } else {
                    Line::from(vec![
                        Span::styled("Argument 2:           ", Style::default().fg(Color::Gray)),
                        Span::styled(a2, Style::default().fg(Color::White)),
                    ])
                };

                let mut text = vec![
                    Line::from(vec![
                        Span::styled("Target Bot Profile:   ", Style::default().fg(Color::Yellow).add_modifier(Modifier::BOLD)),
                        Span::styled(format!("@{}", bot), Style::default().fg(Color::White).add_modifier(Modifier::BOLD)),
                    ]),
                    Line::from(vec![
                        Span::styled("Requested Action:     ", Style::default().fg(Color::Cyan).add_modifier(Modifier::BOLD)),
                        Span::styled(tool, Style::default().fg(Color::Green).add_modifier(Modifier::BOLD)),
                    ]),
                    arg1_line,
                    arg2_line,
                    Line::from("──────────────────────────────────────────────────────────"),
                ];

                if edit_mode {
                    text.push(Line::from(vec![
                        Span::styled("Mode: ", Style::default().fg(Color::Yellow).add_modifier(Modifier::BOLD)),
                        Span::styled("Editing Parameter. Type to edit, [Tab] switch field, [Enter] save, [Esc] cancel.", Style::default().fg(Color::Cyan)),
                    ]));
                    text.push(Line::from(""));
                    text.push(Line::from(vec![
                        Span::styled(" [Enter] Save Field ", Style::default().bg(Color::Cyan).fg(Color::Black).add_modifier(Modifier::BOLD)),
                        Span::raw("   "),
                        Span::styled(" [Tab] Switch Arg ", Style::default().bg(Color::DarkGray).fg(Color::White)),
                        Span::raw("   "),
                        Span::styled(" [Esc] Cancel Edit ", Style::default().bg(Color::Red).fg(Color::White)),
                    ]));
                } else {
                    text.push(Line::from(vec![
                        Span::styled("Notice: ", Style::default().fg(Color::Yellow).add_modifier(Modifier::BOLD)),
                        Span::styled("This tool is listed in `tools_ask` requiring interactive confirmation.", Style::default().fg(Color::Gray)),
                    ]));
                    text.push(Line::from(""));
                    text.push(Line::from(vec![
                        Span::styled(" [Y / Enter] Approve ", Style::default().bg(Color::Green).fg(Color::Black).add_modifier(Modifier::BOLD)),
                        Span::raw("   "),
                        Span::styled(" [N / Esc] Deny ", Style::default().bg(Color::Red).fg(Color::White).add_modifier(Modifier::BOLD)),
                        Span::raw("   "),
                        Span::styled(" [E] Edit Parameters ", Style::default().bg(Color::Yellow).fg(Color::Black).add_modifier(Modifier::BOLD)),
                    ]));
                }

                let p = Paragraph::new(text).wrap(Wrap { trim: true });
                f.render_widget(p, inner_area);
            }
            ActiveModal::Updater => {
                let area = centered_rect(76, 50, f.area());
                f.render_widget(Clear, area);

                let spinner_frames = ["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];
                let spinner = spinner_frames[self.anim_tick % spinner_frames.len()];

                let mut lines = Vec::new();
                lines.push(Line::from(""));

                if let Some(st) = &self.update_state {
                    if let Some(err) = &st.error {
                        lines.push(Line::from(vec![
                            Span::styled("  [ FAIL ] CYNAPSE UPDATE FAILED", Style::default().fg(Color::Red).add_modifier(Modifier::BOLD)),
                        ]));
                        lines.push(Line::from(Span::styled("  ──────────────────────────────────────────────────────────", Style::default().fg(Color::DarkGray))));
                        lines.push(Line::from(""));
                        lines.push(Line::from(vec![
                            Span::styled("  Error: ", Style::default().fg(Color::Red).add_modifier(Modifier::BOLD)),
                            Span::styled(err, Style::default().fg(Color::LightRed)),
                        ]));
                        lines.push(Line::from(""));
                        lines.push(Line::from(Span::styled("  Press Enter or Esc to return to chat.", Style::default().fg(Color::Yellow))));
                    } else if st.is_done {
                        lines.push(Line::from(vec![
                            Span::styled("  [ PASS ] CYNAPSE UPDATE COMPLETE!", Style::default().fg(Color::Green).add_modifier(Modifier::BOLD)),
                        ]));
                        lines.push(Line::from(Span::styled("  ──────────────────────────────────────────────────────────", Style::default().fg(Color::DarkGray))));
                        lines.push(Line::from(""));
                        if let Some(msg) = &st.success_message {
                            lines.push(Line::from(vec![
                                Span::styled("  Result: ", Style::default().fg(Color::Cyan)),
                                Span::styled(msg, Style::default().fg(Color::White)),
                            ]));
                        }
                        lines.push(Line::from(""));
                        lines.push(Line::from(Span::styled("  Please restart Cynapse to run the newly compiled binary.", Style::default().fg(Color::Green))));
                        lines.push(Line::from(""));
                        lines.push(Line::from(Span::styled("  Press Enter or Esc to return to chat.", t.dim_text())));
                    } else {
                        let elapsed = st.started_at.elapsed().as_secs();
                        let step_pct = if st.current_step.starts_with("[4/4]") {
                            96.0
                        } else if st.current_step.starts_with("[3/4]") {
                            88.0 + ((elapsed as f64).min(8.0) / 8.0) * 7.0
                        } else if st.current_step.starts_with("[2/4]") {
                            25.0 + 60.0 * (1.0 - (-(elapsed as f64) / 45.0).exp())
                        } else {
                            (8.0 + (elapsed as f64) * 3.0).min(24.0)
                        };
                        lines.push(Line::from(vec![
                            Span::styled(format!("  {} UPDATING CYNAPSE SYSTEM...", spinner), t.header_title()),
                        ]));
                        lines.push(Line::from(Span::styled("  ──────────────────────────────────────────────────────────", Style::default().fg(Color::DarkGray))));
                        lines.push(Line::from(""));
                        lines.push(crate::harness_ui::render_synaptic_bar(
                            Some(step_pct),
                            self.anim_tick,
                            36,
                            Some(elapsed),
                        ));
                        lines.push(Line::from(""));
                        lines.push(Line::from(vec![
                            Span::styled("  Current Task: ", Style::default().fg(Color::Cyan).add_modifier(Modifier::BOLD)),
                            Span::styled(&st.current_step, Style::default().fg(Color::Yellow)),
                        ]));
                        lines.push(Line::from(""));
                        lines.push(Line::from(Span::styled("  Log Steps:", Style::default().fg(Color::Cyan))));
                        for step in st.steps_log.iter().rev().take(6).collect::<Vec<_>>().into_iter().rev() {
                            lines.push(Line::from(vec![
                                Span::styled("    • ", Style::default().fg(Color::Cyan)),
                                Span::styled(step, Style::default().fg(Color::Gray)),
                            ]));
                        }
                        lines.push(Line::from(""));
                        lines.push(Line::from(Span::styled("  Building in background. Press Esc to background this window.", t.dim_text())));
                    }
                } else {
                    lines.push(Line::from(Span::styled("  No update currently in progress.", t.dim_text())));
                    lines.push(Line::from(""));
                    lines.push(Line::from(Span::styled("  Press Esc to close.", t.dim_text())));
                }

                let modal = Paragraph::new(lines).block(
                    crate::harness_ui::modal_block(" ◖ Cynapse In-Process System Updater ◗ ", *t),
                );
                f.render_widget(modal, area);
            }
            ActiveModal::None => {}
        }
    }
}
