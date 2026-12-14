use ratatui::Frame;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;
use simplevpn_core::auth::format_bytes;
use simplevpn_core::config::TunnelMode;
use simplevpn_core::ipc::TunnelState;

use crate::app::{App, UiAction};
use crate::services::tunnel_client::BackendMode;
use crate::ui::charts::{
    ChartTone, ascii_ratio_bar, render_latency_chart, render_throughput_chart,
};
use crate::ui::{HitMap, Palette, render_rule, sanitize_ascii};

pub fn render(frame: &mut Frame, area: Rect, app: &App, p: Palette, hits: &mut HitMap) {
    let wide = area.width >= 74;
    let has_error = app.status.error.as_deref().is_some_and(|e| !e.is_empty());
    let status_rows = if wide { 4 } else { 5 } + u16::from(has_error);
    let show_mix = area.height >= 17 && area.width >= 68;
    let footer_rows = 1 + u16::from(show_mix) + 1; // divider + optional mix + actions

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(status_rows), // Status KV grid
            Constraint::Length(1),           // Divider
            Constraint::Min(5),              // Live ASCII charts
            Constraint::Length(footer_rows), // Divider + Mix + Actions
        ])
        .split(area);

    render_status_grid(frame, chunks[0], wide, app, p, hits);
    render_rule(frame, chunks[1], '-', p.dim, p);
    render_charts(frame, chunks[2], app, p);
    render_bottom_strip(frame, chunks[3], show_mix, app, p, hits);
}

fn render_status_grid(
    frame: &mut Frame,
    area: Rect,
    wide: bool,
    app: &App,
    p: Palette,
    hits: &mut HitMap,
) {
    let state = app.status.state;
    let state_color = p.state_color(state);
    let state_text = match state {
        TunnelState::Connected => "[*] CONNECTED",
        TunnelState::Connecting => "[~] CONNECTING...",
        TunnelState::Faulted => "[!] FAULTED",
        TunnelState::Disconnected => "[ ] STANDBY",
    };

    let vip = if app.status.assigned_ip.is_empty() {
        "--".to_string()
    } else {
        format!("{}/24", app.status.assigned_ip)
    };
    let ping_str = if app.status.ping_ms >= 0 {
        format!("{} ms", app.status.ping_ms)
    } else {
        "--".to_string()
    };
    let uptime_str = if state == TunnelState::Connected {
        app.duration_text()
    } else {
        "--:--:--".to_string()
    };
    let mode_str = match app.config.mode {
        TunnelMode::FullTunnel => "Full Tunnel (0.0.0.0/0)".to_string(),
        TunnelMode::CustomApp => format!("Custom App ({} target)", app.config.custom_apps.len()),
    };
    let engine_color = match app.backend_mode {
        BackendMode::PipeService | BackendMode::DirectAdmin => p.ok,
        BackendMode::NeedsElevation => p.warn,
    };
    let endpoint_str = sanitize_ascii(&app.config.server_endpoint);
    let routes_str = format!("{} active (Wintun L3)", app.status.active_routes);

    let mut lines = Vec::new();
    if wide {
        lines.push(kv_pair_line(
            ("STATUS", state_text, state_color, true),
            ("UPTIME", &uptime_str, p.text, false),
            p,
        ));
        lines.push(kv_pair_line(
            ("ENDPOINT", &endpoint_str, p.text, false),
            ("PING", &ping_str, p.ping_color(app.status.ping_ms), true),
            p,
        ));
        lines.push(kv_pair_line(
            ("TUN IP", &vip, p.accent, true),
            (
                "ENGINE",
                app.backend_mode.badge_label(),
                engine_color,
                false,
            ),
            p,
        ));
        lines.push(kv_pair_line(
            ("MODE", &mode_str, p.text, false),
            ("ROUTES", &routes_str, p.muted, false),
            p,
        ));
    } else {
        lines.push(kv_single("STATUS", state_text, state_color, true, p));
        lines.push(kv_single("ENDPOINT", &endpoint_str, p.text, false, p));
        lines.push(kv_single("TUN IP", &vip, p.accent, true, p));
        lines.push(kv_single(
            "PING",
            &ping_str,
            p.ping_color(app.status.ping_ms),
            true,
            p,
        ));
        lines.push(kv_single("MODE", &mode_str, p.text, false, p));
    }

    if let Some(err) = &app.status.error
        && !err.is_empty()
    {
        let err_y = area.y + lines.len() as u16;
        let clean = sanitize_ascii(err);
        let clean_len = clean.len() as u16;
        let mut err_spans = vec![
            Span::styled("  ERROR     ", Style::default().fg(p.err)),
            Span::styled(clean, Style::default().fg(p.err)),
        ];
        if app.backend_mode == BackendMode::NeedsElevation && err_y < area.y + area.height {
            let btn = "  [E] Elevate Service";
            let btn_x = area.x + 12 + clean_len;
            if btn_x + (btn.len() as u16) < area.x + area.width {
                hits.push(
                    Rect::new(btn_x, err_y, btn.len() as u16, 1),
                    UiAction::RequestElevation,
                );
            }
            err_spans.push(Span::styled(btn, p.bold(p.warn)));
        }
        lines.push(Line::from(err_spans));
    }

    frame.render_widget(Paragraph::new(lines).style(p.base_style()), area);
}

