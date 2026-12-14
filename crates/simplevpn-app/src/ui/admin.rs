use ratatui::Frame;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;
use simplevpn_core::auth::format_bytes;

use crate::app::{App, InputFocus, UiAction};
use crate::ui::charts::ascii_ratio_bar;
use crate::ui::{HitMap, Palette, render_rule, sanitize_ascii};

pub fn render(frame: &mut Frame, area: Rect, app: &App, p: Palette, hits: &mut HitMap) {
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(1), // Toolbar
            Constraint::Length(2), // Create Key Input + Feedback
            Constraint::Length(1), // Divider
            Constraint::Min(4),    // Keys Table
        ])
        .split(area);

    render_toolbar(frame, chunks[0], app, p, hits);
    render_create_bar(frame, chunks[1], app, p, hits);
    render_rule(frame, chunks[2], '-', p.dim, p);
    render_table(frame, chunks[3], app, p, hits);
}

fn render_toolbar(frame: &mut Frame, area: Rect, app: &App, p: Palette, hits: &mut HitMap) {
    let title = format!("  ADMIN KEYS ({})  ", app.keys.len());
    let new_btn = "[N] New Key";
    let ref_btn = if app.admin_loading {
        "[R] Loading..."
    } else {
        "[R] Refresh"
    };
    let act_hint = "  [C] Copy  [L] Lock  [X] Del";

    let mut x = area.x + title.len() as u16;
    hits.push(
        Rect::new(x, area.y, new_btn.len() as u16, 1),
        UiAction::FocusInput(InputFocus::AdminNewKey),
    );
    x += new_btn.len() as u16 + 2;
    hits.push(
        Rect::new(x, area.y, ref_btn.len() as u16, 1),
        UiAction::AdminRefresh,
    );

    let line = Line::from(vec![
        Span::styled(title, p.bold(p.text)),
        Span::styled(new_btn, p.bold(p.accent)),
        Span::raw("  "),
        Span::styled(ref_btn, Style::default().fg(p.text)),
        Span::styled(act_hint, Style::default().fg(p.muted)),
    ]);
    frame.render_widget(Paragraph::new(line).style(p.base_style()), area);
}

fn render_create_bar(frame: &mut Frame, area: Rect, app: &App, p: Palette, hits: &mut HitMap) {
    if area.height < 2 {
        return;
    }

    let focused = app.input_focus == InputFocus::AdminNewKey;
    let label = "  New Key Name : ";
    let save_btn = " [Enter] Create";
    let w = (area.width as usize)
        .saturating_sub(label.len() + save_btn.len() + 2)
        .max(10);

    let mut val = sanitize_ascii(&app.new_key_name);
    if focused {
        val.push('_');
    } else if val.is_empty() {
        val = "(press N or click here to type friend name)".to_string();
    }
    let display = if val.len() > w {
        val[val.len() - w..].to_string()
    } else {
        format!("{val:<w$}")
    };

    let input_rect = Rect::new(area.x + label.len() as u16, area.y, w as u16, 1);
    hits.push(input_rect, UiAction::FocusInput(InputFocus::AdminNewKey));
    hits.push(
        Rect::new(
            input_rect.x + input_rect.width,
            area.y,
            save_btn.len() as u16,
            1,
        ),
        UiAction::AdminCreateKey,
    );

    let line0 = Line::from(vec![
        Span::styled(label, Style::default().fg(p.muted)),
        Span::styled(
            display,
            Style::default().fg(if focused {
                p.warn
            } else if app.new_key_name.is_empty() {
                p.dim
            } else {
                p.text
            }),
        ),
        Span::styled(save_btn, p.bold(p.ok)),
    ]);

    let line1 = if let Some((is_err, msg)) = &app.admin_feedback {
        let color = if *is_err { p.err } else { p.ok };
        Line::from(Span::styled(
            format!("  {}", sanitize_ascii(msg)),
            Style::default().fg(color),
        ))
    } else if let Some(created) = &app.last_created_key {
        let clean = sanitize_ascii(created);
        let copy_tag = " [Copy]";
        let msg = format!("  Last Created : {clean}");
        hits.push(
            Rect::new(
                area.x + msg.len() as u16,
                area.y + 1,
                copy_tag.len() as u16,
                1,
            ),
            UiAction::CopyText(created.clone()),
        );
        Line::from(vec![
            Span::styled(msg, p.bold(p.ok)),
            Span::styled(copy_tag, p.bold(p.accent)),
        ])
    } else {
        Line::from(Span::raw(""))
    };

    frame.render_widget(
        Paragraph::new(vec![line0, line1]).style(p.base_style()),
        area,
    );
}

