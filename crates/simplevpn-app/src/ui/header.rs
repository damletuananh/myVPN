use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;

use crate::app::{App, Tab, UiAction};
use crate::ui::{HitMap, Palette, render_rule};

pub fn render(frame: &mut Frame, area: Rect, app: &App, p: Palette, hits: &mut HitMap) {
    if area.height < 2 || area.width < 20 {
        return;
    }

    let bar_rect = Rect::new(area.x, area.y, area.width, 1);
    let rule_rect = Rect::new(area.x, area.y + 1, area.width, 1);

    let brand = format!(" simpleVPN v{}  ", env!("CARGO_PKG_VERSION"));
    let t1 = " [1] Status ";
    let t2 = " [2] Admin ";
    let t3 = " [3] Config ";
    let role = format!("[{}]", app.ascii_role_badge());
    let quit = "[Q] Quit";

    let mut x = bar_rect.x;
    let mut spans = vec![Span::styled(brand.clone(), p.bold(p.text))];
    x += brand.len() as u16;

    // Tab 1
    spans.push(Span::styled(
        t1,
        tab_style(app.active_tab == Tab::Dashboard, p.accent, p),
    ));
    hits.push(
        Rect::new(x, bar_rect.y, t1.len() as u16, 1),
        UiAction::SwitchTab(Tab::Dashboard),
    );
    x += t1.len() as u16 + 1;
    spans.push(Span::raw(" "));

    // Tab 2 (Admin only)
    if app.is_admin {
        spans.push(Span::styled(
            t2,
            tab_style(app.active_tab == Tab::Admin, p.warn, p),
        ));
        hits.push(
            Rect::new(x, bar_rect.y, t2.len() as u16, 1),
            UiAction::SwitchTab(Tab::Admin),
        );
        x += t2.len() as u16 + 1;
        spans.push(Span::raw(" "));
    }

    // Tab 3
    spans.push(Span::styled(
        t3,
        tab_style(app.active_tab == Tab::Settings, p.accent, p),
    ));
    hits.push(
        Rect::new(x, bar_rect.y, t3.len() as u16, 1),
        UiAction::SwitchTab(Tab::Settings),
    );
    x += t3.len() as u16;

    let right_len = role.len() + 2 + quit.len() + 1;
    let used = (x - bar_rect.x) as usize;
    let pad = (bar_rect.width as usize).saturating_sub(used + right_len);
    if pad > 0 {
        spans.push(Span::raw(" ".repeat(pad)));
    }

    let role_color = if app.config.access_key.trim().is_empty() {
        p.muted
    } else if app.is_admin {
        p.warn
    } else {
        p.ok
    };
    spans.push(Span::styled(role, p.bold(role_color)));
    spans.push(Span::raw("  "));

    let quit_x = bar_rect.x + bar_rect.width.saturating_sub((quit.len() + 1) as u16);
    spans.push(Span::styled(quit, Style::default().fg(p.muted)));
    hits.push(
        Rect::new(quit_x, bar_rect.y, quit.len() as u16, 1),
        UiAction::Quit,
    );

    frame.render_widget(
        Paragraph::new(Line::from(spans)).style(p.base_style()),
        bar_rect,
    );
    render_rule(frame, rule_rect, '=', p.dim, p);
}

fn tab_style(active: bool, accent: ratatui::style::Color, p: Palette) -> Style {
    if active {
        Style::default()
            .fg(accent)
            .bg(p.bg)
            .add_modifier(Modifier::BOLD | Modifier::REVERSED)
    } else {
        Style::default().fg(p.muted).bg(p.bg)
    }
}
