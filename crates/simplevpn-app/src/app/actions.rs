use std::sync::Arc;
use std::time::Duration;

use simplevpn_core::auth::is_admin_key;
use simplevpn_core::config::{ClientConfig, DEFAULT_SERVER_ENDPOINT};
use simplevpn_core::ipc::TunnelState;

use crate::services::tunnel_client::{BackendMode, request_service_or_app_elevation};

use super::{App, AppEvent, InputFocus, Tab, UiAction};

impl App {
    pub(super) fn perform_action(&mut self, action: UiAction) {
        match action {
            UiAction::Quit => {
                self.should_quit = true;
            }
            UiAction::SwitchTab(tab) => {
                self.cancel_input_edit();
                if tab == Tab::Admin && !self.is_admin {
                    self.active_tab = Tab::Dashboard;
                    return;
                }
                self.active_tab = tab;
                if tab == Tab::Admin && self.is_admin {
                    self.spawn_admin_refresh();
                }
            }
            UiAction::ClearCharts => {
                self.telemetry.clear();
            }
            UiAction::ToggleConnect => {
                if matches!(
                    self.status.state,
                    TunnelState::Connected | TunnelState::Connecting
                ) {
                    let client = Arc::clone(&self.tunnel_client);
                    let cfg = self.config.clone();
                    let tx = self.tx.clone();
                    tokio::spawn(async move {
                        let res = client.disconnect(&cfg).await;
                        let _ = tx.send(AppEvent::StatusPolled(res));
                    });
                } else {
                    if self.config.access_key.trim().is_empty() {
                        self.settings_feedback = Some((
                            true,
                            "Please enter an Access Key before connecting.".to_string(),
                        ));
                        self.active_tab = Tab::Settings;
                        self.settings_row = 0;
                        self.input_focus = InputFocus::SettingsAccessKey;
                        return;
                    }
                    self.status.state = TunnelState::Connecting;
                    self.status.detail = "Connecting...".to_string();
                    self.status.error = None;
                    let client = Arc::clone(&self.tunnel_client);
                    let cfg = self.config.clone();
                    let tx = self.tx.clone();
                    tokio::spawn(async move {
                        let res = client.connect(cfg).await;
                        let _ = tx.send(AppEvent::StatusPolled(res));
                    });
                }
            }
            UiAction::RequestElevation => {
                let client = Arc::clone(&self.tunnel_client);
                let cfg = self.config.clone();
                let tx = self.tx.clone();
                tokio::spawn(async move {
                    if tokio::task::spawn_blocking(request_service_or_app_elevation)
                        .await
                        .unwrap_or(false)
                    {
                        for _ in 0..15 {
                            tokio::time::sleep(Duration::from_millis(200)).await;
                            let res = client.get_status(&cfg).await;
                            if res.1 == BackendMode::PipeService {
                                let _ = tx.send(AppEvent::StatusPolled(res));
                                return;
                            }
                        }
                    }
                    let res = client.get_status(&cfg).await;
                    let _ = tx.send(AppEvent::StatusPolled(res));
                });
            }
            UiAction::SetMode(mode) => {
                if self.config.mode != mode {
                    self.config.mode = mode;
                    let _ = self.config.save();
                    self.spawn_push_config();
                }
            }
            UiAction::FocusInput(focus) => {
                self.input_focus = focus;
            }
            UiAction::SelectSettingsRow(row, can_edit) => {
                self.settings_row = row.min(2);
                self.input_focus = match self.settings_row {
                    0 if can_edit => InputFocus::SettingsAccessKey,
                    1 if can_edit => InputFocus::SettingsEndpoint,
                    2 => InputFocus::SettingsCustomApps,
                    _ => {
                        self.settings_feedback = Some((
                            true,
                            "Disconnect VPN before editing Access Key or Endpoint.".to_string(),
                        ));
                        InputFocus::None
                    }
                };
            }
            UiAction::SaveAccessKey => self.save_access_key(),
            UiAction::SaveEndpoint => self.save_endpoint(),
            UiAction::ResetEndpoint => self.reset_endpoint(),
            UiAction::SaveCustomApps => self.save_custom_apps(),
            UiAction::CopyText(text_val) => {
                if !text_val.trim().is_empty() {
                    self.copy_to_clipboard(&text_val);
                    if self.active_tab == Tab::Admin {
                        self.admin_feedback = Some((false, "Copied to clipboard.".to_string()));
                    } else {
                        self.settings_feedback = Some((false, "Copied to clipboard.".to_string()));
                    }
                }
            }
            UiAction::AdminRefresh => self.spawn_admin_refresh(),
            UiAction::AdminCreateKey => self.create_admin_key(),
            UiAction::AdminToggleKey(id, next_active) => {
                let api = self.admin_api.clone();
                let tx = self.tx.clone();
                tokio::spawn(async move {
                    let res = api.toggle_key(&id, next_active).await;
                    let _ = tx.send(AppEvent::AdminKeyMutated(res));
                });
            }
            UiAction::AdminDeleteKey(id) => {
                let api = self.admin_api.clone();
                let tx = self.tx.clone();
                tokio::spawn(async move {
                    let res = api.delete_key(&id).await;
                    let _ = tx.send(AppEvent::AdminKeyMutated(res));
                });
            }
            UiAction::SelectKeyRow(idx) => {
                if idx < self.keys.len() {
                    self.selected_key_idx = idx;
                }
            }
        }
    }

