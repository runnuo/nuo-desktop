//! Shared package and workflow presentation and filtering.
use crate::ui::layout::{metric, text};
use crate::ui::theme;
use optics_app::ui::Frame;

pub(super) fn heading(f: &mut Frame<'_>, label: &str) {
    let p = theme::palette(f);
    f.text(label)
        .size(text::H3)
        .weight(600.)
        .color(p.text)
        .ellipsis()
        .flex(1.)
        .show();
}

pub(super) fn revision_heading(f: &mut Frame<'_>, name: &str, version: &str, digest: &str) {
    let p = theme::palette(f);
    f.row().items_center().gap(10.).show(|f| {
        heading(f, name);
        let short = digest.chars().take(12).collect::<String>();
        f.text(&format!("{version} · {short}"))
            .size(text::SMALL)
            .color(p.faint)
            .show();
    });
}

pub(super) fn detail(f: &mut Frame<'_>, label: &str) {
    let p = theme::palette(f);
    f.text(label)
        .size(text::SMALL)
        .color(p.muted)
        .wrap(true)
        .show();
}

pub(super) fn section(f: &mut Frame<'_>, body: impl FnOnce(&mut Frame<'_>)) {
    f.column()
        .items_stretch()
        .gap(12.)
        .padding_xy(2., 8.)
        .show(body);
}

pub(super) fn card(f: &mut Frame<'_>, body: impl FnOnce(&mut Frame<'_>)) {
    let p = theme::palette(f);
    f.column()
        .items_stretch()
        .gap(10.)
        .padding(16.)
        .bg(p.bg_base)
        .corner_radii(metric::RADIUS_LG)
        .show(body);
}

pub(super) fn matches_extension(
    query: &str,
    id: &str,
    name: &str,
    description: Option<&str>,
    keywords: &[String],
) -> bool {
    [id, name, description.unwrap_or_default()]
        .into_iter()
        .chain(keywords.iter().map(String::as_str))
        .any(|field| field.to_lowercase().contains(query))
}

#[cfg(test)]
#[test]
fn extensions_are_searchable_by_purpose() {
    assert!(matches_extension(
        "public",
        "web",
        "Web",
        Some("Read Public pages"),
        &[]
    ));
    assert!(matches_extension(
        "search",
        "web",
        "Web",
        None,
        &["Search".into()]
    ));
    assert!(!matches_extension("shell", "web", "Web", None, &[]));
}
