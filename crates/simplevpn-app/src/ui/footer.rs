use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;
use simplevpn_core::ipc::TunnelState;

use crate::app::App;
use crate::ui::{HitMap, Palette, render_rule, sanitize_ascii};

pub fn render(frame: &mut Frame, area: Rect, app: &App, p: Palette, _hits: &mut HitMap) {
    if area.height < 2 || area.width < 20 {
        return;
    }

    let rule_rect = Rect::new(area.x, area.y, area.width, 1);
    let bar_rect = Rect::new(area.x, area.y + 1, area.width, 1);

    render_rule(frame, rule_rect, '=', p.dim, p);

    let state_color = p.state_color(app.status.state);
    let glyph = match app.status.state {
        TunnelState::Connected => "[*]",
        TunnelState::Connecting => "[~]",
        TunnelState::Faulted => "[!]",
        TunnelState::Disconnected => "[ ]",
    };

    let detail = app.ascii_status_detail();
    let hints = "[1-3] Tabs  [Enter] Action  [Q] Quit";
    let left_len = 1 + glyph.len() + 1 + detail.len();
    let show_hints = (bar_rect.width as usize) >= left_len + hints.len() + 3;
    let pad = if show_hints {
        (bar_rect.width as usize).saturating_sub(left_len + hints.len() + 1)
    } else {
        0
    };

    let mut spans = vec![
        Span::raw(" "),
        Span::styled(glyph, p.bold(state_color)),
        Span::raw(" "),
        Span::styled(sanitize_ascii(&detail), Style::default().fg(p.muted)),
    ];
    if show_hints {
        spans.push(Span::raw(" ".repeat(pad)));
        spans.push(Span::styled(hints, Style::default().fg(p.dim)));
    }

    frame.render_widget(
        Paragraph::new(Line::from(spans)).style(p.base_style()),
        bar_rect,
    );
}
