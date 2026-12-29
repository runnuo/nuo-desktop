//! Shared visual identity for Home and the conversation picker.
use super::{
    marketplace::glyph,
    theme::{self, Palette},
};
use crate::state::{AppState, conversation::Target};
use optics_app::ui::{Align, Color, Frame};

pub(super) fn avatar(f: &mut Frame<'_>, state: &AppState, target: &Target, label: &str, size: f32) {
    match target {
        Target::Default => {
            f.icon(state.icons.aurora, size);
        }
        Target::Agent(id) => agent(f, state, id, label, size),
        Target::Group(_) => {
            let p = theme::palette(f);
            glyph(f, state.icons.layers, size * 0.85, p.accent);
        }
    }
}

pub(super) fn recipient_avatar(f: &mut Frame<'_>, state: &AppState, target: &Target, label: &str) {
    if let Target::Group(name) = target
        && let Some(room) = state.choices.group(name)
    {
        f.row().items_center().gap(2.).show(|f| {
            for m in room.members.iter().take(3) {
                agent(f, state, &m.id, m.display_label(), 20.);
            }
            if room.members.len() > 3 {
                let p = theme::palette(f);
                f.text(&format!("+{}", room.members.len() - 3))
                    .size(11.)
                    .color(p.muted)
                    .show();
            }
        });
    } else {
        avatar(f, state, target, label, 22.);
    }
}

fn agent(f: &mut Frame<'_>, state: &AppState, id: &str, name: &str, size: f32) {
    // A remote server can use the same agent ID as a local package.
    if state.managed
        && state
            .server_plugins
            .iter()
            .any(|a| a.kind == nuo_protocol::PluginKind::Agent && a.id == id)
        && !state.blocked_agent(id)
        && state.listing_images.paint(f, id, size)
    {
        return;
    }
    let p = theme::palette(f);
    let initial = name
        .trim()
        .chars()
        .next()
        .unwrap_or('?')
        .to_ascii_uppercase();
    let tint = speaker_tint(&p, id);
    f.column()
        .width(size)
        .height(size)
        .corner_radii(size / 2.)
        .align(Align::Center)
        .items_center()
        .bg(p.bg_base.lerp(tint, 0.16))
        .show(|f| {
            f.text(&initial.to_string())
                .size(size * 0.48 / state.text_scale)
                .weight(610.)
                .color(tint)
                .show();
        });
}

pub(super) fn speaker_tint(p: &Palette, key: &str) -> Color {
    let hash = key.bytes().fold(0u32, |acc, b| {
        acc.wrapping_mul(31).wrapping_add(u32::from(b))
    });
    match hash % 3 {
        0 => p.accent,
        1 => p.success,
        _ => p.warning,
    }
}
