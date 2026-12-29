//! Nuo surfaces, type and semantic colors shared by native and custom controls.

use optics_app::ui::{Color, Frame, Shadow, Theme};

use crate::state::settings::{AccentChoice, ThemeMode};

/// Resolved desktop color tokens for one frame / color scheme.
#[derive(Debug, Clone, Copy)]
pub struct Palette {
    pub dark: bool,
    /// Window chrome (titlebar, sidebar, inspector) and deepest surface.
    pub bg_deep: Color,
    /// Main content ground.
    pub bg_base: Color,
    /// Cards, code blocks and muted fills.
    pub layer1: Color,
    /// Selected rows, user bubbles, raised chips.
    pub layer2: Color,
    /// Pressed / hover-strong surfaces.
    pub layer3: Color,
    /// Primary text.
    pub text: Color,
    pub muted: Color,
    pub faint: Color,
    pub icon_muted: Color,
    /// For content that needs a rule, such as a Markdown table.
    pub border: Color,
    /// Secondary stroke.
    pub border_muted: Color,
    /// Hover wash for interactive rows.
    pub hover: Color,
    /// Pressed wash for interactive rows.
    pub pressed: Color,
    pub accent: Color,
    pub accent_hover: Color,
    pub success: Color,
    pub danger: Color,
    pub warning: Color,
    /// Behind modal dialogs.
    pub scrim: Color,
    /// Surface that holds the prompt editor and its tools.
    pub composer_fill: Color,
    /// Elevated dialog surface.
    pub dialog_fill: Color,
    /// Inset fields against a dialog surface.
    pub field_fill: Color,
    /// Inline code foreground.
    pub inline_code: Color,
    /// Code block fill.
    pub code_bg: Color,
    /// Soft selection highlight.
    pub selection: Color,
    pub overlay_shadow: Shadow,
    pub raised_shadow: Shadow,
}

impl Palette {
    pub fn for_mode(mode: ThemeMode, system_prefers_dark: bool, accent: AccentChoice) -> Self {
        let dark = match mode {
            ThemeMode::System => system_prefers_dark,
            ThemeMode::Dark => true,
            ThemeMode::Light => false,
        };
        Self::base(dark, accent_color(accent, dark))
    }

    pub fn from_frame(frame: &Frame<'_>) -> Self {
        let theme = frame.theme();
        let mut palette = Self::base(theme.bg().r() < 128, theme.accent());
        palette.success = theme.success();
        palette.danger = theme.error();
        palette.warning = theme.warning();
        palette
    }

    /// A raised surface for controls in the sidebar or inspector.
    pub fn rail_fill(&self) -> Color {
        if self.dark {
            self.bg_base
        } else {
            self.dialog_fill
        }
    }

