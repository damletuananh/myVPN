use std::collections::VecDeque;

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;
use simplevpn_core::auth::{format_bytes, format_speed};

use crate::ui::Palette;

pub const MAX_HISTORY: usize = 120;

/// Rolling ring buffers for live tunnel throughput and RTT telemetry.
#[derive(Debug, Default)]
pub struct TelemetryHistory {
    pub rx_bps: VecDeque<u64>,
    pub tx_bps: VecDeque<u64>,
    pub ping_ms: VecDeque<Option<u32>>,
    pub peak_rx_bps: u64,
    pub peak_tx_bps: u64,
}

impl TelemetryHistory {
    pub fn record(&mut self, rx_bps: u64, tx_bps: u64, ping_ms: i32) {
        Self::push_capped(&mut self.rx_bps, rx_bps);
        Self::push_capped(&mut self.tx_bps, tx_bps);
        let ping = u32::try_from(ping_ms).ok();
        Self::push_capped(&mut self.ping_ms, ping);

        self.peak_rx_bps = self.peak_rx_bps.max(rx_bps);
        self.peak_tx_bps = self.peak_tx_bps.max(tx_bps);
    }

    pub fn clear(&mut self) {
        self.rx_bps.clear();
        self.tx_bps.clear();
        self.ping_ms.clear();
        self.peak_rx_bps = 0;
        self.peak_tx_bps = 0;
    }

