//! OpenCode-aligned desktop design tokens and `optics_ui::Theme` mapping.
//!
//! The token set mirrors OpenCode Desktop's v2 palette (compact 13px UI, hairline
//! borders, `bg-deep` chrome, `layer-*` surfaces, restrained semantic states).
//! `optics-ui` widgets consume the mapped [`Theme`]; explicit surfaces in the
//! desktop use [`Palette`] directly so hierarchy stays deliberate.

use optics_ui::{Color, Frame, Shadow, Theme};

use crate::state::settings::{AccentChoice, ThemeMode};

/// Resolved desktop color tokens for one frame / color scheme.
#[derive(Debug, Clone, Copy)]
pub struct Palette {
    pub dark: bool,
    /// Window chrome (titlebar, sidebar, inspector) and deepest surface.
    pub bg_deep: Color,
    /// Main content ground.
    pub bg_base: Color,
    /// Cards, code blocks, composer (dark) / muted fills.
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
    /// Hairline 10% border.
    pub border: Color,
    /// Muted 8% border.
    pub border_muted: Color,
    /// 4%/6% hover wash.
    pub hover: Color,
    /// 8%/10% pressed wash.
    pub pressed: Color,
    pub accent: Color,
    pub accent_hover: Color,
    pub success: Color,
    pub danger: Color,
    pub warning: Color,
    /// Behind modal dialogs.
    pub scrim: Color,
    /// Composer card fill (layer1 in dark, bg-base in light).
    pub composer_fill: Color,
    /// Elevated dialog surface.
    pub dialog_fill: Color,
    /// Inline code chip fill.
    pub inline_code_bg: Color,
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
        let mut palette = Self::base(dark);
        palette.accent = accent_color(accent, dark);
        palette.accent_hover = accent_hover(accent, dark);
        palette.selection = palette.accent.with_alpha(if dark { 64 } else { 28 });
        palette
    }

    pub fn from_frame(frame: &Frame<'_>) -> Self {
        let theme = frame.theme();
        let dark = theme.bg().r() < 128;
        let mut palette = Self::base(dark);
        palette.accent = theme.accent();
        palette.accent_hover = if dark {
            palette.accent.lerp(Color::rgba(255, 255, 255, 255), 0.18)
        } else {
            palette.accent.lerp(Color::rgba(0, 0, 0, 255), 0.12)
        };
        palette.success = theme.success();
        palette.danger = theme.error();
        palette.warning = theme.warning();
        palette.selection = palette.accent.with_alpha(if dark { 64 } else { 28 });
        palette
    }

    fn base(dark: bool) -> Self {
        if dark {
            let accent = Color::rgba(118, 152, 253, 255);
            let overlay_shadow = Shadow::new(0.0, 18.0, 48.0, 0.0, Color::rgba(0, 0, 0, 128));
            let raised_shadow = Shadow::new(0.0, 4.0, 16.0, 0.0, Color::rgba(0, 0, 0, 96));
            Self {
                dark,
                bg_deep: Color::rgba(16, 16, 18, 255),
                bg_base: Color::rgba(25, 25, 28, 255),
                layer1: Color::rgba(39, 39, 43, 255),
                layer2: Color::rgba(46, 46, 46, 255),
                layer3: Color::rgba(58, 58, 58, 255),
                text: Color::rgba(250, 250, 250, 255),
                muted: Color::rgba(174, 174, 174, 255),
                faint: Color::rgba(148, 148, 156, 255),
                icon_muted: Color::rgba(148, 148, 156, 255),
                border: Color::rgba(255, 255, 255, 26),
                border_muted: Color::rgba(255, 255, 255, 20),
                hover: Color::rgba(255, 255, 255, 15),
                pressed: Color::rgba(255, 255, 255, 26),
                accent,
                accent_hover: Color::rgba(162, 188, 255, 255),
                success: Color::rgba(107, 213, 134, 255),
                danger: Color::rgba(241, 116, 113, 255),
                warning: Color::rgba(242, 207, 118, 255),
                scrim: Color::rgba(0, 0, 0, 153),
                composer_fill: Color::rgba(39, 39, 43, 255),
                dialog_fill: Color::rgba(39, 39, 43, 255),
                inline_code_bg: Color::rgba(46, 46, 46, 255),
                code_bg: Color::rgba(39, 39, 43, 255),
                selection: accent.with_alpha(64),
                overlay_shadow,
                raised_shadow,
            }
        } else {
            let accent = Color::rgba(59, 92, 246, 255);
            let overlay_shadow = Shadow::new(0.0, 16.0, 44.0, 0.0, Color::rgba(0, 0, 0, 52));
            let raised_shadow = Shadow::new(0.0, 2.0, 10.0, 0.0, Color::rgba(0, 0, 0, 24));
            Self {
                dark,
                bg_deep: Color::rgba(250, 250, 250, 255),
                bg_base: Color::rgba(255, 255, 255, 255),
                layer1: Color::rgba(250, 250, 250, 255),
                layer2: Color::rgba(242, 242, 242, 255),
                layer3: Color::rgba(238, 238, 238, 255),
                text: Color::rgba(25, 25, 28, 255),
                muted: Color::rgba(92, 92, 92, 255),
                faint: Color::rgba(106, 106, 114, 255),
                icon_muted: Color::rgba(106, 106, 114, 255),
                border: Color::rgba(0, 0, 0, 26),
                border_muted: Color::rgba(0, 0, 0, 20),
                hover: Color::rgba(0, 0, 0, 10),
                pressed: Color::rgba(0, 0, 0, 20),
                accent,
                accent_hover: Color::rgba(11, 52, 244, 255),
                success: Color::rgba(25, 139, 67, 255),
                danger: Color::rgba(184, 45, 53, 255),
                warning: Color::rgba(203, 159, 52, 255),
                scrim: Color::rgba(0, 0, 0, 102),
                composer_fill: Color::rgba(255, 255, 255, 255),
                dialog_fill: Color::rgba(250, 250, 250, 255),
                inline_code_bg: Color::rgba(242, 242, 242, 255),
                code_bg: Color::rgba(250, 250, 250, 255),
                selection: accent.with_alpha(28),
                overlay_shadow,
                raised_shadow,
            }
        }
    }
}

