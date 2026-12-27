//! The local model connection is independent of server profiles.

use super::{dialog, field_style};
use crate::state::discover::{DiscoverAction, DiscoverFilter};
use crate::state::{AppState, UserAction};
use crate::ui::{layout::text, theme};
use optics_app::ui::{Align, Frame, Input, Style, patterns::DialogSize};

pub(super) fn show(
    state: &mut AppState,
    f: &mut Frame<'_>,
    input: &Input,
    actions: &mut Vec<UserAction>,
) {
    let p = theme::palette(f);
    let width = (456. * state.text_scale.max(1.)).min(input.display_size().0 - 32.);
    let idle = state.is_idle();
    let title = if state.local_model().is_some() {
        "Change provider"
    } else {
        "Connect provider"
    };
    let out = dialog(
        f,
        input,
        "local_provider",
        title,
        DialogSize::new(width, 0.),
        state,
        |f, state| {
            f.row().gap(8.).items_center().show(|f| {
                if f.action("Command Code GOAT")
                    .icon(state.icons.plug)
                    .flex(1.)
                    .height(38.)
                    .show()
                    .clicked
                {
                    actions.push(UserAction::Discover(DiscoverAction::Goat));
                }
                if f.action("Browse providers")
                    .icon(state.icons.grid)
                    .subtle()
                    .height(38.)
                    .show()
                    .clicked
                {
                    actions.push(UserAction::Discover(DiscoverAction::Open(
                        DiscoverFilter::Providers,
                    )));
                }
            });
            f.text("Built-in providers")
                .size(text::SMALL)
                .weight(580.)
                .color(p.muted)
                .show();
            let form = &mut state.local_provider;
            f.row().gap(8.).show(|f| {
                for (anthropic, name) in [(false, "OpenAI"), (true, "Anthropic")] {
                    let selected = form.anthropic == anthropic;
                    if f.action(name)
                        .active(selected)
                        .style(
                            Style::new()
                                .with_bg(if selected { p.selection } else { p.field_fill })
                                .with_fg(if selected { p.accent } else { p.muted }),
                        )
                        .height(36.)
                        .flex(1.)
                        .show()
                        .clicked
                        && !selected
                    {
                        form.key.set("");
                        form.model.set("");
                        form.anthropic = anthropic;
                    }
                }
            });
            f.text(if form.anthropic {
                "Anthropic API key"
            } else {
                "OpenAI API key"
            })
            .size(text::UI)
            .color(p.text)
            .weight(550.)
            .show();
            let auth = f
                .field("provider_key", &mut form.key)
                .password(true)
                .placeholder("Enter your API key")
                .height(38.)
                .style(field_style(&p))
                .show();
            f.text("Model · optional")
                .size(text::UI)
                .color(p.text)
                .weight(550.)
                .show();
            if auth.submitted {
                f.focus("provider_model");
            }
            let model = f
                .field("provider_model", &mut form.model)
                .placeholder(if form.anthropic {
                    "claude-sonnet-4-6"
                } else {
                    "gpt-5.4"
                })
                .height(38.)
                .style(field_style(&p))
                .show();
            let hint = if idle {
                "Kept in memory until you leave Standalone or quit. Your first message checks the key."
            } else {
                "Finish the current turn before changing providers."
            };
            f.text(hint)
                .size(text::SMALL)
                .wrap(true)
                .max_width(width - 32.)
                .color(p.muted)
                .show();
            let enabled = idle && !form.key.as_str().trim().is_empty();
            f.row().align(Align::End).items_center().gap(8.).show(|f| {
                if f.action("Cancel").subtle().height(34.).show().clicked {
                    actions.push(UserAction::CloseModelPicker);
                }
                let apply = f
                    .action("Use provider")
                    .primary()
                    .height(34.)
                    .disabled(!enabled)
                    .show();
                if enabled && (apply.clicked || model.submitted) {
                    actions.push(UserAction::ConfigureLocalProvider);
                }
            });
        },
    );
    if let Some((true, _)) = out {
        actions.push(UserAction::CloseModelPicker);
    }
}
