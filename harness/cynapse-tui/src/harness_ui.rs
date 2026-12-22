//! Modular harness UI components: Tool Pills, /todo Strip, Context Drawer, & Fuzzy @ Picker.

use crate::theme::AppTheme;
use ratatui::{
    layout::Rect,
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, BorderType, Borders, Clear, Paragraph, Wrap},
    Frame,
};
use std::path::Path;

/// Fast bounded workspace file discovery for `@` fuzzy picker (skips target/.git/llama.cpp).
pub fn fuzzy_file_matches(query: &str, max_items: usize) -> Vec<String> {
    let q = query.to_lowercase();
    let mut out = Vec::new();
    fn walk(dir: &Path, q: &str, out: &mut Vec<String>, depth: usize) {
        if depth > 4 || out.len() >= 120 {
            return;
        }
        let Ok(rd) = std::fs::read_dir(dir) else { return; };
        for entry in rd.flatten() {
            let p = entry.path();
            let name = p.file_name().and_then(|s| s.to_str()).unwrap_or("");
            if name.starts_with('.') || matches!(name, "target" | "node_modules" | "llama.cpp" | "models") {
                continue;
            }
            if p.is_dir() {
                walk(&p, q, out, depth + 1);
            } else {
                let s = p.to_string_lossy().trim_start_matches("./").to_string();
                if q.is_empty() || s.to_lowercase().contains(q) {
                    out.push(s);
                }
            }
        }
    }
    walk(Path::new("."), &q, &mut out, 0);
    out.sort_by_key(|s| (s.len(), s.clone()));
    out.truncate(max_items);
    out
}

/// Collapse verbose tool result blocks into a 1-line status pill unless `expanded` (`Ctrl+O`).
pub fn format_tool_summary(content: &str, expanded: bool) -> String {
    if expanded || (!content.contains("Exit Status:") && !content.contains("Tool `") && content.lines().count() <= 4) {
        return content.to_string();
    }
    let lines = content.lines().count();
    let first = content.lines().next().unwrap_or("").chars().take(72).collect::<String>();
    let ok = !content.contains("Exit Status: exit status: 1") && !content.contains("Error") && !content.contains("failed");
    let badge = if ok { "✓" } else { "✗" };
    format!("[{} {} ({} lines) — Ctrl+O to expand]", badge, first, lines)
}

/// Render pinned `/todo` checklist strip above input bar.
pub fn render_todo_strip(f: &mut Frame, area: Rect, todos: &[(bool, String)], t: AppTheme) {
    let mut items = Vec::new();
    for (idx, (done, text)) in todos.iter().take(3).enumerate() {
        let mark = if *done { "[✓]" } else { "[●]" };
        let style = if *done {
            Style::default().fg(Color::Green)
        } else {
            Style::default().fg(Color::Yellow).add_modifier(Modifier::BOLD)
        };
        items.push(Line::from(vec![
            Span::styled(format!(" {} {}. ", mark, idx + 1), style),
            Span::styled(text.chars().take(70).collect::<String>(), t.user_text()),
        ]));
    }
    let block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Plain)
        .title(" /todo Plan ")
        .border_style(Style::default().fg(Color::Cyan))
        .style(Style::default().bg(t.card_bg()));
    f.render_widget(Paragraph::new(items).block(block), area);
}

/// Render side-by-side Context & Tool Drawer (`Ctrl+D`).
pub fn render_context_drawer(
    f: &mut Frame,
    area: Rect,
    git_status: &[String],
    last_tool: &str,
    queue_len: usize,
    t: AppTheme,
) {
    let mut lines = vec![
        Line::from(Span::styled(" MODIFIED FILES (git)", Style::default().fg(Color::Cyan).add_modifier(Modifier::BOLD))),
    ];
    if git_status.is_empty() {
        lines.push(Line::from(Span::styled("  (clean workspace)", t.dim_text())));
    } else {
        for g in git_status.iter().take(6) {
            lines.push(Line::from(Span::styled(format!("  {}", g), Style::default().fg(Color::Yellow))));
        }
    }
    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(
        format!(" QUEUE (/queue): {} pending", queue_len),
        Style::default().fg(Color::Magenta).add_modifier(Modifier::BOLD),
    )));
    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(" LATEST TOOL OUTPUT", Style::default().fg(Color::Green).add_modifier(Modifier::BOLD))));
    for l in last_tool.lines().take(10) {
        lines.push(Line::from(Span::styled(format!("  {}", l.chars().take(30).collect::<String>()), t.user_text())));
    }
    let block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .title(" Context Drawer [Ctrl+D] ")
        .border_style(Style::default().fg(Color::Cyan))
        .style(Style::default().bg(t.card_bg()));
    f.render_widget(Paragraph::new(lines).wrap(Wrap { trim: true }).block(block), area);
}

