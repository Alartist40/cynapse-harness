//! Herdr-inspired multi-pane Subagent Grid view for Cynapse TUI.
//!
//! Renders active/completed subagent tasks in a clean full-screen `1x1`, `1x2`, or `2x2`
//! tiled grid with status-colored borders (`● WORKING`, `▲ BLOCKED`, `✓ DONE`, `✗ FAILED`)
//! and direct keyboard controls (focus, zoom, approve/deny, cancel).

use ratatui::{
    layout::{Constraint, Direction, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, BorderType, Borders, Clear, Paragraph, Wrap},
    Frame,
};

use cynapse_core::subagent::{SubagentStatus, SubagentTask};
use crate::theme::AppTheme;

/// Computes tiled pane rectangles (`1x1`, `1x2`, or `2x2`) for up to 4 visible subagent panes.
pub fn compute_grid_rects(area: Rect, visible_count: usize) -> Vec<Rect> {
    match visible_count {
        0 | 1 => vec![area],
        2 => Layout::default()
            .direction(Direction::Horizontal)
            .constraints([Constraint::Percentage(50), Constraint::Percentage(50)])
            .split(area)
            .to_vec(),
        _ => {
            let rows = Layout::default()
                .direction(Direction::Vertical)
                .constraints([Constraint::Percentage(50), Constraint::Percentage(50)])
                .split(area);
            let top = Layout::default()
                .direction(Direction::Horizontal)
                .constraints([Constraint::Percentage(50), Constraint::Percentage(50)])
                .split(rows[0]);
            let bot = Layout::default()
                .direction(Direction::Horizontal)
                .constraints([Constraint::Percentage(50), Constraint::Percentage(50)])
                .split(rows[1]);
            let mut out = vec![top[0], top[1], bot[0], bot[1]];
            out.truncate(visible_count.min(4));
            out
        }
    }
}

fn status_badge_and_color(status: &SubagentStatus, is_blocked: bool) -> (&'static str, Color) {
    if is_blocked {
        return ("▲ BLOCKED", Color::Yellow);
    }
    match status {
        SubagentStatus::Running => ("● WORKING", Color::Green),
        SubagentStatus::Pending => ("○ QUEUED", Color::DarkGray),
        SubagentStatus::Done => ("✓ DONE", Color::Cyan),
        SubagentStatus::Failed(_) => ("✗ FAILED", Color::Red),
        SubagentStatus::Cancelled => ("◌ CANCELLED", Color::DarkGray),
    }
}

