mod actions;
mod input;

use std::sync::Arc;
use std::time::{Duration, Instant};

use crossterm::event::{Event, KeyEventKind};
use ratatui::DefaultTerminal;
use simplevpn_core::auth::{KeyEntry, KeyVerifyResult, is_admin_key};
use simplevpn_core::config::{ClientConfig, TunnelMode};
use simplevpn_core::ipc::{StatusMessage, TunnelState};
use tokio::sync::mpsc;

use crate::services::admin_api::AdminApiClient;
use crate::services::tunnel_client::{BackendMode, TunnelClient};
use crate::ui::charts::TelemetryHistory;
use crate::ui::{self, HitMap, sanitize_ascii};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Dashboard,
    Admin,
    Settings,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InputFocus {
    None,
    SettingsAccessKey,
    SettingsEndpoint,
    SettingsCustomApps,
    AdminNewKey,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UiAction {
    SwitchTab(Tab),
    ClearCharts,
    ToggleConnect,
    RequestElevation,
    SetMode(TunnelMode),
    FocusInput(InputFocus),
    SelectSettingsRow(usize, bool),
    SaveAccessKey,
    SaveEndpoint,
    ResetEndpoint,
    SaveCustomApps,
    CopyText(String),
    AdminRefresh,
    AdminCreateKey,
    AdminToggleKey(String, bool),
    AdminDeleteKey(String),
    SelectKeyRow(usize),
    Quit,
}

#[derive(Debug)]
pub enum AppEvent {
    Term(Event),
    StatusPolled((StatusMessage, BackendMode)),
    KeyVerified(String, Option<KeyVerifyResult>),
    AdminKeysLoaded(Result<Vec<KeyEntry>, String>),
    AdminKeyCreated(Result<KeyEntry, String>),
    AdminKeyMutated(Result<(), String>),
}

/// Pure-ASCII Terminal UI state controller and async event coordinator.
pub struct App {
    pub config: ClientConfig,
    pub active_tab: Tab,
    pub input_focus: InputFocus,
    pub settings_row: usize,
    pub tunnel_client: Arc<TunnelClient>,
    pub admin_api: AdminApiClient,
    pub backend_mode: BackendMode,
    pub status: StatusMessage,
    pub telemetry: TelemetryHistory,
    pub connected_since: Option<Instant>,
    pub is_admin: bool,
    pub key_display_name: String,

    pub draft_key: String,
    pub draft_endpoint: String,
    pub draft_custom_apps: String,
    pub settings_feedback: Option<(bool, String)>,

    pub keys: Vec<KeyEntry>,
    pub selected_key_idx: usize,
    pub new_key_name: String,
    pub last_created_key: Option<String>,
    pub admin_loading: bool,
    pub admin_feedback: Option<(bool, String)>,

    pub should_quit: bool,
    pub(super) tx: mpsc::UnboundedSender<AppEvent>,
}

impl App {
    pub fn new(tx: mpsc::UnboundedSender<AppEvent>) -> Self {
        let config = ClientConfig::load_or_create();
        let is_admin = is_admin_key(&config.access_key, config.admin_master_key.as_deref());
        let key_display_name = config.key_name.clone();

        let mut admin_api = AdminApiClient::new();
        admin_api.configure(&config.server_endpoint, &config.access_key);

        let draft_key = config.access_key.clone();
        let draft_endpoint = config.server_endpoint.clone();
        let draft_custom_apps = config.custom_apps.join(", ");
        let status = StatusMessage::disconnected(&config.server_endpoint, config.mode);

        Self {
            config,
            active_tab: Tab::Dashboard,
            input_focus: InputFocus::None,
            settings_row: 0,
            tunnel_client: Arc::new(TunnelClient::new()),
            admin_api,
            backend_mode: BackendMode::NeedsElevation,
            status,
            telemetry: TelemetryHistory::default(),
            connected_since: None,
            is_admin,
            key_display_name,
            draft_key,
            draft_endpoint,
            draft_custom_apps,
            settings_feedback: None,
            keys: Vec::new(),
            selected_key_idx: 0,
            new_key_name: String::new(),
            last_created_key: None,
            admin_loading: false,
            admin_feedback: None,
            should_quit: false,
            tx,
        }
    }

    pub async fn run(terminal: &mut DefaultTerminal) -> std::io::Result<()> {
        let (tx, mut rx) = mpsc::unbounded_channel();
        let mut app = Self::new(tx.clone());

        let term_tx = tx.clone();
        std::thread::Builder::new()
            .name("simplevpn-tui-input".to_string())
            .spawn(move || {
                while let Ok(ev) = crossterm::event::read() {
                    if term_tx.send(AppEvent::Term(ev)).is_err() {
                        break;
                    }
                }
            })?;

        app.spawn_status_poll();
        app.spawn_verify_key();

        let mut hits = HitMap::default();
        let mut last_poll = Instant::now();

        while !app.should_quit {
            terminal.draw(|frame| ui::draw(frame, &app, &mut hits))?;

            let poll_interval = match app.status.state {
                TunnelState::Connected | TunnelState::Connecting => Duration::from_millis(500),
                _ => Duration::from_millis(2000),
            };
            let sleep_dur = poll_interval.saturating_sub(last_poll.elapsed());

            tokio::select! {
                Some(ev) = rx.recv() => {
                    app.handle_event(ev, &hits);
                    while let Ok(more) = rx.try_recv() {
                        app.handle_event(more, &hits);
                        if app.should_quit {
                            break;
                        }
                    }
                }
                _ = tokio::time::sleep(sleep_dur) => {
                    last_poll = Instant::now();
                    app.spawn_status_poll();
                }
            }
        }

        app.tunnel_client.shutdown_direct().await;
        Ok(())
    }

    fn handle_event(&mut self, event: AppEvent, hits: &HitMap) {
        match event {
            AppEvent::Term(ev) => match ev {
                Event::Key(key) if key.kind == KeyEventKind::Press => self.handle_key(key),
                Event::Mouse(mouse) => self.handle_mouse(mouse, hits),
                Event::Paste(text) => self.insert_into_focused(&text),
                _ => {}
            },
            AppEvent::StatusPolled((st, backend)) => {
                let was_connected = self.status.state == TunnelState::Connected;
                self.backend_mode = backend;
                if st.state == TunnelState::Connected {
                    if self.connected_since.is_none() {
                        self.connected_since = Some(Instant::now());
                    }
                    self.telemetry
                        .record(st.rx_speed_bps, st.tx_speed_bps, st.ping_ms);
                } else {
                    self.connected_since = None;
                }
                self.status = st;
                if !was_connected && self.status.state == TunnelState::Connected {
                    self.spawn_verify_key();
                    if self.active_tab == Tab::Admin && self.is_admin {
                        self.spawn_admin_refresh();
                    }
                }
            }
            AppEvent::KeyVerified(checked_key, Some(res)) => {
                if self.config.access_key.trim() == checked_key {
                    self.is_admin = res.is_admin
                        || is_admin_key(&checked_key, self.config.admin_master_key.as_deref());
                    let resolved = if !res.description.trim().is_empty() {
                        res.description
                    } else {
                        res.name
                    };
                    if !resolved.trim().is_empty() {
                        self.key_display_name = resolved.clone();
                        self.config.key_name = resolved;
                        let _ = self.config.save();
                    }
                    if !self.is_admin && self.active_tab == Tab::Admin {
                        self.active_tab = Tab::Dashboard;
                    }
                }
            }
            AppEvent::KeyVerified(_, None) => {}
            AppEvent::AdminKeysLoaded(Ok(list)) => {
                self.admin_loading = false;
                self.keys = list;
                if self.selected_key_idx >= self.keys.len() {
                    self.selected_key_idx = self.keys.len().saturating_sub(1);
                }
            }
            AppEvent::AdminKeysLoaded(Err(err)) => {
                self.admin_loading = false;
                self.admin_feedback = Some((true, err));
            }
            AppEvent::AdminKeyCreated(Ok(entry)) => {
                self.admin_loading = false;
                self.new_key_name.clear();
                self.input_focus = InputFocus::None;
                self.last_created_key = Some(entry.key.clone());
                self.copy_to_clipboard(&entry.key);
                self.admin_feedback = Some((
                    false,
                    format!(
                        "Created key for {} (copied)",
                        sanitize_ascii(entry.display_name())
                    ),
                ));
                self.spawn_admin_refresh();
            }
            AppEvent::AdminKeyCreated(Err(err)) => {
                self.admin_loading = false;
                self.admin_feedback = Some((true, err));
            }
            AppEvent::AdminKeyMutated(Ok(())) => {
                self.spawn_admin_refresh();
            }
            AppEvent::AdminKeyMutated(Err(err)) => {
                self.admin_feedback = Some((true, err));
            }
        }
    }

    pub fn ascii_role_badge(&self) -> String {
        if self.config.access_key.trim().is_empty() {
            return "NO KEY".to_string();
        }
        let clean = sanitize_ascii(&self.key_display_name);
        let trimmed = clean.trim();
        if !trimmed.is_empty() && !trimmed.contains('?') {
            return trimmed.to_ascii_uppercase();
        }
        if self.is_admin {
            "ADMIN".to_string()
        } else {
            "USER".to_string()
        }
    }

    pub fn ascii_status_detail(&self) -> String {
        match self.status.state {
            TunnelState::Connected => format!(
                "Tunnel active -> {}",
                sanitize_ascii(&self.config.server_endpoint)
            ),
            TunnelState::Connecting => "Exchanging handshake and configuring Wintun...".to_string(),
            TunnelState::Faulted => {
                if self.status.detail.is_empty() {
                    "Connection failed.".to_string()
                } else {
                    sanitize_ascii(&self.status.detail)
                }
            }
            TunnelState::Disconnected => "Standby. Press [Enter] to connect.".to_string(),
        }
    }

    pub fn duration_text(&self) -> String {
        let secs = self
            .connected_since
            .map(|t| t.elapsed().as_secs())
            .unwrap_or(0);
        let h = secs / 3600;
        let m = (secs % 3600) / 60;
        let s = secs % 60;
        format!("{h:02}:{m:02}:{s:02}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ascii_role_badge_returns_pure_7bit_ascii() {
        let (tx, _rx) = mpsc::unbounded_channel();
        let mut app = App::new(tx);

        app.config.access_key = String::new();
        assert_eq!(app.ascii_role_badge(), "NO KEY");

        app.config.access_key = "pr4da-master-test".to_string();
        app.is_admin = true;
        app.key_display_name = "QUẢN TRỊ VIÊN".to_string();
        let badge = app.ascii_role_badge();
        assert_eq!(badge, "ADMIN");
        assert!(badge.is_ascii());

        app.key_display_name = "Alex".to_string();
        assert_eq!(app.ascii_role_badge(), "ALEX");
    }

    #[test]
    fn hit_map_returns_topmost_matching_action() {
        let mut hits = HitMap::default();
        hits.push(
            ratatui::layout::Rect::new(0, 0, 20, 5),
            UiAction::SwitchTab(Tab::Dashboard),
        );
        hits.push(
            ratatui::layout::Rect::new(5, 1, 8, 1),
            UiAction::ToggleConnect,
        );
        assert_eq!(hits.hit_test(7, 1), Some(UiAction::ToggleConnect));
        assert_eq!(
            hits.hit_test(1, 1),
            Some(UiAction::SwitchTab(Tab::Dashboard))
        );
        assert_eq!(hits.hit_test(30, 10), None);
    }

    #[test]
    fn rendered_tabs_contain_only_pure_ascii_cells_wide_and_narrow() {
        use ratatui::Terminal;
        use ratatui::backend::TestBackend;
        use simplevpn_core::auth::KeyEntry;

        let (tx, _rx) = mpsc::unbounded_channel();
        let mut app = App::new(tx);
        app.is_admin = true;
        app.config.access_key = "pr4da-master-test".to_string();
        app.status.state = TunnelState::Connected;
        app.status.ping_ms = 46;
        app.status.rx_speed_bps = 842_000;
        app.status.tx_speed_bps = 128_000;
        app.status.rx_bytes = 61_300;
        app.status.tx_bytes = 48_900;
        for i in 0..30 {
            app.telemetry.record(
                i * 35_000,
                i * 7_500,
                if i % 9 == 0 {
                    -1
                } else {
                    38 + ((i % 7) as i32) * 14
                },
            );
        }
        app.keys.push(KeyEntry {
            id: "k1".to_string(),
            name: "Hoang_Test".to_string(),
            description: "Hoang_Test".to_string(),
            role: "user".to_string(),
            key: "abc123def456".to_string(),
            status: "active".to_string(),
            active: true,
            created_at: Default::default(),
            last_seen_at: Default::default(),
            expires_at: None,
            bytes_used: 2048,
            rx_bytes: 1024,
            tx_bytes: 1024,
            is_online: true,
        });

        let mut hits = HitMap::default();
        for (w, h) in [(112, 30), (90, 24), (64, 20)] {
            for tab in [Tab::Dashboard, Tab::Admin, Tab::Settings] {
                app.active_tab = tab;
                let backend = TestBackend::new(w, h);
                let mut terminal = Terminal::new(backend).unwrap();
                terminal
                    .draw(|frame| ui::draw(frame, &app, &mut hits))
                    .unwrap();

                let buf = terminal.backend().buffer();
                for y in 0..buf.area.height {
                    for x in 0..buf.area.width {
                        let sym = buf[(x, y)].symbol();
                        assert!(
                            sym.is_ascii(),
                            "non-ASCII cell '{sym}' found at ({x}, {y}) on tab {tab:?} ({w}x{h})"
                        );
                    }
                }
            }
        }
    }
}