/// Render `@` fuzzy file picker popup directly above the prompt input box.
pub fn render_at_picker(f: &mut Frame, input_area: Rect, matches: &[String], selected: usize, t: AppTheme) {
    if matches.is_empty() || input_area.y < 8 {
        return;
    }
    let h = (matches.len() as u16 + 2).min(9);
    let w = input_area.width.min(64);
    let area = Rect::new(input_area.x + 1, input_area.y.saturating_sub(h), w, h);
    f.render_widget(Clear, area);
    let lines: Vec<Line> = matches
        .iter()
        .enumerate()
        .map(|(i, m)| {
            let style = if i == selected {
                Style::default().bg(Color::Blue).fg(Color::White).add_modifier(Modifier::BOLD)
            } else {
                t.user_text()
            };
            Line::from(Span::styled(format!(" @{}", m), style))
        })
        .collect();
    let block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .title(" Files (@ fuzzy — Tab/Enter) ")
        .border_style(Style::default().fg(Color::LightCyan))
        .style(Style::default().bg(t.card_bg()));
    f.render_widget(Paragraph::new(lines).block(block), area);
}

/// 6-bar Braille equalizer synced to generation ticks.
pub fn neural_equalizer(tick: usize, active: bool) -> &'static str {
    if !active {
        return "⣀⣀⣀⣀⣀⣀";
    }
    const FRAMES: &[&str] = &["⣀⣤⣶⣿⣶⣤", "⣤⣶⣿⣶⣤⣀", "⣶⣿⣶⣤⣀⣤", "⣿⣶⣤⣀⣤⣶", "⣶⣤⣀⣤⣶⣿", "⣤⣀⣤⣶⣿⣶"];
    FRAMES[(tick / 2) % FRAMES.len()]
}

/// Pulses viewport border accent while generating.
pub fn animated_border_color(tick: usize, active: bool, base: Color) -> Color {
    if !active {
        return base;
    }
    const PULSE: &[Color] = &[Color::Cyan, Color::LightCyan, Color::Blue, Color::LightCyan];
    PULSE[(tick / 4) % PULSE.len()]
}

/// Blinking block cursor for live token streaming.
pub fn streaming_cursor(tick: usize) -> &'static str {
    if (tick / 6).is_multiple_of(2) { "▌" } else { " " }
}

/// Context-window KV fuel gauge (`[████░░░░] 35%`, Cyan -> Yellow -> Red).
pub fn kv_fuel_gauge(total_chars: usize, ctx_limit: usize) -> (String, Color) {
    let est_tokens = (total_chars / 4) + 350;
    let pct = ((est_tokens as f64 / ctx_limit.max(1) as f64) * 100.0).min(100.0) as usize;
    let filled = ((pct * 8) / 100).min(8);
    let bar = format!("[{}{}] {}%", "█".repeat(filled), "░".repeat(8 - filled), pct);
    let color = if pct >= 90 { Color::Red } else if pct >= 75 { Color::Yellow } else { Color::Cyan };
    (bar, color)
}

/// Top-right auto-dismissing toast notification pill.
pub fn render_toast(f: &mut Frame, area: Rect, msg: &str, t: AppTheme) {
    let w = (msg.chars().count() as u16 + 6).min(area.width.saturating_sub(2)).max(20);
    let x = area.x + area.width.saturating_sub(w + 1);
    let toast_area = Rect::new(x, area.y + 3, w, 3);
    f.render_widget(Clear, toast_area);
    let block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(Color::Green))
        .style(Style::default().bg(t.card_bg()));
    let p = Paragraph::new(Line::from(Span::styled(format!(" ✓ {} ", msg), Style::default().fg(Color::LightGreen).add_modifier(Modifier::BOLD)))).block(block);
    f.render_widget(p, toast_area);
}