    fn push_capped<T>(buf: &mut VecDeque<T>, item: T) {
        if buf.len() >= MAX_HISTORY {
            buf.pop_front();
        }
        buf.push_back(item);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChartTone {
    Downlink,
    Uplink,
}

impl ChartTone {
    fn color_for_fraction(self, frac: f32) -> Color {
        match self {
            Self::Downlink => {
                if frac >= 0.72 {
                    Color::LightGreen
                } else if frac >= 0.36 {
                    Color::LightCyan
                } else {
                    Color::Cyan
                }
            }
            Self::Uplink => {
                if frac >= 0.72 {
                    Color::LightRed
                } else if frac >= 0.36 {
                    Color::Yellow
                } else {
                    Color::Magenta
                }
            }
        }
    }

    fn header_color(self, p: Palette) -> Color {
        match self {
            Self::Downlink => p.accent,
            Self::Uplink => p.warn,
        }
    }
}

/// Multi-row pure-ASCII area chart for RX or TX throughput.
#[allow(clippy::too_many_arguments)]
pub fn render_throughput_chart(
    frame: &mut Frame,
    area: Rect,
    title: &str,
    current_bps: u64,
    peak_bps: u64,
    total_bytes: u64,
    history: &VecDeque<u64>,
    connected: bool,
    tone: ChartTone,
    p: Palette,
) {
    if area.height < 3 || area.width < 22 {
        return;
    }

    let window_avg = average_u64(history);
    let header_color = tone.header_color(p);
    let cur_str = format_speed(current_bps);
    let pk_str = format_speed(peak_bps);
    let avg_str = format_speed(window_avg);
    let tot_str = format_bytes(total_bytes);

    let mut hdr_spans = vec![
        Span::styled(format!(" {title} "), p.bold(header_color)),
        Span::styled(format!("{cur_str:<10}"), p.bold(p.text)),
    ];
    let used_min = 2 + title.len() + 10;
    if area.width as usize >= used_min + pk_str.len() + 6 {
        hdr_spans.push(Span::styled(" pk:", Style::default().fg(p.dim)));
        hdr_spans.push(Span::styled(pk_str, Style::default().fg(p.muted)));
    }
    if area.width as usize >= used_min + 28 {
        hdr_spans.push(Span::styled(" avg:", Style::default().fg(p.dim)));
        hdr_spans.push(Span::styled(avg_str, Style::default().fg(p.muted)));
    }
    if area.width as usize >= used_min + 42 {
        hdr_spans.push(Span::styled(" tot:", Style::default().fg(p.dim)));
        hdr_spans.push(Span::styled(tot_str, Style::default().fg(p.muted)));
    }

    let body_rows = (area.height as usize).saturating_sub(2);
    let axis_w = 5usize; // e.g. "1.5M|"
    let plot_w = (area.width as usize).saturating_sub(axis_w + 1).max(4);
    let start_idx = history.len().saturating_sub(plot_w);
    let window_max = history
        .iter()
        .skip(start_idx)
        .copied()
        .max()
        .unwrap_or(0)
        .max(current_bps) as f64;
    let ceil_bps = nice_speed_ceiling(window_max);

    let mut lines = Vec::with_capacity(area.height as usize);
    lines.push(Line::from(hdr_spans));

    let pad_cols = plot_w.saturating_sub(history.len() - start_idx);
    let total_steps = body_rows * 4;

    for row in 0..body_rows {
        let row_from_bottom = body_rows - 1 - row;
        let axis_label = if row == 0 {
            format!("{:>4}|", format_axis_speed(ceil_bps))
        } else if body_rows >= 4 && row == body_rows / 2 {
            format!("{:>4}|", format_axis_speed(ceil_bps * 0.5))
        } else {
            "    |".to_string()
        };

        let mut row_spans = vec![Span::styled(axis_label, Style::default().fg(p.dim))];

        if history.is_empty() && !connected && row == body_rows / 2 && plot_w >= 20 {
            let notice = "-- IDLE (CONNECT FOR LIVE GRAPH) --";
            let clipped = if notice.len() > plot_w {
                &notice[..plot_w]
            } else {
                notice
            };
            let left = (plot_w - clipped.len()) / 2;
            let right = plot_w - clipped.len() - left;
            row_spans.push(Span::raw(" ".repeat(left)));
            row_spans.push(Span::styled(clipped, Style::default().fg(p.dim)));
            row_spans.push(Span::raw(" ".repeat(right)));
            lines.push(Line::from(row_spans));
            continue;
        }

        let tier_frac = (row_from_bottom + 1) as f32 / body_rows as f32;
        let row_color = tone.color_for_fraction(tier_frac);

        if pad_cols > 0 {
            row_spans.push(Span::raw(" ".repeat(pad_cols)));
        }

        let mut active_run = String::new();
        for &val_u64 in history.iter().skip(start_idx) {
            let val = val_u64 as f64;
            let norm = (val / ceil_bps).clamp(0.0, 1.0);
            let steps = if val <= 0.0 {
                0
            } else {
                (norm * total_steps as f64)
                    .round()
                    .clamp(1.0, total_steps as f64) as usize
            };
            let base_step = row_from_bottom * 4;
            let diff = steps.saturating_sub(base_step);
            let ch = match diff {
                0 => {
                    if row_from_bottom == 0 && connected {
                        '.'
                    } else {
                        ' '
                    }
                }
                1 => '.',
                2 => ':',
                3 => '*',
                _ => {
                    if row_from_bottom + 1 == body_rows && norm >= 0.90 {
                        '@'
                    } else {
                        '#'
                    }
                }
            };
            active_run.push(ch);
        }

        // Render active columns cleanly (dimmer baseline dots if whole line is flat zero)
        let has_signal = active_run.bytes().any(|b| b != b' ' && b != b'.');
        let style = if has_signal {
            if tier_frac >= 0.72 {
                Style::default().fg(row_color).add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(row_color)
            }
        } else {
            Style::default().fg(p.dim)
        };
        row_spans.push(Span::styled(active_run, style));
        lines.push(Line::from(row_spans));
    }

    lines.push(x_axis_line(plot_w, p));

    frame.render_widget(Paragraph::new(lines).style(p.base_style()), area);
}

/// Multi-row color-coded RTT latency oscilloscope chart.
pub fn render_latency_chart(
    frame: &mut Frame,
    area: Rect,
    history: &VecDeque<Option<u32>>,
    current_ping_ms: i32,
    connected: bool,
    p: Palette,
) {
    if area.height < 3 || area.width < 26 {
        return;
    }

    let body_rows = (area.height as usize).saturating_sub(2);
    let axis_w = 5usize; // e.g. "120m|"
    let plot_w = (area.width as usize).saturating_sub(axis_w + 1).max(4);
    let start_idx = history.len().saturating_sub(plot_w);

    let (min_ms, avg_ms, max_ms, jit_ms) = latency_stats(history, start_idx);
    let ceil_ms = nice_ms_ceiling(max_ms.max(current_ping_ms.max(0) as u32));

    let cur_str = if current_ping_ms >= 0 {
        format!("{current_ping_ms} ms")
    } else {
        "--".to_string()
    };
    let stats_str = if let (Some(mn), Some(av), Some(jt)) = (min_ms, avg_ms, jit_ms) {
        format!("  min:{mn}ms  avg:{av}ms  max:{max_ms}ms  jit:{jt}ms")
    } else {
        "  awaiting RTT samples...".to_string()
    };

    let mut lines = Vec::with_capacity(area.height as usize);
    lines.push(Line::from(vec![
        Span::styled(" ~ LATENCY (RTT)  ", p.bold(p.muted)),
        Span::styled(
            format!("now:{cur_str}"),
            p.bold(p.ping_color(current_ping_ms)),
        ),
        Span::styled(stats_str, Style::default().fg(p.dim)),
    ]));

    let pad_cols = plot_w.saturating_sub(history.len() - start_idx);
    let total_steps = body_rows * 2;

    for row in 0..body_rows {
        let row_from_bottom = body_rows - 1 - row;
        let axis_label = if row == 0 {
            format!("{:>4}|", format_axis_ms(ceil_ms))
        } else if body_rows >= 4 && row == body_rows / 2 {
            format!("{:>4}|", format_axis_ms(ceil_ms / 2))
        } else {
            "    |".to_string()
        };

        let mut row_spans = vec![Span::styled(axis_label, Style::default().fg(p.dim))];
        if pad_cols > 0 {
            row_spans.push(Span::raw(" ".repeat(pad_cols)));
        }

        for &sample in history.iter().skip(start_idx) {
            match sample {
                None => {
                    if row_from_bottom == 0 && connected {
                        row_spans.push(Span::styled("!", Style::default().fg(p.err)));
                    } else {
                        row_spans.push(Span::raw(" "));
                    }
                }
                Some(ms) => {
                    let norm = (ms as f64 / ceil_ms as f64).clamp(0.0, 1.0);
                    let steps = (norm * total_steps as f64)
                        .round()
                        .clamp(1.0, total_steps as f64) as usize;
                    let top_row = (steps - 1) / 2;
                    let sample_color = p.ping_color(ms as i32);

                    if row_from_bottom > top_row {
                        row_spans.push(Span::raw(" "));
                    } else if row_from_bottom == top_row {
                        let dot = if steps.is_multiple_of(2) { "*" } else { "o" };
                        row_spans.push(Span::styled(dot, p.bold(sample_color)));
                    } else {
                        row_spans.push(Span::styled("|", Style::default().fg(sample_color)));
                    }
                }
            }
        }

        lines.push(Line::from(row_spans));
    }

    lines.push(x_axis_line(plot_w, p));

    frame.render_widget(Paragraph::new(lines).style(p.base_style()), area);
}

fn x_axis_line(plot_w: usize, p: Palette) -> Line<'static> {
    let mut x_axis = String::with_capacity(plot_w);
    for col in 0..plot_w {
        let from_right = plot_w - 1 - col;
        if from_right.is_multiple_of(10) {
            x_axis.push('+');
        } else {
            x_axis.push('-');
        }
    }
    Line::from(vec![
        Span::styled("   0+", Style::default().fg(p.dim)),
        Span::styled(x_axis, Style::default().fg(p.dim)),
    ])
}

/// Compact horizontal bar `[########....]` using pure 7-bit ASCII.
pub fn ascii_ratio_bar(ratio: f64, width: usize) -> String {
    let clamped = if ratio.is_finite() {
        ratio.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let filled = (clamped * width as f64).round() as usize;
    let empty = width.saturating_sub(filled);
    format!("[{}{}]", "#".repeat(filled), ".".repeat(empty))
}

fn average_u64(buf: &VecDeque<u64>) -> u64 {
    if buf.is_empty() {
        return 0;
    }
    let sum: u128 = buf.iter().map(|&v| u128::from(v)).sum();
    (sum / buf.len() as u128) as u64
}

fn latency_stats(
    history: &VecDeque<Option<u32>>,
    skip: usize,
) -> (Option<u32>, Option<u32>, u32, Option<u32>) {
    let mut min_v = u32::MAX;
    let mut max_v = 0u32;
    let mut sum = 0u64;
    let mut count = 0u64;
    let mut prev: Option<u32> = None;
    let mut jit_sum = 0u64;
    let mut jit_cnt = 0u64;

    for &item in history.iter().skip(skip) {
        if let Some(ms) = item {
            min_v = min_v.min(ms);
            max_v = max_v.max(ms);
            sum += u64::from(ms);
            count += 1;
            if let Some(p) = prev {
                jit_sum += u64::from(ms.abs_diff(p));
                jit_cnt += 1;
            }
            prev = Some(ms);
        }
    }

    if let Some(avg) = sum.checked_div(count) {
        let jit = jit_sum.checked_div(jit_cnt).unwrap_or(0);
        (Some(min_v), Some(avg as u32), max_v, Some(jit as u32))
    } else {
        (None, None, 0, None)
    }
}

pub fn nice_speed_ceiling(peak_bps: f64) -> f64 {
    const STEPS: &[f64] = &[
        10.0 * 1024.0,
        25.0 * 1024.0,
        50.0 * 1024.0,
        100.0 * 1024.0,
        250.0 * 1024.0,
        500.0 * 1024.0,
        1024.0 * 1024.0,
        2.5 * 1024.0 * 1024.0,
        5.0 * 1024.0 * 1024.0,
        10.0 * 1024.0 * 1024.0,
        25.0 * 1024.0 * 1024.0,
        50.0 * 1024.0 * 1024.0,
        100.0 * 1024.0 * 1024.0,
        250.0 * 1024.0 * 1024.0,
        500.0 * 1024.0 * 1024.0,
        1024.0 * 1024.0 * 1024.0,
    ];
    for &step in STEPS {
        if peak_bps <= step {
            return step;
        }
    }
    peak_bps.max(1024.0 * 1024.0 * 1024.0)
}

pub fn nice_ms_ceiling(peak_ms: u32) -> u32 {
    const STEPS: &[u32] = &[80, 120, 160, 240, 400, 800, 1600];
    for &step in STEPS {
        if peak_ms <= step {
            return step;
        }
    }
    peak_ms
}

fn format_axis_speed(bps: f64) -> String {
    if bps >= 1024.0 * 1024.0 {
        let m = bps / (1024.0 * 1024.0);
        if m >= 10.0 {
            format!("{:.0}M", m)
        } else {
            format!("{:.1}M", m)
        }
    } else {
        let k = (bps / 1024.0).round();
        format!("{:.0}K", k)
    }
}

fn format_axis_ms(ms: u32) -> String {
    if ms >= 1000 {
        format!("{}s", ms / 1000)
    } else {
        format!("{ms}m")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ceilings_step_predictably() {
        assert_eq!(nice_speed_ceiling(0.0), 10.0 * 1024.0);
        assert_eq!(nice_speed_ceiling(300.0 * 1024.0), 500.0 * 1024.0);
        assert_eq!(nice_ms_ceiling(46), 80);
        assert_eq!(nice_ms_ceiling(135), 160);
    }

    #[test]
    fn ratio_bar_is_pure_ascii_and_exact_width() {
        let bar = ascii_ratio_bar(0.5, 10);
        assert_eq!(bar, "[#####.....]");
        assert!(bar.is_ascii());
    }
}
