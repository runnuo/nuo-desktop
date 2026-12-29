use super::*;
use nuo_protocol::SkillInfo;
use optics_app::ui::FontFamily;

pub(super) fn show(f: &mut Frame<'_>, view: &View<'_>, actions: &mut Vec<UserAction>) {
    let skills = &view.panel.skills;
    if let Some(name) = &view.panel.selected {
        if let Some(skill) = skills.iter().find(|s| s.name == *name) {
            detail(f, view, actions, skill);
        } else {
            hint(f, "This skill is no longer available.");
        }
        return;
    }
    let mut any = false;
    for skill in skills.iter().filter(|s| {
        view.matches(&s.name)
            || view.matches(&s.source)
            || view.matches(&s.description)
            || s.tags.iter().any(|tag| view.matches(tag))
    }) {
        any = true;
        card(f, &skill.name, |f| {
            f.row().items_center().gap(8.).show(|f| {
                f.column().items_stretch().gap(4.).flex(1.).show(|f| {
                    heading(f, skill);
                });
                details(f, actions, &skill.name);
            });
            if let Some(line) = skill.description.lines().next() {
                let p = theme::palette(f);
                f.text(&plain(line))
                    .size(text::UI)
                    .color(p.muted)
                    .ellipsis()
                    .show();
            }
        });
    }
    if !any {
        view.empty(
            f,
            skills.is_empty(),
            "No skills were discovered in this thread.",
        );
    }
}

fn mentionable(skill: &SkillInfo) -> bool {
    skill.allow_implicit_invocation && nuo_protocol::mention::can_mention_skill(&skill.name)
}

fn heading(f: &mut Frame<'_>, skill: &SkillInfo) {
    let p = theme::palette(f);
    title(f, &skill.name);
    let (label, color) = if skill.quarantined {
        ("Quarantined", p.warning)
    } else if skill.session_disabled {
        ("Disabled for session", p.muted)
    } else if !skill.enabled {
        ("Disabled by policy", p.muted)
    } else if !mentionable(skill) {
        ("Tool only", p.success)
    } else {
        ("Enabled", p.success)
    };
    let mut line = format!("{label} · {}", skill.source);
    if let Some(version) = &skill.version {
        line.push_str(" · ");
        line.push_str(version);
    }
    f.text(&plain(&line))
        .size(text::SMALL)
        .color(color)
        .wrap(true)
        .show();
}

fn detail(f: &mut Frame<'_>, view: &View<'_>, actions: &mut Vec<UserAction>, skill: &SkillInfo) {
    let p = theme::palette(f);
    let panel = view.panel;
    let active = skill.enabled && !skill.quarantined && !skill.session_disabled;
    heading(f, skill);
    if !skill.tags.is_empty() {
        hint(f, &format!("Tags · {}", skill.tags.join(" · ")));
    }
    if skill.quarantined {
        hint(
            f,
            "Review this skill in the Nuo CLI under Alt+K → Workspace Trust.",
        );
    } else if active && !mentionable(skill) {
        hint(
            f,
            "The agent can load this skill through use_skill. Prompt mentions are disabled.",
        );
    }
    f.wrap().items_center().gap(8.).row_gap(6.).show(|f| {
        if active
            && mentionable(skill)
            && f.action("Insert into prompt")
                .primary()
                .disabled(view.busy)
                .show()
                .clicked
        {
            actions.push(UserAction::Capability(Action::Insert(skill.name.clone())));
        }
        if panel.read_only || skill.quarantined {
            return;
        }
        if active
            && panel.preview.is_none()
            && f.action("Preview").disabled(view.busy).show().clicked
        {
            actions.push(UserAction::Capability(Action::Preview(skill.name.clone())));
        }
        if (active || skill.session_disabled)
            && f.action(if active {
                "Disable skill"
            } else {
                "Enable skill"
            })
            .subtle()
            .disabled(view.busy)
            .show()
            .clicked
        {
            actions.push(UserAction::Capability(Action::ToggleSkill {
                name: skill.name.clone(),
                enabled: !active,
            }));
        }
    });
    if !skill.description.is_empty() {
        f.text(&plain(&skill.description))
            .size(text::UI)
            .color(p.text)
            .max_width(WIDTH)
            .wrap(true)
            .show();
    }
    if active
        && !panel.read_only
        && let Some(preview) = &panel.preview
        && preview.name == skill.name
    {
        if preview.truncated {
            hint(
                f,
                "Preview truncated. The skill contains more instructions.",
            );
        } else if preview.body.is_empty() {
            hint(f, "This skill has no instructions.");
        }
        if !preview.body.is_empty() {
            card(f, "preview", |f| {
                f.text("Instructions")
                    .size(text::SMALL)
                    .color(p.muted)
                    .weight(590.)
                    .show();
                f.text(&plain(&preview.body))
                    .family(FontFamily::Mono)
                    .size(text::CODE)
                    .color(p.text)
                    .max_width(WIDTH)
                    .wrap(true)
                    .show();
            });
        }
    }
}
