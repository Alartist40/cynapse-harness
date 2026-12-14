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

/// Unified Cynapse Synaptic Progress Bar combining:
/// - #4 Neural Pulse Wave (`[▓▓▓▓▓░▒▓█▓▒░···]`) for determinate byte/step progress (`Some(pct)`)
/// - #1 Synaptic Impulse (`[━━━━◐ · • · ]`) for step-by-step / indeterminate waits (`None`)
pub fn render_synaptic_bar(
    pct: Option<f64>,
    tick: usize,
    width: usize,
    elapsed_secs: Option<u64>,
) -> Line<'static> {
    let w = width.clamp(12, 48);
    let mut spans = vec![Span::styled("[", Style::default().fg(Color::DarkGray))];

    match pct {
        Some(p) => {
            let clamped = p.clamp(0.0, 100.0);
            let filled = ((clamped / 100.0) * w as f64).round() as usize;
            let wave = ['░', '▒', '▓', '█', '▓', '▒', '░'];
            let pulse_pos = (tick / 2) % w.max(1);
            let mut left = String::new();
            let mut right = String::new();
            for i in 0..w {
                if i < filled {
                    let dist = i.abs_diff(pulse_pos);
                    if dist < wave.len() {
                        left.push(wave[dist]);
                    } else {
                        left.push('▓');
                    }
                } else {
                    right.push('·');
                }
            }
            spans.push(Span::styled(left, Style::default().fg(Color::Cyan).add_modifier(Modifier::BOLD)));
            spans.push(Span::styled(right, Style::default().fg(Color::DarkGray)));
            spans.push(Span::styled(format!("] {:>3.0}%", clamped), Style::default().fg(Color::LightCyan)));
        }
        None => {
            let soma = ['◐', '◓', '◑', '◒'];
            let pos = (tick / 2) % w.max(1);
            let mut lit = String::new();
            let mut unlit = String::new();
            for i in 0..w {
                if i < pos {
                    lit.push('━');
                } else if i > pos {
                    unlit.push(if i % 3 == 0 { '•' } else { '·' });
                }
            }
            spans.push(Span::styled(lit, Style::default().fg(Color::Cyan)));
            spans.push(Span::styled(
                soma[tick % soma.len()].to_string(),
                Style::default().fg(Color::Yellow).add_modifier(Modifier::BOLD),
            ));
            spans.push(Span::styled(unlit, Style::default().fg(Color::DarkGray)));
            spans.push(Span::styled("]", Style::default().fg(Color::DarkGray)));
        }
    }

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
    }
}
