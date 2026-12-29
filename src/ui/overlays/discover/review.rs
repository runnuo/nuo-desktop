//! Keep permissions, endpoints and package identity visible before approval.
//! Only supplemental metadata belongs behind the disclosure.
use super::{
    Action, AppState, DiscoverItem, Filter, UserAction, back, badge, catalog_source, detail,
    flex_spacer, review_label, scope,
};
use crate::ui::{
    icons::IconSet,
    layout::text,
    marketplace::{auth_method, glyph},
    theme,
};
use optics_app::ui::{FontFamily, Frame, Insets};

pub(super) fn show(state: &AppState, f: &mut Frame<'_>, actions: &mut Vec<UserAction>, width: f32) {
    let d = &state.discover;
    let selected = d.selected.as_ref();
    let icons = state.icons;
    let p = theme::palette(f);
    let multi = d.review.len() > 1 || selected.is_some_and(|i| i.filter == Filter::Scenarios);
    if let Some(item) = selected.filter(|_| multi) {
        f.row().items_center().gap(12.).show(|f| {
            badge(f, state, &p, item, 44.);
            f.column().flex(1.).gap(3.).items_stretch().show(|f| {
                f.text(&item.name)
                    .size(text::H2)
                    .weight(620.)
                    .color(p.text)
                    .ellipsis()
                    .show();
                catalog_source(f, &d.source);
            });
            f.text(&format!("{} packages", d.review.len()))
                .size(text::SMALL)
                .color(p.muted)
                .show();
        });
    }
    if selected.is_some_and(|i| matches!(i.filter, Filter::Workflows | Filter::Bundles)) {
        detail(
            f,
            "Workflows stay inactive. Native dependencies require approval.",
        );
    }
    f.scroll_area("review").flex(1.).show(|f| {
        f.column()
            .items_stretch()
            .gap(16.)
            .padding(Insets::trbl(4., 8., 4., 0.))
            .show(|f| {
                for (index, item) in d.review.iter().enumerate() {
                    f.push_id(&item.id);
                    f.column().items_stretch().gap(14.).show(|f| {
                        let w = width - 12.;
                        if item.filter == Filter::Providers {
                            if item.installed {
                                provider_header(f, state, item, w);
                            } else {
                                let setup = if item.oauth {
                                    "Sign in later in your browser"
                                } else {
                                    "Add your API key later"
                                };
                                header(f, state, item, w, setup);
                            }
                        } else {
                            let dependency = multi && index + 1 < d.review.len();
                            header(
                                f,
                                state,
                                item,
                                w,
                                if dependency { "Required package" } else { "" },
                            );
                            if !item.description.is_empty() {
                                detail(f, &item.description);
                            }
                        }
                        permissions(f, icons, item, w, state.text_scale);
                        if !item.exports.is_empty() {
                            detail(f, &format!("Operations · {}", item.exports.join(", ")));
                        }
                        if !item.files.is_empty() {
                            detail(f, &format!("Files · {}", item.files.join(", ")));
                        }
                        if let Some(skill) = d
                            .preview
                            .as_ref()
                            .and_then(|plan| plan.items.get(index))
                            .and_then(|item| item.skill.as_ref())
                        {
                            detail(f, &format!("Install in {}", skill.path));
                            detail(f, "Skill instructions");
                            detail(f, &skill.instructions);
                        }
                        f.row().items_center().gap(8.).show(|f| {
                            let open = d.expanded_package == Some(index);
                            if f.action("Package details")
                                .icon(if open { icons.down } else { icons.right })
                                .subtle()
                                .height(32.)
                                .show()
                                .clicked
                            {
                                actions.push(UserAction::Discover(Action::ToggleDetails(index)));
                            }
                            flex_spacer(f);
                            if !multi {
                                catalog_source(f, &d.source);
                            }
                        });
                        if d.expanded_package == Some(index) {
                            details(f, icons, actions, item, index, w);
                        }
                    });
                    f.pop_id();
                }
            });
    });
    let blocked = state.extension_install_blocker().is_some();
    let color = if blocked { p.warning } else { p.muted };
    f.row().items_center().gap(9.).show(|f| {
        glyph(f, icons.client, 16., color);
        let scope_label = if d.confirm_removal {
            if selected.is_some_and(|i| i.filter == Filter::Bundles) {
                "Forget this receipt and keep all members?"
            } else {
                "Remove this skill and its managed files?"
            }
        } else {
            scope(state)
        };
        f.text(scope_label)
            .size(text::SMALL)
            .flex(1.)
            .wrap(true)
            .color(color)
            .show();
    });
    f.row().items_center().gap(8.).show(|f| {
        back(f, actions);
        flex_spacer(f);
        if let Some(old) = d.removable().filter(|_| !state.is_local()) {
            let bundle = old.kind == nuo_protocol::PackageKind::Bundle;
            let label = match (bundle, d.confirm_removal) {
                (true, false) => "Forget bundle",
                (true, true) => "Confirm forget",
                (false, false) => "Uninstall",
                (false, true) => "Confirm uninstall",
            };
            if f.action(label).disabled(blocked).height(36.).show().clicked {
                actions.push(UserAction::Discover(Action::RemovePackage));
            }
            if d.confirm_removal
                || d.preview.as_ref().is_some_and(|plan| {
                    plan.items
                        .iter()
                        .all(|item| item.change == crate::state::discover::Change::Keep)
                })
            {
                return;
            }
        }
        if f.action(if d.needs_preview() {
            "Preview"
        } else {
            review_label(selected, &d.review)
        })
        .icon(icons.shield)
        .disabled(blocked || d.review.is_empty() || selected.is_none())
        .primary()
        .height(36.)
        .show()
        .clicked
        {
            actions.push(UserAction::Discover(Action::ConfirmReview));
        }
    });
}

