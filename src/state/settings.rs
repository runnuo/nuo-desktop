//! Pure desktop settings vocabulary: color scheme, accent, layout, and tab
//! selectors shared by the reducer, config persistence, and view layer.

use serde::{Deserialize, Serialize};

/// User-selectable color scheme mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThemeMode {
    #[default]
    System,
    Dark,
    Light,
}

impl ThemeMode {
    pub fn cycle(self) -> Self {
        match self {
            Self::System => Self::Dark,
            Self::Dark => Self::Light,
            Self::Light => Self::System,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::System => "Theme: Auto",
            Self::Dark => "Theme: Dark",
            Self::Light => "Theme: Light",
        }
    }

    pub fn short_label(self) -> &'static str {
        match self {
            Self::System => "Auto",
            Self::Dark => "Dark",
            Self::Light => "Light",
        }
    }
}

/// Accent color choice applied on top of the stock light/dark token set.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AccentChoice {
    #[default]
    Blue,
    Violet,
    Emerald,
    Amber,
    Rose,
}

impl AccentChoice {
    pub const ALL: [AccentChoice; 5] = [
        AccentChoice::Blue,
        AccentChoice::Violet,
        AccentChoice::Emerald,
        AccentChoice::Amber,
        AccentChoice::Rose,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Blue => "Blue",
            Self::Violet => "Violet",
            Self::Emerald => "Emerald",
            Self::Amber => "Amber",
            Self::Rose => "Rose",
        }
    }
}

/// Right-hand inspector tabs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InspectorTab {
    #[default]
    Todos,
    Queue,
    Thread,
    Plugins,
}

impl InspectorTab {
    pub const ALL: [InspectorTab; 4] = [
        InspectorTab::Todos,
        InspectorTab::Queue,
        InspectorTab::Thread,
        InspectorTab::Plugins,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Todos => "Tasks",
            Self::Queue => "Queue",
            Self::Thread => "Thread",
            Self::Plugins => "Plugins",
        }
    }
}

/// Settings dialog tabs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SettingsTab {
    #[default]
    Appearance,
    General,
    Providers,
    Plugins,
    Shortcuts,
    About,
}

impl SettingsTab {
    pub const ALL: [SettingsTab; 6] = [
        SettingsTab::Appearance,
        SettingsTab::General,
        SettingsTab::Providers,
        SettingsTab::Plugins,
        SettingsTab::Shortcuts,
        SettingsTab::About,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Appearance => "Appearance",
            Self::General => "General",
            Self::Providers => "Providers",
            Self::Plugins => "Plugins",
            Self::Shortcuts => "Shortcuts",
            Self::About => "About",
        }
    }
}

pub const SIDEBAR_MIN: f32 = 180.0;
pub const SIDEBAR_MAX: f32 = 360.0;
pub const INSPECTOR_MIN: f32 = 240.0;
pub const INSPECTOR_MAX: f32 = 420.0;

/// Default sidebar width in logical px.
pub fn default_sidebar_width() -> f32 {
    240.0
}

/// Default inspector width in logical px.
pub fn default_inspector_width() -> f32 {
    300.0
}

/// Default accessibility text scale.
pub fn default_text_scale() -> f32 {
    1.0
}
