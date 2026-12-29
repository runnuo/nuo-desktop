//! Native vector art compiled from assets/icons. Each workbench registers
//! its own paths once, then uses the same IDs for every frame and theme.
use optics_app::ui::{Frame, IconId, IconPath as Path, VectorIcon};

macro_rules! glyphs {
    ($($name:ident : $icon:expr),+ $(,)?) => {
        #[derive(Debug, Clone, Copy, Default)]
        pub struct IconSet {
            initialized: bool,
            $(pub $name: IconId,)+
        }
        impl IconSet {
            pub fn ensure(&mut self, frame: &mut Frame<'_>) {
                if self.initialized {
                    return;
                }
                $( self.$name = frame.register_icon(&$icon).unwrap_or(IconId::NONE); )+
                self.initialized = true;
            }
            #[cfg(test)]
            pub(super) fn entries(self) -> Vec<(&'static str, IconId)> {
                vec![$((stringify!($name), self.$name)),+]
            }
        }
    }
}

include!(concat!(env!("OUT_DIR"), "/icons.rs"));

// Exercise the build-time SVG compiler in the normal desktop test suite.
#[cfg(test)]
#[path = "../../assets/svg.rs"]
mod svg;

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn artwork_directory_only_contains_registered_workbench_controls() {
        use std::{collections::BTreeSet, fs, path::Path};
        let controls = IconSet::default()
            .entries()
            .into_iter()
            .map(|(name, _)| format!("{name}.svg"))
            .collect::<BTreeSet<_>>();
        let directory = Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/icons");
        let files = fs::read_dir(directory)
            .unwrap()
            .map(|entry| {
                let entry = entry.unwrap();
                assert!(entry.file_type().unwrap().is_file());
                entry.file_name().into_string().unwrap()
            })
            .collect::<BTreeSet<_>>();
        assert_eq!(
            files, controls,
            "Keep package artwork with the package or its Hub listing"
        );
    }

    #[test]
    fn all_glyphs_register_once_per_workbench() {
        let mut ui = optics_app::ui::Ui::headless().unwrap();
        let mut icons = IconSet::default();
        let input = optics_app::ui::Input::new((640., 480.), 1. / 60.);
        let mut seen = std::collections::HashSet::new();
        let first = ui.frame(&input, |f| {
            icons.ensure(f);
            icons.entries()
        });
        for &(name, id) in &first {
            assert!(!id.is_none() && seen.insert(id), "{name}");
        }
        assert_eq!(
            first,
            ui.frame(&input, |f| {
                icons.ensure(f);
                icons.entries()
            })
        );
    }
}
