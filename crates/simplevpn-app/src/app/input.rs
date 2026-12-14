use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use simplevpn_core::config::TunnelMode;

use crate::services::tunnel_client::BackendMode;
use crate::ui::HitMap;

use super::{App, InputFocus, Tab, UiAction};

impl App {
    pub(super) fn handle_mouse(&mut self, mouse: MouseEvent, hits: &HitMap) {
        match mouse.kind {
            MouseEventKind::Down(MouseButton::Left) => {
                if let Some(action) = hits.hit_test(mouse.column, mouse.row) {
                    self.perform_action(action);
                } else {
                    self.cancel_input_edit();
                }
            }
            MouseEventKind::ScrollDown
                if self.active_tab == Tab::Admin && !self.keys.is_empty() =>
            {
                self.selected_key_idx = (self.selected_key_idx + 1).min(self.keys.len() - 1);
            }
            MouseEventKind::ScrollUp if self.active_tab == Tab::Admin => {
                self.selected_key_idx = self.selected_key_idx.saturating_sub(1);
            }
            _ => {}
        }
    }

    pub(super) fn handle_key(&mut self, key: KeyEvent) {
        if key.modifiers.contains(KeyModifiers::CONTROL) && matches!(key.code, KeyCode::Char('c')) {
            self.should_quit = true;
            return;
        }

        if self.input_focus != InputFocus::None {
            self.handle_focused_key(key);
            return;
        }

        match key.code {
            KeyCode::Char('q') | KeyCode::Char('Q') | KeyCode::Esc => {
                self.should_quit = true;
            }
            KeyCode::Char('1') => self.perform_action(UiAction::SwitchTab(Tab::Dashboard)),
            KeyCode::Char('2') if self.is_admin => {
                self.perform_action(UiAction::SwitchTab(Tab::Admin))
            }
            KeyCode::Char('3') => self.perform_action(UiAction::SwitchTab(Tab::Settings)),

            // Dashboard shortcuts
            KeyCode::Char('c') | KeyCode::Char('C') if self.active_tab == Tab::Dashboard => {
                self.perform_action(UiAction::ClearCharts);
            }
            KeyCode::Char('m') | KeyCode::Char('M') if self.active_tab == Tab::Dashboard => {
                let next = if self.config.mode == TunnelMode::FullTunnel {
                    TunnelMode::CustomApp
                } else {
                    TunnelMode::FullTunnel
                };
                self.perform_action(UiAction::SetMode(next));
            }
            KeyCode::Char('e') | KeyCode::Char('E')
                if self.active_tab == Tab::Dashboard
                    && self.backend_mode == BackendMode::NeedsElevation =>
            {
                self.perform_action(UiAction::RequestElevation);
            }
            KeyCode::Enter | KeyCode::Char(' ') if self.active_tab == Tab::Dashboard => {
                self.perform_action(UiAction::ToggleConnect);
            }

            // Settings navigation & actions
            KeyCode::Up if self.active_tab == Tab::Settings => {
                self.settings_row = self.settings_row.saturating_sub(1);
            }
            KeyCode::Down | KeyCode::Tab if self.active_tab == Tab::Settings => {
                self.settings_row = (self.settings_row + 1) % 3;
            }
            KeyCode::Enter if self.active_tab == Tab::Settings => {
                let can_edit = self.can_edit_network_settings();
                self.perform_action(UiAction::SelectSettingsRow(self.settings_row, can_edit));
            }
            KeyCode::Char('c') | KeyCode::Char('C') if self.active_tab == Tab::Settings => {
                let k = self.config.access_key.clone();
                self.perform_action(UiAction::CopyText(k));
            }
            KeyCode::Char('d') | KeyCode::Char('D') if self.active_tab == Tab::Settings => {
                self.perform_action(UiAction::ResetEndpoint);
            }

            // Admin navigation & actions
            KeyCode::Char('r') | KeyCode::Char('R') if self.active_tab == Tab::Admin => {
                self.perform_action(UiAction::AdminRefresh);
            }
            KeyCode::Char('n') | KeyCode::Char('N') if self.active_tab == Tab::Admin => {
                self.input_focus = InputFocus::AdminNewKey;
            }
            KeyCode::Up if self.active_tab == Tab::Admin => {
                self.selected_key_idx = self.selected_key_idx.saturating_sub(1);
            }
            KeyCode::Down if self.active_tab == Tab::Admin && !self.keys.is_empty() => {
                self.selected_key_idx = (self.selected_key_idx + 1).min(self.keys.len() - 1);
            }
            KeyCode::Char('c') | KeyCode::Char('C') if self.active_tab == Tab::Admin => {
                if let Some(entry) = self.keys.get(self.selected_key_idx) {
                    let k = entry.key.clone();
                    self.perform_action(UiAction::CopyText(k));
                }
            }
            KeyCode::Char('l') | KeyCode::Char('L') if self.active_tab == Tab::Admin => {
                if let Some(entry) = self.keys.get(self.selected_key_idx)
                    && entry.can_modify()
                {
                    let id = entry.id.clone();
                    let next = !entry.active;
                    self.perform_action(UiAction::AdminToggleKey(id, next));
                }
            }
            KeyCode::Char('x') | KeyCode::Char('X') if self.active_tab == Tab::Admin => {
                if let Some(entry) = self.keys.get(self.selected_key_idx)
                    && entry.can_modify()
                {
                    let id = entry.id.clone();
                    self.perform_action(UiAction::AdminDeleteKey(id));
                }
            }
            _ => {}
        }
    }

