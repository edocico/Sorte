//! Global application preferences stored in `settings.json`.

use serde::{Deserialize, Serialize};
use sorte_core::ListId;

const SETTINGS_SCHEMA_VERSION: u32 = 1;
const DEFAULT_MASTER_VOLUME: f32 = 0.85;
const MIN_AUDIO_TRIM_MS: i32 = -100;
const MAX_AUDIO_TRIM_MS: i32 = 100;

/// Visual theme preference for the application shell.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThemeMode {
    /// Follow the operating system's light/dark theme.
    #[default]
    System,
    /// Force the light theme.
    Light,
    /// Force the dark theme.
    Dark,
}

/// User interface language preference.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Language {
    /// Follow OS locale (falling back to English outside Italian).
    #[default]
    System,
    /// Italian.
    It,
    /// English.
    En,
}

/// Saved main window dimensions in logical pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WindowSize {
    /// Width in logical pixels.
    pub width: u32,
    /// Height in logical pixels.
    pub height: u32,
}

/// Application-wide settings persisted to `<data_dir>/settings.json`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppSettings {
    /// Format version of `settings.json`.
    pub schema: u32,
    /// Application color theme.
    pub theme: ThemeMode,
    /// UI language override.
    pub language: Language,
    /// Master output volume clamped to `0.0..=1.0`.
    pub master_volume: f32,
    /// Whether reduced-motion choreography should be used.
    pub reduce_motion: bool,
    /// Last active list shown at startup, if any.
    pub active_list_id: Option<ListId>,
    /// Audio/visual latency calibration offset in milliseconds (`-100..=100`).
    pub audio_trim_ms: i32,
    /// Remembered main window dimensions across sessions.
    pub window_size: Option<WindowSize>,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            schema: SETTINGS_SCHEMA_VERSION,
            theme: ThemeMode::default(),
            language: Language::default(),
            master_volume: DEFAULT_MASTER_VOLUME,
            reduce_motion: false,
            active_list_id: None,
            audio_trim_ms: 0,
            window_size: None,
        }
    }
}

impl AppSettings {
    /// Returns a copy with all numeric fields clamped into their valid domains.
    pub fn sanitized(mut self) -> Self {
        self.schema = SETTINGS_SCHEMA_VERSION;
        self.master_volume =
            if self.master_volume.is_finite() { self.master_volume.clamp(0.0, 1.0) } else { DEFAULT_MASTER_VOLUME };
        self.audio_trim_ms = self.audio_trim_ms.clamp(MIN_AUDIO_TRIM_MS, MAX_AUDIO_TRIM_MS);
        self
    }
}