/// Unified Cynapse #4 Neural Pulse Wave Progress Bar (`[▓▓▓▓▓░▒▓█▓▒░···]`).
/// Determinate `Some(pct)` fills 0..100%; `None` smoothly advances along an asymptotic curve using `elapsed_secs`.
pub fn render_synaptic_bar(
    pct: Option<f64>,
    tick: usize,
    width: usize,
    elapsed_secs: Option<u64>,
) -> Line<'static> {
    let w = width.clamp(12, 48);
    let clamped = match pct {
        Some(p) => p.clamp(0.0, 100.0),
        None => {
            let secs = elapsed_secs.unwrap_or(1) as f64;
            (95.0 * (1.0 - (-secs / 35.0).exp())).clamp(5.0, 95.0)
        }
    };
    let filled = ((clamped / 100.0) * w as f64).round() as usize;
    let wave = ['░', '▒', '▓', '█', '▓', '▒', '░'];
    let pulse_pos = (tick / 2) % filled.max(1);
    let mut left = String::with_capacity(filled * 3);
    let mut right = String::with_capacity(w.saturating_sub(filled) * 3);
    for i in 0..w {
        if i < filled {
            let dist = i.abs_diff(pulse_pos);
            left.push(if dist < wave.len() { wave[dist] } else { '▓' });
        } else {
            right.push('·');
        }
    }

    let mut spans = vec![
        Span::styled("[", Style::default().fg(Color::DarkGray)),
        Span::styled(left, Style::default().fg(Color::Cyan).add_modifier(Modifier::BOLD)),
        Span::styled(right, Style::default().fg(Color::DarkGray)),
        Span::styled(format!("] {:>3.0}%", clamped), Style::default().fg(Color::LightCyan)),
    ];

    if let Some(secs) = elapsed_secs {
        spans.push(Span::styled(
            format!(" · {:02}:{:02}", secs / 60, secs % 60),
            Style::default().fg(Color::DarkGray),
        ));
    }
    Line::from(spans)
}

/// Live Synapse Fire indicator synced to token generation speed (`t/s`).
pub fn synaptic_throughput_spark(tps: f64, tick: usize, active: bool) -> &'static str {
    if !active {
        return "·";
    }
    let period = if tps >= 30.0 { 1 } else if tps >= 12.0 { 2 } else { 4 };
    const NODES: &[&str] = &["·", "✦", "◈", "✦"];
    NODES[(tick / period) % NODES.len()]
}

/// Render A2UI JSON (`quiz`, `checklist`, `table`) as clean TUI card lines in chat.
pub fn render_a2ui_card_lines(content: &str) -> Option<Vec<Line<'static>>> {
    let trimmed = content.trim();
    if !trimmed.starts_with('{') || !trimmed.ends_with('}') {
        return None;
    }
    let val: serde_json::Value = serde_json::from_str(trimmed).ok()?;
    let typ = val.get("type").and_then(|v| v.as_str())?;
    let mut lines = Vec::new();
    match typ {
        "quiz" => {
            let q = val.get("question").and_then(|v| v.as_str()).unwrap_or("Quiz");
            lines.push(Line::from(Span::styled(
                format!("╭─ ◈ A2UI QUIZ: {} ", q),
                Style::default().fg(Color::LightCyan).add_modifier(Modifier::BOLD),
            )));
            if let Some(opts) = val.get("options").and_then(|v| v.as_array()) {
                let correct = val.get("correctIndex").and_then(|v| v.as_u64()).unwrap_or(u64::MAX) as usize;
                for (i, opt) in opts.iter().enumerate() {
                    let label = opt.as_str().unwrap_or("");
                    let mark = if i == correct { "✓" } else { "○" };
                    let color = if i == correct { Color::Green } else { Color::White };
                    lines.push(Line::from(Span::styled(
                        format!("│  [{}] {}. {}", mark, (b'A' + i as u8) as char, label),
                        Style::default().fg(color),
                    )));
                }
            }
            if let Some(exp) = val.get("explanation").and_then(|v| v.as_str()) {
                lines.push(Line::from(Span::styled(format!("╰─ {}", exp), Style::default().fg(Color::DarkGray))));
            }
            Some(lines)
        }
        "checklist" => {
            let title = val.get("title").and_then(|v| v.as_str()).unwrap_or("Checklist");
            lines.push(Line::from(Span::styled(
                format!("╭─ ◈ A2UI CHECKLIST: {} ", title),
                Style::default().fg(Color::LightCyan).add_modifier(Modifier::BOLD),
            )));
            if let Some(items) = val.get("items").and_then(|v| v.as_array()) {
                for item in items {
                    let text = item.get("text").and_then(|v| v.as_str()).or_else(|| item.as_str()).unwrap_or("");
                    let done = item.get("done").and_then(|v| v.as_bool()).unwrap_or(false);
                    lines.push(Line::from(Span::styled(
                        format!("│  [{}] {}", if done { "✓" } else { " " }, text),
                        Style::default().fg(if done { Color::Green } else { Color::White }),
                    )));
                }
            }
            lines.push(Line::from(Span::styled("╰────────────────────────", Style::default().fg(Color::DarkGray))));
            Some(lines)
        }
        "table" => {
            let title = val.get("title").and_then(|v| v.as_str()).unwrap_or("Table");
            lines.push(Line::from(Span::styled(
                format!("╭─ ◈ A2UI TABLE: {} ", title),
                Style::default().fg(Color::LightCyan).add_modifier(Modifier::BOLD),
            )));
            if let Some(rows) = val.get("rows").and_then(|v| v.as_array()) {
                for row in rows.iter().take(12) {
                    if let Some(cols) = row.as_array() {
                        let joined: Vec<String> = cols.iter().map(|c| c.as_str().unwrap_or(&c.to_string()).to_string()).collect();
                        lines.push(Line::from(Span::styled(
                            format!("│  {}", joined.join(" │ ")),
                            Style::default().fg(Color::White),
                        )));
                    }
                }
            }
            lines.push(Line::from(Span::styled("╰────────────────────────", Style::default().fg(Color::DarkGray))));
            Some(lines)
        }
        _ => None,
    }
}