/// Renders the full-screen multi-pane Subagent Grid modal with live Herdr heartbeat.
#[allow(clippy::too_many_arguments)]
pub fn render_subagent_grid(
    f: &mut Frame,
    area: Rect,
    tasks: &[SubagentTask],
    selected_idx: usize,
    zoomed: bool,
    blocked_task_id: Option<usize>,
    pending_summary: Option<&str>,
    anim_tick: usize,
    t: AppTheme,
) {
    f.render_widget(Clear, area);

    let shell = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(2), Constraint::Min(6), Constraint::Length(2)])
        .split(area);

    let running = tasks.iter().filter(|x| x.status == SubagentStatus::Running).count();
    let header = Paragraph::new(Line::from(vec![
        Span::styled(" ◈ SUBAGENT GRID ", t.active_border_style().add_modifier(Modifier::BOLD)),
        Span::styled(format!("│ {} total · {} active ", tasks.len(), running), t.dim_text()),
        if zoomed {
            Span::styled("│ [ZOOMED] ", Style::default().fg(Color::Yellow).add_modifier(Modifier::BOLD))
        } else {
            Span::styled("│ [TILED] ", t.dim_text())
        },
    ]));
    f.render_widget(header, shell[0]);

    if tasks.is_empty() {
        let empty = Paragraph::new(vec![
            Line::from(""),
            Line::from(Span::styled("  No subagent tasks yet.", t.assistant_text())),
            Line::from(Span::styled("  Spawn one with `/bots spawn coder <task>` or let the agent delegate.", t.dim_text())),
        ])
        .block(
            Block::default()
                .borders(Borders::ALL)
                .border_type(BorderType::Rounded)
                .title(" Subagent Panes (0) ")
                .border_style(t.dim_text()),
        );
        f.render_widget(empty, shell[1]);
    } else {
        let clamped_sel = selected_idx.min(tasks.len() - 1);
        let page_start = if zoomed { clamped_sel } else { (clamped_sel / 4) * 4 };
        let visible_slice: &[SubagentTask] = if zoomed {
            &tasks[clamped_sel..=clamped_sel]
        } else {
            let end = (page_start + 4).min(tasks.len());
            &tasks[page_start..end]
        };

        let rects = compute_grid_rects(shell[1], visible_slice.len());
        for (i, (task, rect)) in visible_slice.iter().zip(rects.iter()).enumerate() {
            let global_idx = page_start + i;
            let is_focused = global_idx == clamped_sel;
            let is_blocked = blocked_task_id == Some(task.id);
            let (badge, color) = status_badge_and_color(&task.status, is_blocked);
            let now_ms = cynapse_core::subagent::SubagentManager::now_ms();
            let elapsed_s = (task.finished_at_epoch_ms.unwrap_or(now_ms).saturating_sub(task.started_at_epoch_ms)) / 1000;
            let pulse = if task.status == SubagentStatus::Running && !is_blocked {
                let frames = ["◐", "◓", "◑", "◒"];
                format!(" {} {:02}:{:02}", frames[anim_tick % frames.len()], elapsed_s / 60, elapsed_s % 60)
            } else {
                format!(" {:02}:{:02}", elapsed_s / 60, elapsed_s % 60)
            };

            let border_style = if is_focused {
                Style::default().fg(color).add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(color)
            };

            let title = format!(" #{} @{} · {}{} ", task.id, task.bot_slug, badge, pulse);
            let mut lines = vec![
                Line::from(vec![
                    Span::styled("Task: ", t.dim_text()),
                    Span::styled(task.task.clone(), t.assistant_text()),
                ]),
            ];

            if is_blocked {
                if let Some(summary) = pending_summary {
                    lines.push(Line::from(Span::styled(
                        format!("▲ APPROVAL NEEDED: {}  [y] Allow  [n] Deny", summary),
                        Style::default().fg(Color::Yellow).add_modifier(Modifier::BOLD),
                    )));
                }
            }

            if !task.notes.is_empty() {
                lines.push(Line::from(Span::styled("─── Notes ───", t.dim_text())));
                for note in task.notes.iter().rev().take(if zoomed { 12 } else { 3 }).rev() {
                    lines.push(Line::from(Span::styled(format!("• {}", note), t.dim_text())));
                }
            }

            if let Some(res) = &task.result {
                lines.push(Line::from(Span::styled("─── Output ───", t.dim_text())));
                let max_lines = if zoomed { 40 } else { 8 };
                for l in res.lines().take(max_lines) {
                    lines.push(Line::from(Span::styled(l.to_string(), t.assistant_text())));
                }
            } else if let SubagentStatus::Failed(err) = &task.status {
                lines.push(Line::from(Span::styled(format!("Error: {}", err), Style::default().fg(Color::Red))));
            }

            let pane = Paragraph::new(lines)
                .wrap(Wrap { trim: false })
                .block(
                    Block::default()
                        .borders(Borders::ALL)
                        .border_type(if is_focused { BorderType::Double } else { BorderType::Rounded })
                        .title(title)
                        .border_style(border_style),
                );
            f.render_widget(pane, *rect);
        }
    }

    let footer = Paragraph::new(Line::from(vec![
        Span::styled(" [Tab/Arrows] Focus  [Enter] Zoom  [y/n] Approve/Deny  [k] Cancel  [Esc/q] Back ", t.dim_text()),
    ]));
    f.render_widget(footer, shell[2]);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_grid_rects_tile_1_2_and_4_panes() {
        let area = Rect::new(0, 0, 120, 40);
        assert_eq!(compute_grid_rects(area, 1).len(), 1);
        assert_eq!(compute_grid_rects(area, 2).len(), 2);
        let four = compute_grid_rects(area, 4);
        assert_eq!(four.len(), 4);
        assert_eq!(four[0].width + four[1].width, 120);
        assert_eq!(four[0].height + four[2].height, 40);
    }
}