    pub(super) fn can_edit_network_settings(&self) -> bool {
        !matches!(
            self.status.state,
            TunnelState::Connected | TunnelState::Connecting
        )
    }

    pub(super) fn save_access_key(&mut self) {
        if !self.can_edit_network_settings() {
            self.settings_feedback =
                Some((true, "Disconnect before changing Access Key.".to_string()));
            return;
        }
        let cleaned = self.draft_key.trim().to_string();
        if cleaned.is_empty() {
            self.settings_feedback = Some((true, "Access Key cannot be empty.".to_string()));
            return;
        }
        self.config.access_key = cleaned;
        self.config.sanitize_admin_flag();
        self.is_admin = is_admin_key(
            &self.config.access_key,
            self.config.admin_master_key.as_deref(),
        );
        if !self.is_admin && self.active_tab == Tab::Admin {
            self.active_tab = Tab::Dashboard;
        }
        self.persist_network_config("Access Key saved.");
        self.spawn_verify_key();
    }

    pub(super) fn save_endpoint(&mut self) {
        if !self.can_edit_network_settings() {
            self.settings_feedback =
                Some((true, "Disconnect before changing Endpoint.".to_string()));
            return;
        }
        let cleaned = self.draft_endpoint.trim().to_string();
        if ClientConfig::validate_endpoint(&cleaned).is_err() {
            self.settings_feedback = Some((
                true,
                format!("Invalid endpoint. Expected host:port (e.g. {DEFAULT_SERVER_ENDPOINT})"),
            ));
            return;
        }
        self.config.server_endpoint = cleaned;
        self.persist_network_config("Server endpoint saved.");
    }

    pub(super) fn reset_endpoint(&mut self) {
        if !self.can_edit_network_settings() {
            self.settings_feedback =
                Some((true, "Disconnect before changing Endpoint.".to_string()));
            return;
        }
        self.draft_endpoint = DEFAULT_SERVER_ENDPOINT.to_string();
        self.config.server_endpoint = DEFAULT_SERVER_ENDPOINT.to_string();
        self.persist_network_config("Restored default endpoint.");
    }

    fn persist_network_config(&mut self, feedback: &str) {
        let _ = self.config.save();
        self.admin_api
            .configure(&self.config.server_endpoint, &self.config.access_key);
        self.input_focus = InputFocus::None;
        self.settings_feedback = Some((false, feedback.to_string()));
        self.spawn_push_config();
    }

    pub(super) fn save_custom_apps(&mut self) {
        let apps: Vec<String> = self
            .draft_custom_apps
            .split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToString::to_string)
            .collect();
        self.config.custom_apps = apps;
        let _ = self.config.save();
        self.input_focus = InputFocus::None;
        self.settings_feedback = Some((false, "Custom apps list saved.".to_string()));
        self.spawn_push_config();
    }

    pub(super) fn create_admin_key(&mut self) {
        let name = self.new_key_name.trim().to_string();
        if name.is_empty() {
            self.admin_feedback = Some((true, "Please enter a friend name / label.".to_string()));
            return;
        }
        self.admin_loading = true;
        self.admin_feedback = None;
        let api = self.admin_api.clone();
        let tx = self.tx.clone();
        tokio::spawn(async move {
            let res = api.create_key(&name, 30).await;
            let _ = tx.send(AppEvent::AdminKeyCreated(res));
        });
    }

    pub(super) fn spawn_admin_refresh(&mut self) {
        self.admin_loading = true;
        self.admin_feedback = None;
        let api = self.admin_api.clone();
        let tx = self.tx.clone();
        tokio::spawn(async move {
            let res = api.get_keys().await;
            let _ = tx.send(AppEvent::AdminKeysLoaded(res));
        });
    }

    pub(super) fn spawn_status_poll(&self) {
        let client = Arc::clone(&self.tunnel_client);
        let cfg = self.config.clone();
        let tx = self.tx.clone();
        tokio::spawn(async move {
            let res = client.get_status(&cfg).await;
            let _ = tx.send(AppEvent::StatusPolled(res));
        });
    }

    fn spawn_push_config(&self) {
        let client = Arc::clone(&self.tunnel_client);
        let cfg = self.config.clone();
        let tx = self.tx.clone();
        tokio::spawn(async move {
            client.update_config(cfg.clone()).await;
            let res = client.get_status(&cfg).await;
            let _ = tx.send(AppEvent::StatusPolled(res));
        });
    }

    pub(super) fn spawn_verify_key(&self) {
        let key = self.config.access_key.trim().to_string();
        if key.is_empty() {
            return;
        }
        let api = self.admin_api.clone();
        let tx = self.tx.clone();
        tokio::spawn(async move {
            let res = api.verify_key(&key).await;
            let _ = tx.send(AppEvent::KeyVerified(key, res));
        });
    }

    pub(super) fn copy_to_clipboard(&self, content: &str) {
        if let Ok(mut cb) = arboard::Clipboard::new() {
            let _ = cb.set_text(content.to_string());
        }
    }
}