fn render_charts(frame: &mut Frame, area: Rect, app: &App, p: Palette) {
    let connected = app.status.state == TunnelState::Connected;

    if area.height >= 7 {
        let lat_h = ((area.height as usize) * 40 / 100).clamp(3, 7) as u16;
        let tp_h = area.height.saturating_sub(lat_h + 1).max(3);
        let rows = Layout::default()
            .direction(Direction::Vertical)
            .constraints([
                Constraint::Length(tp_h),
                Constraint::Length(1),
                Constraint::Min(3),
            ])
            .split(area);

        render_throughput_row(frame, rows[0], app, connected, p);
        render_rule(frame, rows[1], '-', p.dim, p);
        render_latency_chart(
            frame,
            rows[2],
            &app.telemetry.ping_ms,
            app.status.ping_ms,
            connected,
            p,
        );
    } else {
        render_throughput_row(frame, area, app, connected, p);
    }
}

fn render_throughput_row(frame: &mut Frame, area: Rect, app: &App, connected: bool, p: Palette) {
    if area.width >= 86 {
        let cols = Layout::default()
            .direction(Direction::Horizontal)
            .constraints([
                Constraint::Percentage(50),
                Constraint::Length(1),
                Constraint::Percentage(50),
            ])
            .split(area);

        render_throughput_chart(
            frame,
            cols[0],
            "v DOWNLINK",
            app.status.rx_speed_bps,
            app.telemetry.peak_rx_bps,
            app.status.rx_bytes,
            &app.telemetry.rx_bps,
            connected,
            ChartTone::Downlink,
            p,
        );

        let sep: Vec<Line> = (0..cols[1].height)
            .map(|_| Line::from(Span::styled("|", Style::default().fg(p.dim))))
            .collect();
        frame.render_widget(Paragraph::new(sep).style(p.base_style()), cols[1]);

        render_throughput_chart(
            frame,
            cols[2],
            "^ UPLINK",
            app.status.tx_speed_bps,
            app.telemetry.peak_tx_bps,
            app.status.tx_bytes,
            &app.telemetry.tx_bps,
            connected,
            ChartTone::Uplink,
            p,
        );
    } else if area.height >= 7 {
        let stack = Layout::default()
            .direction(Direction::Vertical)
            .constraints([Constraint::Percentage(50), Constraint::Percentage(50)])
            .split(area);
        render_throughput_chart(
            frame,
            stack[0],
            "v DOWNLINK",
            app.status.rx_speed_bps,
            app.telemetry.peak_rx_bps,
            app.status.rx_bytes,
            &app.telemetry.rx_bps,
            connected,
            ChartTone::Downlink,
            p,
        );
        render_throughput_chart(
            frame,
            stack[1],
            "^ UPLINK",
            app.status.tx_speed_bps,
            app.telemetry.peak_tx_bps,
            app.status.tx_bytes,
            &app.telemetry.tx_bps,
            connected,
            ChartTone::Uplink,
            p,
        );
    } else {
        render_throughput_chart(
            frame,
            area,
            "v DOWNLINK",
            app.status.rx_speed_bps,
            app.telemetry.peak_rx_bps,
            app.status.rx_bytes,
            &app.telemetry.rx_bps,
            connected,
            ChartTone::Downlink,
            p,
        );
    }
}