fn accent_color(accent: AccentChoice, dark: bool) -> Color {
    match accent {
        AccentChoice::Blue => {
            if dark {
                Color::rgba(118, 152, 253, 255)
            } else {
                Color::rgba(59, 92, 246, 255)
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
                Color::rgba(107, 213, 134, 255)
            } else {
                Color::rgba(25, 139, 67, 255)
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

fn accent_hover(accent: AccentChoice, dark: bool) -> Color {
    match accent {
        AccentChoice::Blue => {
            if dark {
                Color::rgba(162, 188, 255, 255)
            } else {
                Color::rgba(11, 52, 244, 255)
            }
        }
        other => {
            let base = accent_color(other, dark);
            if dark {
                base.lerp(Color::rgba(255, 255, 255, 255), 0.16)
            } else {
                base.lerp(Color::rgba(0, 0, 0, 255), 0.12)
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
            .with_surface(p.layer1)
            .with_surface_sunken(p.layer1)
            .with_surface_elevated(p.dialog_fill)
            .with_disabled(p.faint)
            .with_error(p.danger)
            .with_success(p.success)
            .with_warning(p.warning)
            .with_overlay_shadow(p.overlay_shadow)
            .with_corner_radius(6.0)
            .with_border_width(1.0)
            .with_padding(8.0)
            .with_gap(8.0)
            .with_font_size(13.0)
            .with_font_size_sm(12.0)
            .with_font_size_lg(15.0)
            .with_icon_size(16.0)
    }
}

/// Apply the resolved theme to the current `optics_ui::Frame`.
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