fn render_table(frame: &mut Frame, area: Rect, app: &App, p: Palette, hits: &mut HitMap) {
    if area.height < 2 {
        return;
    }

    if app.keys.is_empty() {
        frame.render_widget(
            Paragraph::new("  No keys loaded. Press [R] to fetch from Relay API.")
                .style(Style::default().fg(p.muted).bg(p.bg)),
            area,
        );
        return;
    }

    let show_bars = area.width >= 82;
    let total_fleet: u64 = app.keys.iter().map(|k| k.total_bytes()).sum();
    let max_bytes = app
        .keys
        .iter()
        .map(|k| k.total_bytes())
        .max()
        .unwrap_or(0)
        .max(1);
    let online_cnt = app.keys.iter().filter(|k| k.is_online).count();
    let top_entry = app.keys.iter().max_by_key(|k| k.total_bytes());

    let mut cur_y = area.y;
    if area.height >= 4 {
        let mut fleet_spans = vec![
            Span::styled("  FLEET ", p.bold(p.muted)),
            Span::styled(
                format!("online:{}/{}  ", online_cnt, app.keys.len()),
                Style::default().fg(if online_cnt > 0 { p.ok } else { p.muted }),
            ),
            Span::styled(
                format!("traffic:{}  ", format_bytes(total_fleet)),
                Style::default().fg(p.accent),
            ),
        ];
        if let Some(top) = top_entry
            && total_fleet > 0
        {
            let share = top.total_bytes() as f64 / total_fleet as f64;
            fleet_spans.push(Span::styled(
                format!(
                    "top:{} {} {}%",
                    truncate(&sanitize_ascii(top.display_name()), 12),
                    ascii_ratio_bar(share, 10),
                    (share * 100.0).round() as u64
                ),
                Style::default().fg(p.muted),
            ));
        }
        frame.render_widget(
            Paragraph::new(Line::from(fleet_spans)).style(p.base_style()),
            Rect::new(area.x, cur_y, area.width, 1),
        );
        cur_y += 1;
    }

    let hdr_text = if show_bars {
        format!(
            "    {:<9} {:<16} {:<14} {:<14} {:<9} {}",
            "STATUS", "NAME", "KEY", "BANDWIDTH", "USAGE", "ACT"
        )
    } else {
        format!(
            "    {:<9} {:<20} {:<16} {:<10} {}",
            "STATUS", "NAME", "KEY", "USAGE", "ACTIONS"
        )
    };
    frame.render_widget(
        Paragraph::new(Line::from(Span::styled(hdr_text, p.bold(p.muted)))).style(p.base_style()),
        Rect::new(area.x, cur_y, area.width, 1),
    );
    cur_y += 1;

    let max_rows = (area.y + area.height).saturating_sub(cur_y) as usize;
    if max_rows == 0 {
        return;
    }
    let selected = app.selected_key_idx.min(app.keys.len().saturating_sub(1));
    let scroll = if selected >= max_rows {
        selected - max_rows + 1
    } else {
        0
    };

    for (vis_idx, (idx, entry)) in app
        .keys
        .iter()
        .enumerate()
        .skip(scroll)
        .take(max_rows)
        .enumerate()
    {
        let y = cur_y + vis_idx as u16;
        let is_sel = idx == selected;
        let marker = if is_sel { "  > " } else { "    " };

        let status = if entry.active {
            if entry.is_online {
                "[ONLINE ]"
            } else {
                "[ACTIVE ]"
            }
        } else {
            "[REVOKED]"
        };
        let status_color = if entry.active { p.ok } else { p.err };

        let (name_w, key_w) = if show_bars { (16, 14) } else { (20, 16) };
        let name_col = format!(
            "{:<width$}",
            truncate(&sanitize_ascii(entry.display_name()), name_w - 1),
            width = name_w
        );
        let key_col = format!(
            "{:<width$}",
            truncate(&sanitize_ascii(&entry.key), key_w - 1),
            width = key_w
        );
        let usage_col = format!(
            "{:<width$}",
            format_bytes(entry.total_bytes()),
            width = if show_bars { 9 } else { 10 }
        );

        let bar_col = if show_bars {
            Some(ascii_ratio_bar(
                entry.total_bytes() as f64 / max_bytes as f64,
                12,
            ))
        } else {
            None
        };
        let bar_len = bar_col.as_ref().map(|b| b.len() + 1).unwrap_or(0);

        let left_len = marker.len()
            + status.len()
            + 1
            + name_col.len()
            + 1
            + key_col.len()
            + 1
            + bar_len
            + usage_col.len()
            + 1;
        hits.push(
            Rect::new(area.x, y, left_len as u16, 1),
            UiAction::SelectKeyRow(idx),
        );

        let mut x = area.x + left_len as u16;
        let copy_btn = "[C]";
        hits.push(
            Rect::new(x, y, copy_btn.len() as u16, 1),
            UiAction::CopyText(entry.key.clone()),
        );
        x += copy_btn.len() as u16 + 1;

        let mut spans = vec![
            Span::styled(marker, p.bold(if is_sel { p.accent } else { p.muted })),
            Span::styled(status, p.bold(status_color)),
            Span::raw(" "),
            Span::styled(
                name_col,
                if is_sel {
                    p.bold(p.text)
                } else {
                    Style::default().fg(p.text)
                },
            ),
            Span::raw(" "),
            Span::styled(key_col, Style::default().fg(p.accent)),
            Span::raw(" "),
        ];

        if let Some(bar) = bar_col {
            let bar_color = if !entry.active {
                p.dim
            } else if entry.is_online {
                p.ok
            } else {
                p.accent
            };
            spans.push(Span::styled(bar, Style::default().fg(bar_color)));
            spans.push(Span::raw(" "));
        }

        spans.push(Span::styled(usage_col, Style::default().fg(p.muted)));
        spans.push(Span::raw(" "));
        spans.push(Span::styled(copy_btn, Style::default().fg(p.text)));

        if entry.can_modify() {
            let lock_btn = if entry.active { "[L]" } else { "[O]" };
            let del_btn = "[X]";

            spans.push(Span::raw(" "));
            spans.push(Span::styled(
                lock_btn,
                Style::default().fg(if entry.active { p.warn } else { p.ok }),
            ));
            hits.push(
                Rect::new(x, y, lock_btn.len() as u16, 1),
                UiAction::AdminToggleKey(entry.id.clone(), !entry.active),
            );
            x += lock_btn.len() as u16 + 1;

            spans.push(Span::raw(" "));
            spans.push(Span::styled(del_btn, Style::default().fg(p.err)));
            hits.push(
                Rect::new(x, y, del_btn.len() as u16, 1),
                UiAction::AdminDeleteKey(entry.id.clone()),
            );
        }

        frame.render_widget(
            Paragraph::new(Line::from(spans)).style(p.base_style()),
            Rect::new(area.x, y, area.width, 1),
        );
    }
}

fn truncate(s: &str, max: usize) -> String {
    if s.len() <= max {
        s.to_string()
    } else if max >= 3 {
        format!("{}...", &s[..max - 3])
    } else {
        s[..max].to_string()
    }
}
