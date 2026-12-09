use crate::utils::window_manager::WindowManager;
use clash_ultra_logging::{Type, logging};
use serde_json::json;
use smartstring::alias::String;

use tauri::Emitter as _;

#[derive(Debug)]
pub enum FrontendEvent<'a> {
    RefreshClash,
    RefreshProxy,
    RefreshUltraConfig,
    NoticeMessage { status: &'a str, message: String },
    ProfileChanged { current_profile_id: &'a String },
    TimerUpdated { profile_index: &'a String },
    ProfileUpdateStarted { uid: &'a String },
    ProfileUpdateCompleted { uid: &'a String },
}

#[derive(Debug)]
pub struct NotificationSystem {}

impl NotificationSystem {
    fn serialize_event(event: FrontendEvent) -> (&'static str, Result<serde_json::Value, serde_json::Error>) {
        match event {
            FrontendEvent::RefreshProxy => ("ultra://refresh-proxy-config", Ok(serde_json::Value::Null)),
            FrontendEvent::RefreshClash => ("ultra://refresh-clash-config", Ok(json!("yes"))),
            FrontendEvent::RefreshUltraConfig => ("ultra://refresh-ultra-config", Ok(json!("yes"))),
            FrontendEvent::NoticeMessage { status, message } => {
                ("ultra://notice-message", serde_json::to_value((status, message)))
            }
            FrontendEvent::ProfileChanged { current_profile_id } => ("profile-changed", Ok(json!(current_profile_id))),
            FrontendEvent::TimerUpdated { profile_index } => ("ultra://timer-updated", Ok(json!(profile_index))),
            FrontendEvent::ProfileUpdateStarted { uid } => ("profile-update-started", Ok(json!({ "uid": uid }))),
            FrontendEvent::ProfileUpdateCompleted { uid } => ("profile-update-completed", Ok(json!({ "uid": uid }))),
        }
    }

    pub(crate) fn send_event(event: FrontendEvent) {
        let (event_name, Ok(payload)) = Self::serialize_event(event) else {
            return;
        };
        // Tauri holds its webview registry lock during emit. Never hold that lock
        // on a worker while Wry is waiting for the UI thread to evaluate JS.
        if let Err(e) = super::handle::Handle::app_handle().run_on_main_thread(move || {
            if let Some(window) = WindowManager::get_main_window() {
                if let Err(e) = window.emit(event_name, payload) {
                    logging!(warn, Type::Frontend, "Event emit failed: {}", e);
                }
            }
        }) {
            logging!(warn, Type::Frontend, "Event dispatch failed: {}", e);
        }
    }
}