    fn handle_focused_key(&mut self, key: KeyEvent) {
        if key.modifiers.contains(KeyModifiers::CONTROL)
            && matches!(key.code, KeyCode::Char('v') | KeyCode::Char('V'))
        {
            if let Ok(mut cb) = arboard::Clipboard::new()
                && let Ok(text) = cb.get_text()
            {
                self.insert_into_focused(&text);
            }
            return;
        }

        match key.code {
            KeyCode::Esc => {
                self.cancel_input_edit();
            }
            KeyCode::Tab => {
                self.cancel_input_edit();
                if self.active_tab == Tab::Settings {
                    self.settings_row = (self.settings_row + 1) % 3;
                }
            }
            KeyCode::Enter => {
                self.commit_focused_input();
            }
            KeyCode::Backspace => {
                self.pop_focused_char();
            }
            KeyCode::Char(c) if !key.modifiers.contains(KeyModifiers::CONTROL) => {
                self.push_focused_char(c);
            }
            _ => {}
        }
    }

    pub(super) fn cancel_input_edit(&mut self) {
        match self.input_focus {
            InputFocus::SettingsAccessKey => self.draft_key = self.config.access_key.clone(),
            InputFocus::SettingsEndpoint => {
                self.draft_endpoint = self.config.server_endpoint.clone();
            }
            InputFocus::SettingsCustomApps => {
                self.draft_custom_apps = self.config.custom_apps.join(", ");
            }
            InputFocus::AdminNewKey | InputFocus::None => {}
        }
        self.input_focus = InputFocus::None;
    }

    fn focused_buffer_mut(&mut self) -> Option<&mut String> {
        match self.input_focus {
            InputFocus::SettingsAccessKey if self.can_edit_network_settings() => {
                Some(&mut self.draft_key)
            }
            InputFocus::SettingsEndpoint if self.can_edit_network_settings() => {
                Some(&mut self.draft_endpoint)
            }
            InputFocus::SettingsCustomApps => Some(&mut self.draft_custom_apps),
            InputFocus::AdminNewKey => Some(&mut self.new_key_name),
            _ => None,
        }
    }

    fn push_focused_char(&mut self, c: char) {
        if let Some(buf) = self.focused_buffer_mut() {
            buf.push(c);
        }
    }

    fn pop_focused_char(&mut self) {
        if let Some(buf) = self.focused_buffer_mut() {
            buf.pop();
        }
    }

    pub(super) fn insert_into_focused(&mut self, s: &str) {
        let cleaned: String = s.chars().filter(|c| !c.is_control()).collect();
        if let Some(buf) = self.focused_buffer_mut() {
            buf.push_str(&cleaned);
        }
    }

    fn commit_focused_input(&mut self) {
        match self.input_focus {
            InputFocus::SettingsAccessKey => self.save_access_key(),
            InputFocus::SettingsEndpoint => self.save_endpoint(),
            InputFocus::SettingsCustomApps => self.save_custom_apps(),
            InputFocus::AdminNewKey => self.create_admin_key(),
            InputFocus::None => {}
        }
    }
}