fn render_bottom_strip(
    frame: &mut Frame,
    area: Rect,
    show_mix: bool,
    app: &App,
    p: Palette,
    hits: &mut HitMap,
) {
    if area.height < 2 {
        return;
    }

    render_rule(
        frame,
        Rect::new(area.x, area.y, area.width, 1),
        '-',
        p.dim,
        p,
    );

    let mut row_y = area.y + 1;
    if show_mix && row_y < area.y + area.height {
        let total = app.status.rx_bytes.saturating_add(app.status.tx_bytes);
        let (rx_ratio, tx_ratio) = if total == 0 {
            (0.0, 0.0)
        } else {
            (
                app.status.rx_bytes as f64 / total as f64,
                app.status.tx_bytes as f64 / total as f64,
            )
        };
        let bar_w = if area.width >= 96 { 18 } else { 10 };
        let rx_bar = ascii_ratio_bar(rx_ratio, bar_w);
        let tx_bar = ascii_ratio_bar(tx_ratio, bar_w);
        let rx_pct = (rx_ratio * 100.0).round() as u64;
        let tx_pct = (tx_ratio * 100.0).round() as u64;

        let line = Line::from(vec![
            Span::styled("  MIX   ", p.bold(p.muted)),
            Span::styled(
                format!("RX {rx_bar} {rx_pct:>3}%  "),
                Style::default().fg(p.accent),
            ),
            Span::styled(
                format!("TX {tx_bar} {tx_pct:>3}%  "),
                Style::default().fg(p.warn),
            ),
            Span::styled(
                format!("TOTAL {}", format_bytes(total)),
                Style::default().fg(p.muted),
            ),
        ]);
        frame.render_widget(
            Paragraph::new(line).style(p.base_style()),
            Rect::new(area.x, row_y, area.width, 1),
        );
        row_y += 1;
    }

    if row_y >= area.y + area.height {
        return;
    }

    let connect_btn = match app.status.state {
        TunnelState::Connected => "[ Enter ] Disconnect",
        TunnelState::Connecting => "[ Enter ] Cancel",
        TunnelState::Faulted => "[ Enter ] Retry Connect",
        TunnelState::Disconnected => "[ Enter ] Connect",
    };
    let mode_btn = match app.config.mode {
        TunnelMode::FullTunnel => "[ M ] Mode: Full",
        TunnelMode::CustomApp => "[ M ] Mode: Custom",
    };
    let clear_btn = "[ C ] Clear";

    let connect_color = match app.status.state {
        TunnelState::Connected => p.err,
        TunnelState::Connecting => p.warn,
        _ => p.ok,
    };

    let mut x = area.x + 2;
    hits.push(
        Rect::new(x, row_y, connect_btn.len() as u16, 1),
        UiAction::ToggleConnect,
    );
    x += connect_btn.len() as u16 + 3;

    hits.push(
        Rect::new(x, row_y, mode_btn.len() as u16, 1),
        UiAction::SetMode(if app.config.mode == TunnelMode::FullTunnel {
            TunnelMode::CustomApp
        } else {
            TunnelMode::FullTunnel
        }),
    );
    x += mode_btn.len() as u16 + 3;

    let mut spans = vec![
        Span::raw("  "),
        Span::styled(connect_btn, p.bold(connect_color)),
        Span::raw("   "),
        Span::styled(mode_btn, Style::default().fg(p.text)),
    ];

    if x + clear_btn.len() as u16 <= area.x + area.width {
        hits.push(
            Rect::new(x, row_y, clear_btn.len() as u16, 1),
            UiAction::ClearCharts,
        );
        x += clear_btn.len() as u16 + 3;
        spans.push(Span::raw("   "));
        spans.push(Span::styled(clear_btn, Style::default().fg(p.muted)));
    }

    if app.backend_mode == BackendMode::NeedsElevation {
        let elev = "[ E ] Elevate Service";
        if x + elev.len() as u16 <= area.x + area.width {
            hits.push(
                Rect::new(x, row_y, elev.len() as u16, 1),
                UiAction::RequestElevation,
            );
            spans.push(Span::raw("   "));
            spans.push(Span::styled(elev, p.bold(p.warn)));
        }
    }

    frame.render_widget(
        Paragraph::new(Line::from(spans)).style(p.base_style()),
        Rect::new(area.x, row_y, area.width, 1),
    );
}

fn kv_pair_line<'a>(
    left: (&'a str, &'a str, ratatui::style::Color, bool),
    right: (&'a str, &'a str, ratatui::style::Color, bool),
    p: Palette,
) -> Line<'a> {
    let l_style = if left.3 {
        p.bold(left.2)
    } else {
        Style::default().fg(left.2)
    };
    let r_style = if right.3 {
        p.bold(right.2)
    } else {
        Style::default().fg(right.2)
    };
    let l_val = format!("{:<26}", truncate(left.1, 25));

    Line::from(vec![
        Span::styled(format!("  {:<9} ", left.0), Style::default().fg(p.muted)),
        Span::styled(l_val, l_style),
        Span::styled(format!("   {:<8} ", right.0), Style::default().fg(p.muted)),
        Span::styled(right.1, r_style),
    ])
}

fn kv_single<'a>(
    key: &'a str,
    val: &'a str,
    color: ratatui::style::Color,
    bold: bool,
    p: Palette,
) -> Line<'a> {
    let style = if bold {
        p.bold(color)
    } else {
        Style::default().fg(color)
    };
    Line::from(vec![
        Span::styled(format!("  {:<9} ", key), Style::default().fg(p.muted)),
        Span::styled(val, style),
    ])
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
