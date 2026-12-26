//! OHOS-only stand-in for the `eframe` crate.
//!
//! Upstream `StencilApp` is an `eframe::App` whose `raw_input_hook` / `logic` / `ui` / `save` /
//! `on_exit` / `clear_color` are driven directly by the OHOS adapter's render thread. The real
//! eframe pulls in `winit` (no OpenHarmony backend), so this shim exposes only the API surface
//! upstream actually references, with no windowing dependency.
#![allow(dead_code)]

pub use egui;
pub use egui_wgpu;
pub use wgpu;

use egui::{Context, RawInput, Ui};
use raw_window_handle::HandleError;

/// Minimal `eframe::Frame`. `set_ui_language` forwards to the egui context's language, and
/// `HasWindowHandle` is implemented so `craft_ui::shell::embed::before_ui` compiles on OHOS
/// (the non-windows branch discards the handle; the real surface is owned by wgpu GLES).
#[derive(Clone, Default)]
pub struct Frame {
    pub egui_ctx: Context,
}

impl Frame {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set_ui_language(&self, lang: Option<&str>) {
        self.egui_ctx.set_language(lang.map(|s| s.to_string()));
    }
}

impl raw_window_handle::HasWindowHandle for Frame {
    fn window_handle(&self) -> Result<raw_window_handle::WindowHandle<'_>, HandleError> {
        Err(HandleError::Unavailable)
    }
}

/// Minimal `eframe::CreationContext` — only `egui_ctx` and `storage` are used by upstream.
pub struct CreationContext<'a> {
    pub egui_ctx: Context,
    pub storage: Option<&'a dyn Storage>,
}

/// Minimal `eframe::Storage` trait (upstream `save()` writes `recent_files` via `set_value`).
pub trait Storage {
    fn get_string(&self, key: &str) -> Option<String>;
    fn set_string(&mut self, key: &str, value: String);
}

pub fn get_value<T: serde::de::DeserializeOwned>(storage: &dyn Storage, key: &str) -> Option<T> {
    let raw = storage.get_string(key)?;
    serde_json::from_str(&raw).ok()
}

pub fn set_value<T: serde::Serialize>(storage: &mut dyn Storage, key: &str, value: &T) {
    if let Ok(raw) = serde_json::to_string(value) {
        storage.set_string(key, raw);
    }
}

/// Minimal `eframe::App` trait matching upstream `impl eframe::App for StencilApp`.
pub trait App {
    fn save(&mut self, _storage: &mut dyn Storage) {}
    fn on_exit(&mut self) {}
    fn raw_input_hook(&mut self, _ctx: &Context, _raw_input: &mut RawInput) {}
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.0; 4]
    }
    fn logic(&mut self, _ctx: &Context, _frame: &mut Frame) {}
    fn ui(&mut self, _ui: &mut Ui, _frame: &mut Frame) {}
}