/// 12-char block throughput sparkline (`▁▂▃▄▅▆▇█`) from recent tok/s samples (empty when idle).
pub fn tps_sparkline(history: &std::collections::VecDeque<f64>) -> String {
    if history.is_empty() {
        return String::new();
    }
    const BARS: &[char] = &['▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'];
    let max_tps = history.iter().copied().fold(1.0_f64, f64::max);
    let mut s = String::with_capacity(12 * 3);
    for &v in history.iter().rev().take(12).collect::<Vec<_>>().into_iter().rev() {
        let idx = ((v / max_tps) * (BARS.len() - 1) as f64).round() as usize;
        s.push(BARS[idx.min(BARS.len() - 1)]);
    }
    while s.chars().count() < 12 {
        s.insert(0, '▁');
    }
    s
}

/// Render a subtle right-border scroll thumb track in the chat viewport.
pub fn render_viewport_scrollbar(f: &mut Frame, area: Rect, scroll: u16, max_scroll: u16, t: AppTheme) {
    if area.height < 4 || max_scroll == 0 {
        return;
    }
    let track_h = area.height.saturating_sub(2);
    let thumb_y = area.y + 1 + ((scroll.min(max_scroll) as u32 * track_h.saturating_sub(1) as u32) / max_scroll.max(1) as u32) as u16;
    let x = area.x + area.width.saturating_sub(1);
    for row in 0..track_h {
        let y = area.y + 1 + row;
        let sym = if y == thumb_y { "█" } else { "│" };
        let style = if y == thumb_y { t.active_border_style() } else { t.dim_text() };
        f.render_widget(Paragraph::new(Span::styled(sym, style)), Rect::new(x, y, 1, 1));
    }
}

/// Copy the latest fenced code block (or last assistant message) to Wayland/X11 clipboard.
pub fn copy_to_clipboard(text: &str) -> bool {
    use std::io::Write;
    use std::process::{Command, Stdio};
    for (bin, args) in [("wl-copy", &[][..]), ("xclip", &["-selection", "clipboard"][..]), ("xsel", &["--clipboard", "--input"][..])] {
        if let Ok(mut child) = Command::new(bin).args(args).stdin(Stdio::piped()).spawn() {
            if let Some(mut stdin) = child.stdin.take() {
                let _ = stdin.write_all(text.as_bytes());
            }
            if child.wait().map(|s| s.success()).unwrap_or(false) {
                return true;
            }
        }
    }
    false
}

/// Extract the latest fenced code block from assistant text, or fall back to full text.
pub fn extract_latest_code_block(text: &str) -> String {
    if let Some(end) = text.rfind("```") {
        let prefix = &text[..end];
        if let Some(start) = prefix.rfind("```") {
            let inner = &prefix[start + 3..];
            if let Some(nl) = inner.find('\n') {
                return inner[nl + 1..].trim_end().to_string();
            }
            return inner.trim().to_string();
        }
    }
    text.trim().to_string()
}

/// Highlight `[cite: ...]` badges in bright cyan/amber pills inside assistant lines.
pub fn highlight_citation_line(raw: &str, base_style: Style) -> Line<'static> {
    if !raw.contains("[cite:") {
        return Line::from(Span::styled(raw.to_string(), base_style));
    }
    let mut spans = Vec::new();
    let mut rest = raw;
    while let Some(start) = rest.find("[cite:") {
        if start > 0 {
            spans.push(Span::styled(rest[..start].to_string(), base_style));
        }
        if let Some(rel_end) = rest[start..].find(']') {
            let end = start + rel_end + 1;
            spans.push(Span::styled(
                rest[start..end].to_string(),
                Style::default().fg(Color::Black).bg(Color::LightCyan).add_modifier(Modifier::BOLD),
            ));
            rest = &rest[end..];
        } else {
            break;
        }
    }
    if !rest.is_empty() {
        spans.push(Span::styled(rest.to_string(), base_style));
    }
    Line::from(spans)
}

