mod app;
mod services;
mod ui;

use std::fs::{self, OpenOptions};
use std::io;

use crossterm::event::{
    DisableBracketedPaste, DisableMouseCapture, EnableBracketedPaste, EnableMouseCapture,
};
use crossterm::execute;
use crossterm::terminal::SetTitle;
use simplevpn_core::config::ClientConfig;
use simplevpn_tunnel::privilege::disable_console_quick_edit;

use crate::app::App;

struct TerminalGuard;

impl Drop for TerminalGuard {
    fn drop(&mut self) {
        let mut stdout = io::stdout();
        let _ = execute!(stdout, DisableMouseCapture, DisableBracketedPaste);
        let _ = ratatui::try_restore();
    }
}

fn init_file_logging() {
    let log_dir = ClientConfig::config_dir();
    let _ = fs::create_dir_all(&log_dir);
    let log_path = log_dir.join("app.log");
    if let Ok(file) = OpenOptions::new().create(true).append(true).open(log_path) {
        let _ = tracing_subscriber::fmt()
            .with_ansi(false)
            .with_writer(file)
            .with_env_filter(
                tracing_subscriber::EnvFilter::try_from_default_env()
                    .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
            )
            .try_init();
    }
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    disable_console_quick_edit();
    init_file_logging();

    let mut terminal = ratatui::try_init()?;
    let _guard = TerminalGuard;

    execute!(
        io::stdout(),
        EnableMouseCapture,
        EnableBracketedPaste,
        SetTitle(format!(
            "simpleVPN v{} - Pure ASCII TUI",
            env!("CARGO_PKG_VERSION")
        ))
    )?;

    Ok(App::run(&mut terminal).await?)
}