pub(super) fn provider_header(
    f: &mut Frame<'_>,
    state: &AppState,
    item: &DiscoverItem,
    width: f32,
) {
    header(f, state, item, width, auth_method(item));
}

fn header(f: &mut Frame<'_>, state: &AppState, item: &DiscoverItem, width: f32, tag: &str) {
    let p = theme::palette(f);
    f.row().items_center().gap(14.).show(|f| {
        let size = if width < 470. { 44. } else { 56. };
        badge(f, state, &p, item, size);
        f.column().flex(1.).items_stretch().gap(4.).show(|f| {
            f.text(&item.name)
                .size(19.)
                .weight(640.)
                .color(p.text)
                .wrap(true)
                .show();
            let mut meta = format!("{}  ·  v{}", item.publisher, item.version);
            if !tag.is_empty() {
                meta.push_str(&format!("  ·  {tag}"));
            }
            if !item.status.is_empty() {
                meta.push_str(&format!("  ·  {}", item.status));
            }
            detail(f, &meta);
            if !item.endpoint.is_empty() {
                detail(f, &item.endpoint);
            }
        });
    });
}

fn permissions(f: &mut Frame<'_>, icons: IconSet, item: &DiscoverItem, width: f32, scale: f32) {
    let p = theme::palette(f);
    let heading = if item.filter == Filter::Workflows {
        "Contents and requirements"
    } else {
        "Requested permissions"
    };
    f.column().items_stretch().gap(8.).show(|f| {
        f.text(heading)
            .size(text::UI)
            .weight(600.)
            .color(p.text)
            .show();
        f.column()
            .items_stretch()
            .gap(12.)
            .padding(14.)
            .bg(p.bg_base)
            .corner_radii(12.)
            .show(|f| {
                if item.permissions.is_empty() {
                    detail(f, "No additional permissions declared.");
                }
                for grant in &item.permissions {
                    let (icon, label, value) = if let Some(host) = grant.strip_prefix("Network: ") {
                        (icons.globe, "Network access", host)
                    } else if let Some(hooks) = grant.strip_prefix("WASM: ") {
                        let purpose = match hooks {
                            "fetch_usage" => "Check account usage",
                            "fetch_catalog" => "List available models",
                            "fetch_catalog, fetch_usage" => "List models and check usage",
                            _ => "WebAssembly hooks",
                        };
                        (icons.bolt, purpose, grant.as_str())
                    } else {
                        let icon = match grant.as_str() {
                            "Read files" | "Write files" => icons.file,
                            "Execute commands" | "Native program running as the server user" => {
                                icons.terminal
                            }
                            "Workspace confined" | "Outside workspace allowed" => icons.folder,
                            "Network access" => icons.globe,
                            _ => icons.layers,
                        };
                        (icon, grant.as_str(), "")
                    };
                    let risk = matches!(
                        grant.as_str(),
                        "Outside workspace allowed" | "Native program running as the server user"
                    );
                    f.row().items_center().gap(10.).show(|f| {
                        glyph(f, icon, 16., if risk { p.warning } else { p.accent });
                        if value.is_empty() {
                            f.text(label)
                                .size(text::UI)
                                .color(p.text)
                                .flex(1.)
                                .wrap(true)
                                .show();
                        } else if width < 425. * scale {
                            f.column().flex(1.).items_stretch().gap(2.).show(|f| {
                                f.text(label).size(text::UI).color(p.text).wrap(true).show();
                                detail(f, value);
                            });
                        } else {
                            f.text(label)
                                .size(text::UI)
                                .color(p.text)
                                .width((width - 64.) * 0.42)
                                .wrap(true)
                                .show();
                            f.text(value)
                                .size(text::SMALL)
                                .color(p.muted)
                                .flex(1.)
                                .wrap(true)
                                .show();
                        }
                    });
                }
            });
    });
}

fn details(
    f: &mut Frame<'_>,
    icons: IconSet,
    actions: &mut Vec<UserAction>,
    item: &DiscoverItem,
    index: usize,
    width: f32,
) {
    let p = theme::palette(f);
    f.column()
        .items_stretch()
        .gap(6.)
        .padding(12.)
        .bg(p.bg_base)
        .corner_radii(12.)
        .show(|f| {
            if item.filter == Filter::Providers && !item.description.is_empty() {
                detail(f, &item.description);
            }
            detail(f, &format!("Package ID · {}", item.id));
            f.row().items_center().show(|f| {
                f.text("SHA-256")
                    .size(text::SMALL)
                    .weight(600.)
                    .color(p.text)
                    .show();
                flex_spacer(f);
                if f.action("Copy digest")
                    .icon(icons.copy)
                    .subtle()
                    .height(28.)
                    .show()
                    .clicked
                {
                    actions.push(UserAction::Discover(Action::CopyDigest(index)));
                }
            });
            f.text(&item.digest)
                .family(FontFamily::Mono)
                .size(text::MICRO)
                .max_width(width - 24.)
                .wrap(true)
                .color(p.muted)
                .show();
        });
}