/// Shared high-contrast rounded modal block with solid `modal_bg` (prevents transparent bleed).
pub fn modal_block(title: impl Into<String>, t: AppTheme) -> Block<'static> {
    Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .title(title.into())
        .border_style(t.active_border_style())
        .style(Style::default().bg(t.modal_bg()).fg(Color::Rgb(235, 240, 250)))
}

/// UTF-8 safe truncation by character count (never panics on multi-byte boundaries).
pub fn truncate_chars(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars {
        return s.to_string();
    }
    let keep = max_chars.saturating_sub(3);
    format!("{}...", s.chars().take(keep).collect::<String>())
}

/// Format byte sizes cleanly (`B`, `KB`, `MB`, `GB`).
pub fn fmt_bytes(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;
    let b = bytes as f64;
    if b >= GB {
        format!("{:.1} GB", b / GB)
    } else if b >= MB {
        format!("{:.1} MB", b / MB)
    } else if b >= KB {
        format!("{:.0} KB", b / KB)
    } else {
        format!("{} B", bytes)
    }
}

/// 3-dot color swatch preview (`● ● ●`) representing a theme's primary, secondary, and surface hues.
pub fn theme_swatch_spans(theme: AppTheme) -> Vec<Span<'static>> {
    let fg1 = theme.active_border_style().fg.unwrap_or(Color::Cyan);
    let fg2 = theme.header_title().fg.unwrap_or(Color::Yellow);
    let fg3 = theme.dim_text().fg.unwrap_or(Color::Gray);
    vec![
        Span::styled("●", Style::default().fg(fg1)),
        Span::styled("●", Style::default().fg(fg2)),
        Span::styled("● ", Style::default().fg(fg3)),
    ]
}

/// Status bar context-window meter (`Ctx: 2.1k/8k`) with green/yellow/red thresholds.
pub fn context_meter_span(used_tokens: usize, max_tokens: usize) -> Span<'static> {
    let cap = max_tokens.max(1);
    let pct = (used_tokens as f64 / cap as f64) * 100.0;
    let color = if pct >= 85.0 {
        Color::Red
    } else if pct >= 60.0 {
        Color::Yellow
    } else {
        Color::Green
    };
    let fmt_k = |n: usize| {
        if n >= 1000 {
            format!("{:.1}k", n as f64 / 1000.0)
        } else {
            format!("{}", n)
        }
    };
    Span::styled(
        format!("Ctx: {}/{}", fmt_k(used_tokens), fmt_k(cap)),
        Style::default().fg(color),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_tool_summary_collapses_verbose_output() {
        let raw = "Exit Status: exit status: 0\nline1\nline2\nline3\nline4\nline5";
        let collapsed = format_tool_summary(raw, false);
        assert!(collapsed.starts_with("[✓ Exit Status:"));
        assert_eq!(format_tool_summary(raw, true), raw);
    }

    #[test]
    fn test_synaptic_bar_and_a2ui_card() {
        let det = render_synaptic_bar(Some(50.0), 4, 20, Some(65));
        assert!(det.to_string().contains("50%"));
        assert!(det.to_string().contains("01:05"));
        let ind = render_synaptic_bar(None, 2, 16, Some(12));
        assert!(ind.to_string().contains("00:12"));
        let quiz = r#"{"type":"quiz","question":"2+2?","options":["3","4"],"correctIndex":1,"explanation":"Basic math"}"#;
        let card = render_a2ui_card_lines(quiz).unwrap();
        assert!(card[0].to_string().contains("A2UI QUIZ"));
        let spark = tps_sparkline(&std::collections::VecDeque::from([10.0, 20.0, 40.0]));
        assert_eq!(spark.chars().count(), 12);
        assert_eq!(extract_latest_code_block("hi\n```rust\nfn main() {}\n```"), "fn main() {}");
        let cited = highlight_citation_line("Boil 3m [cite: FM 21-76].", Style::default());
        assert!(cited.spans.len() >= 3);
        assert_eq!(truncate_chars("abcdef", 5), "ab...");
        assert_eq!(truncate_chars("日本語テスト", 4), "日...");
        assert_eq!(fmt_bytes(2048), "2 KB");
        assert_eq!(fmt_bytes(5 * 1024 * 1024), "5.0 MB");
        assert_eq!(theme_swatch_spans(AppTheme::Cyberpunk).len(), 3);
        assert!(context_meter_span(2100, 8192).content.contains("Ctx: 2.1k/8.2k"));
    }
}
