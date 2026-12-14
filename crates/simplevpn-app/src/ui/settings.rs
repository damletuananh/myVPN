use ratatui::Frame;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;
use simplevpn_core::config::DEFAULT_SERVER_ENDPOINT;
use simplevpn_core::ipc::TunnelState;

use crate::app::{App, InputFocus, UiAction};
use crate::ui::{HitMap, Palette, render_rule, sanitize_ascii};

pub fn render(frame: &mut Frame, area: Rect, app: &App, p: Palette, hits: &mut HitMap) {
    let can_edit = !matches!(
        app.status.state,
        TunnelState::Connected | TunnelState::Connecting
    );

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(1), // Title / hints
            Constraint::Length(1), // spacer
            Constraint::Length(1), // Access Key row
            Constraint::Length(1), // Endpoint row
            Constraint::Length(1), // Custom Apps row
            Constraint::Length(1), // spacer
            Constraint::Length(1), // divider
            Constraint::Min(2),    // Feedback / Notice
        ])
        .split(area);

    frame.render_widget(
        Paragraph::new(Line::from(vec![
            Span::styled("  CONFIGURATION  ", p.bold(p.text)),
            Span::styled(
                "[Up/Down/Tab] Select  [Enter] Edit/Save  [Esc] Cancel",
                Style::default().fg(p.muted),
            ),
        ]))
        .style(p.base_style()),
        chunks[0],
    );

    render_editable_row(
        frame,
        chunks[2],
        app.settings_row == 0,
        app.input_focus == InputFocus::SettingsAccessKey,
        can_edit,
        "Access Key",
        &app.draft_key,
        Some((
            "[C] Copy",
            UiAction::CopyText(app.config.access_key.clone()),
        )),
        UiAction::SelectSettingsRow(0, can_edit),
        UiAction::SaveAccessKey,
        p,
        hits,
    );

    let reset_label = format!("[D] {DEFAULT_SERVER_ENDPOINT}");
    render_editable_row(
        frame,
        chunks[3],
        app.settings_row == 1,
        app.input_focus == InputFocus::SettingsEndpoint,
        can_edit,
        "Endpoint",
        &app.draft_endpoint,
        if can_edit {
            Some((reset_label.as_str(), UiAction::ResetEndpoint))
        } else {
            None
        },
        UiAction::SelectSettingsRow(1, can_edit),
        UiAction::SaveEndpoint,
        p,
        hits,
    );

    render_editable_row(
        frame,
        chunks[4],
        app.settings_row == 2,
        app.input_focus == InputFocus::SettingsCustomApps,
        true,
        "Custom Apps",
        &app.draft_custom_apps,
        None,
        UiAction::SelectSettingsRow(2, true),
        UiAction::SaveCustomApps,
        p,
        hits,
    );

    render_rule(frame, chunks[6], '-', p.dim, p);

    let mut notice = Vec::new();
    if !can_edit {
        notice.push(Line::from(Span::styled(
            "  (i) Disconnect active VPN session before editing Access Key or Endpoint.",
            Style::default().fg(p.warn),
        )));
    }
    if let Some((is_err, msg)) = &app.settings_feedback {
        let color = if *is_err { p.err } else { p.ok };
        notice.push(Line::from(Span::styled(
            format!("  {}", sanitize_ascii(msg)),
            Style::default().fg(color),
        )));
    }
    frame.render_widget(Paragraph::new(notice).style(p.base_style()), chunks[7]);
}

#[allow(clippy::too_many_arguments)]
fn render_editable_row(
    frame: &mut Frame,
    area: Rect,
    selected: bool,
    editing: bool,
    editable: bool,
    label: &str,
    value: &str,
    action_btn: Option<(&str, UiAction)>,
    click_row_action: UiAction,
    save_action: UiAction,
    p: Palette,
    hits: &mut HitMap,
) {
    if area.width < 24 || area.height == 0 {
        return;
    }

    let marker = if selected { "  > " } else { "    " };
    let label_col = format!("{:<13}: ", label);
    let save_lbl = if editing { " [Enter:Save]" } else { "" };
    let extra_len = action_btn.as_ref().map(|(s, _)| s.len() + 2).unwrap_or(0);
    let prefix_len = marker.len() + label_col.len();
    let val_w = (area.width as usize)
        .saturating_sub(prefix_len + save_lbl.len() + extra_len + 1)
        .max(10);

    let mut clean = sanitize_ascii(value);
    if editing {
        clean.push('_');
    } else if clean.is_empty() {
        clean = "(empty)".to_string();
    }
    let val_col = if clean.len() > val_w {
        if editing {
            clean[clean.len() - val_w..].to_string()
        } else {
            format!("{}...", &clean[..val_w.saturating_sub(3)])
        }
    } else {
        format!("{clean:<val_w$}")
    };

    hits.push(
        Rect::new(area.x, area.y, (prefix_len + val_w) as u16, 1),
        click_row_action,
    );

    let mut x = area.x + (prefix_len + val_w) as u16;
    let mut spans = vec![
        Span::styled(marker, p.bold(if selected { p.accent } else { p.muted })),
        Span::styled(
            label_col,
            if selected {
                p.bold(p.text)
            } else {
                Style::default().fg(p.muted)
            },
        ),
        Span::styled(
            val_col,
            if editing {
                p.bold(p.warn)
            } else if editable {
                Style::default().fg(p.text)
            } else {
                Style::default().fg(p.muted)
            },
        ),
    ];

    if editing {
        spans.push(Span::styled(save_lbl, p.bold(p.ok)));
        hits.push(Rect::new(x, area.y, save_lbl.len() as u16, 1), save_action);
        x += save_lbl.len() as u16;
    }

    if let Some((btn_txt, btn_action)) = action_btn {
        spans.push(Span::raw("  "));
        spans.push(Span::styled(btn_txt, p.bold(p.accent)));
        hits.push(
            Rect::new(x + 2, area.y, btn_txt.len() as u16, 1),
            btn_action,
        );
    }

    frame.render_widget(
        Paragraph::new(Line::from(spans)).style(p.base_style()),
        area,
    );
}
