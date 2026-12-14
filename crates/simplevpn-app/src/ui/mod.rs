pub mod admin;
pub mod charts;
pub mod dashboard;
pub mod footer;
pub mod header;
pub mod settings;

use ratatui::Frame;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Clear, Paragraph};
use simplevpn_core::ipc::TunnelState;

use crate::app::{App, Tab, UiAction};

#[derive(Debug, Default)]
pub struct HitMap {
    regions: Vec<(Rect, UiAction)>,
}

impl HitMap {
    pub fn clear(&mut self) {
        self.regions.clear();
    }

    pub fn push(&mut self, rect: Rect, action: UiAction) {
        self.regions.push((rect, action));
    }

    pub fn hit_test(&self, col: u16, row: u16) -> Option<UiAction> {
        self.regions
            .iter()
            .rev()
            .find(|(r, _)| {
                col >= r.x
                    && col < r.x.saturating_add(r.width)
                    && row >= r.y
                    && row < r.y.saturating_add(r.height)
            })
            .map(|(_, action)| action.clone())
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Palette {
    pub bg: Color,
    pub text: Color,
    pub muted: Color,
    pub dim: Color,
    pub accent: Color,
    pub ok: Color,
    pub warn: Color,
    pub err: Color,
}

impl Palette {
    pub fn native() -> Self {
        Self {
            bg: Color::Reset,
            text: Color::White,
            muted: Color::Gray,
            dim: Color::DarkGray,
            accent: Color::Cyan,
            ok: Color::LightGreen,
            warn: Color::Yellow,
            err: Color::LightRed,
        }
    }

    pub fn state_color(self, state: TunnelState) -> Color {
        match state {
            TunnelState::Connected => self.ok,
            TunnelState::Connecting => self.warn,
            TunnelState::Faulted => self.err,
            TunnelState::Disconnected => self.muted,
        }
    }

    pub fn ping_color(self, ping_ms: i32) -> Color {
        if ping_ms < 0 {
            self.muted
        } else if ping_ms < 50 {
            self.ok
        } else if ping_ms < 120 {
            self.warn
        } else {
            self.err
        }
    }

    pub fn base_style(self) -> Style {
        Style::default().fg(self.text).bg(self.bg)
    }

    pub fn bold(self, color: Color) -> Style {
        Style::default()
            .fg(color)
            .bg(self.bg)
            .add_modifier(Modifier::BOLD)
    }
}

pub fn draw(frame: &mut Frame, app: &App, hits: &mut HitMap) {
    hits.clear();
    let area = frame.area();
    let p = Palette::native();

    frame.render_widget(Clear, area);
    frame.render_widget(Paragraph::new("").style(p.base_style()), area);

    // Subtle 1-cell horizontal padding so text never touches terminal edges
    let padded = Rect {
        x: area.x.saturating_add(1),
        y: area.y,
        width: area.width.saturating_sub(2),
        height: area.height,
    };
    if padded.width < 20 || padded.height < 8 {
        return;
    }

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(2), // Header + '=' rule
            Constraint::Min(5),    // Body
            Constraint::Length(2), // '=' rule + Footer
        ])
        .split(padded);

    header::render(frame, chunks[0], app, p, hits);

    match app.active_tab {
        Tab::Dashboard => dashboard::render(frame, chunks[1], app, p, hits),
        Tab::Admin => admin::render(frame, chunks[1], app, p, hits),
        Tab::Settings => settings::render(frame, chunks[1], app, p, hits),
    }

    footer::render(frame, chunks[2], app, p, hits);
}

pub fn render_rule(frame: &mut Frame, area: Rect, ch: char, color: Color, p: Palette) {
    if area.width == 0 || area.height == 0 {
        return;
    }
    let rule: String = std::iter::repeat_n(ch, area.width as usize).collect();
    frame.render_widget(
        Paragraph::new(Line::from(Span::styled(rule, Style::default().fg(color))))
            .style(p.base_style()),
        Rect::new(area.x, area.y, area.width, 1),
    );
}

pub fn sanitize_ascii(s: &str) -> String {
    s.chars()
        .map(|c| {
            if c.is_ascii() && !c.is_ascii_control() {
                c
            } else {
                '?'
            }
        })
        .collect()
}