    fn base(dark: bool, accent: Color) -> Self {
        // Mix against a fixed neutral so the same selected row reads consistently
        // on the sidebar, in a dialog, and over the main conversation surface.
        if dark {
            let layer1 = Color::rgb(40, 42, 47);
            let layer2 = Color::rgb(56, 58, 65);
            let dialog_fill = Color::rgb(43, 45, 50);
            Self {
                dark,
                bg_deep: Color::rgb(23, 24, 27),
                bg_base: Color::rgb(32, 33, 36),
                layer1,
                layer2,
                layer3: Color::rgb(67, 69, 76),
                text: Color::rgb(242, 243, 246),
                muted: Color::rgb(191, 194, 202),
                faint: Color::rgb(154, 158, 169),
                icon_muted: Color::rgb(163, 167, 178),
                border: Color::rgba(170, 176, 194, 18),
                border_muted: Color::rgba(170, 176, 194, 10),
                hover: Color::rgba(155, 162, 182, 24),
                pressed: Color::rgba(140, 148, 168, 31),
                accent,
                accent_hover: accent.lerp(Color::rgb(255, 255, 255), 0.16),
                success: Color::rgb(117, 201, 163),
                danger: Color::rgb(249, 137, 132),
                warning: Color::rgb(238, 200, 130),
                scrim: Color::rgba(8, 9, 12, 142),
                composer_fill: dialog_fill,
                dialog_fill,
                field_fill: Color::rgb(33, 35, 40),
                inline_code: Color::rgb(196, 207, 236),
                code_bg: layer1,
                selection: layer1.lerp(accent, 0.035),
                overlay_shadow: Shadow::new(0., 10., 32., 0., Color::rgba(0, 0, 0, 108)),
                raised_shadow: Shadow::new(0., 3., 12., 0., Color::rgba(0, 0, 0, 58)),
            }
        } else {
            let layer1 = Color::rgb(239, 241, 245);
            let layer2 = Color::rgb(232, 234, 240);
            let dialog_fill = Color::rgb(255, 255, 255);
            Self {
                dark,
                bg_deep: Color::rgb(242, 243, 246),
                bg_base: Color::rgb(250, 250, 251),
                layer1,
                layer2,
                layer3: Color::rgb(220, 223, 231),
                text: Color::rgb(32, 34, 41),
                muted: Color::rgb(77, 82, 95),
                faint: Color::rgb(99, 105, 119),
                icon_muted: Color::rgb(100, 107, 123),
                border: Color::rgba(40, 45, 58, 27),
                border_muted: Color::rgba(40, 45, 58, 17),
                hover: Color::rgba(57, 65, 85, 15),
                pressed: Color::rgba(57, 65, 85, 26),
                accent,
                accent_hover: accent.lerp(Color::rgb(0, 0, 0), 0.15),
                success: Color::rgb(19, 119, 88),
                danger: Color::rgb(181, 52, 58),
                warning: Color::rgb(139, 88, 23),
                scrim: Color::rgba(23, 25, 32, 82),
                composer_fill: dialog_fill,
                dialog_fill,
                field_fill: Color::rgb(241, 242, 245),
                inline_code: Color::rgb(54, 78, 127),
                code_bg: layer1,
                selection: layer1.lerp(accent, 0.10),
                overlay_shadow: Shadow::new(0., 10., 30., 0., Color::rgba(31, 35, 48, 40)),
                raised_shadow: Shadow::new(0., 3., 14., 0., Color::rgba(31, 35, 48, 24)),
            }
        }
    }
}

fn accent_color(accent: AccentChoice, dark: bool) -> Color {
    match accent {
        AccentChoice::Blue => {
            if dark {
                Color::rgb(173, 183, 247)
            } else {
                Color::rgb(80, 93, 184)
            }
        }
        AccentChoice::Violet => {
            if dark {
                Color::rgba(186, 158, 255, 255)
            } else {
                Color::rgba(97, 66, 230, 255)
            }
        }
        AccentChoice::Emerald => {
            if dark {
                Color::rgba(91, 205, 160, 255)
            } else {
                Color::rgba(13, 122, 88, 255)
            }
        }
        AccentChoice::Amber => {
            if dark {
                Color::rgba(242, 207, 118, 255)
            } else {
                Color::rgba(142, 114, 49, 255)
            }
        }
        AccentChoice::Rose => {
            if dark {
                Color::rgba(245, 150, 180, 255)
            } else {
                Color::rgba(200, 61, 139, 255)
            }
        }
    }
}

/// Resolve the optics theme for a mode and accent.
impl ThemeMode {
    pub fn resolve_with_accent(self, system_prefers_dark: bool, accent: AccentChoice) -> Theme {
        let p = Palette::for_mode(self, system_prefers_dark, accent);
        let base = if p.dark {
            Theme::dark()
        } else {
            Theme::light()
        };
        base.with_bg(p.bg_base)
            .with_fg(p.text)
            .with_accent(p.accent)
            .with_border(p.border)
            .with_hover(p.hover)
            .with_active(p.pressed)
            .with_surface(p.layer2)
            .with_surface_sunken(p.field_fill)
            .with_surface_elevated(p.dialog_fill)
            .with_disabled(p.faint)
            .with_error(p.danger)
            .with_success(p.success)
            .with_warning(p.warning)
            .with_overlay_shadow(p.overlay_shadow)
            .with_corner_radius(8.0)
            .with_border_width(0.0)
            .with_padding(8.0)
            .with_gap(8.0)
            .with_font_size(13.0)
            .with_font_size_sm(12.0)
            .with_font_size_lg(15.0)
            .with_icon_size(18.0)
    }
}

/// Apply the resolved theme to the current `optics_app::ui::Frame`.
pub fn apply(
    frame: &mut Frame<'_>,
    mode: ThemeMode,
    system_prefers_dark: bool,
    accent: AccentChoice,
) {
    frame.set_theme(mode.resolve_with_accent(system_prefers_dark, accent));
}

/// Current frame palette.
pub fn palette(frame: &Frame<'_>) -> Palette {
    Palette::from_frame(frame)
}
