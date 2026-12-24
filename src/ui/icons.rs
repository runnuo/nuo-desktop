//! Nuo glyphs. Geometry uses a 24-unit grid, 2-unit optical inset and
//! the same foreground ink as the control. Only solid marks use fills.
use optics_ui::{Frame, IconId, IconPath as Path, VectorIcon};

fn outline(path: Path) -> VectorIcon {
    VectorIcon::new().stroke(path)
}
fn solid(path: Path) -> VectorIcon {
    VectorIcon::new().fill(path)
}

fn rounded(x: f32, y: f32, w: f32, h: f32, r: f32) -> Path {
    let (b, d) = (x + w, y + h);
    Path::new()
        .move_to(x + r, y)
        .line_to(b - r, y)
        .quad_to(b, y, b, y + r)
        .line_to(b, d - r)
        .quad_to(b, d, b - r, d)
        .line_to(x + r, d)
        .quad_to(x, d, x, d - r)
        .line_to(x, y + r)
        .quad_to(x, y, x + r, y)
        .close()
}

fn panel(divider: f32) -> VectorIcon {
    outline(
        rounded(2.5, 4., 19., 16., 3.)
            .move_to(divider, 4.)
            .line_to(divider, 20.),
    )
}

// One declaration owns each field and its registration. Never rebuild paths
// during normal frames. Tests check all registrations, including rarely used ones.
macro_rules! glyphs {
    ($($name:ident : $icon:expr),+ $(,)?) => {
        #[derive(Debug, Clone, Copy, Default)]
        pub struct IconSet {
            initialized: bool,
            $(pub $name: IconId,)+
        }
        impl IconSet {
            pub fn ensure(&mut self, frame: &mut Frame<'_>) {
                if self.initialized {return;}
                $( self.$name = frame.register_icon(&$icon).unwrap_or(IconId::NONE); )+
                self.initialized = true;
            }
            #[cfg(test)]
            fn entries(self) -> Vec<(&'static str,IconId)> {
                vec![$((stringify!($name),self.$name)),+]
            }
        }
    }
}

glyphs! {
    // Folded N. The diagonal continues into the uprights. Two cuts keep
    // the silhouette readable at both wordmark and welcome sizes.
    brand: solid(Path::new()
        .move_to(2.,20.5).line_to(2.,6.).quad_to(2.,3.,5.,3.)
        .line_to(7.,3.).line_to(22.,18.).quad_to(22.,21.,19.,21.)
        .line_to(17.,21.).line_to(6.5,10.5).line_to(6.5,17.)
        .quad_to(6.5,18.,5.5,18.6).line_to(2.,20.5).close()
        .move_to(17.5,10.7).line_to(17.5,7.).quad_to(17.5,6.,18.5,5.4)
        .line_to(22.,3.).line_to(22.,15.2).close()),
    sidebar: panel(9.),
    panel: panel(15.),
    plus: outline(Path::new().move_to(4.,12.).line_to(20.,12.).move_to(12.,4.).line_to(12.,20.)),
    compose: outline(Path::new().move_to(11.,4.).line_to(6.,4.).quad_to(3.,4.,3.,7.)
        .line_to(3.,18.).quad_to(3.,21.,6.,21.).line_to(17.,21.).quad_to(20.,21.,20.,18.)
        .line_to(20.,13.).move_to(9.,15.).line_to(10.,11.).line_to(18.,3.)
        .quad_to(19.5,1.5,21.,3.).quad_to(22.5,4.5,21.,6.).line_to(13.,14.).close()),
    search: outline(Path::new().circle(10.,10.,7.).move_to(15.,15.).line_to(21.,21.)),
    settings: outline(Path::new().move_to(3.,7.).line_to(7.,7.).circle(10.,7.,3.)
        .move_to(13.,7.).line_to(21.,7.).move_to(3.,17.).line_to(11.,17.)
        .circle(14.,17.,3.).move_to(17.,17.).line_to(21.,17.)),
    model: outline(Path::new().move_to(12.,2.).line_to(21.,7.).line_to(21.,17.)
        .line_to(12.,22.).line_to(3.,17.).line_to(3.,7.).close()
        .move_to(3.,7.).line_to(12.,12.).line_to(21.,7.).move_to(12.,12.).line_to(12.,22.)),
    folder: outline(Path::new().move_to(2.,7.).quad_to(2.,4.,5.,4.).line_to(9.,4.)
        .line_to(12.,7.).line_to(19.,7.).quad_to(22.,7.,22.,10.).line_to(22.,17.)
        .quad_to(22.,20.,19.,20.).line_to(5.,20.).quad_to(2.,20.,2.,17.).close()),
    trash: outline(Path::new().move_to(3.,6.).line_to(21.,6.).move_to(9.,5.).quad_to(9.,2.,12.,2.)
        .quad_to(15.,2.,15.,5.).move_to(5.,6.).line_to(6.,19.).quad_to(6.,21.,9.,21.)
        .line_to(15.,21.).quad_to(18.,21.,18.,19.).line_to(19.,6.)
        .move_to(10.,10.).line_to(10.,17.).move_to(14.,10.).line_to(14.,17.)),
    pin: outline(Path::new().move_to(14.,2.).line_to(22.,10.).move_to(15.,3.)
        .line_to(9.,8.).quad_to(5.,7.,4.,10.).line_to(14.,20.).quad_to(17.,19.,16.,15.)
        .line_to(21.,9.).move_to(9.,15.).line_to(3.,21.)),
    close: outline(Path::new().move_to(5.5,5.5).line_to(18.5,18.5).move_to(18.5,5.5).line_to(5.5,18.5)),
    send: outline(Path::new().move_to(12.,21.).line_to(12.,3.).move_to(4.,11.).line_to(12.,3.).line_to(20.,11.)),
    stop: solid(rounded(5.,5.,14.,14.,3.)),
    copy: outline(rounded(8.,8.,13.,13.,3.).move_to(4.,15.).quad_to(2.5,14.,2.5,12.)
        .line_to(2.5,6.).quad_to(2.5,2.5,6.,2.5).line_to(12.,2.5).quad_to(14.,2.5,15.,4.)),
    refresh: outline(Path::new().move_to(20.5,4.).line_to(20.5,10.).line_to(14.5,10.)
        .move_to(20.,10.).cubic_to(17.,0.,3.,2.,3.,12.).cubic_to(3.,22.,17.,24.,20.,15.)),
    plug: outline(Path::new().move_to(8.,2.).line_to(8.,8.).move_to(16.,2.).line_to(16.,8.)
        .move_to(4.,8.).line_to(20.,8.).move_to(6.,8.).line_to(6.,12.)
        .cubic_to(6.,20.,18.,20.,18.,12.).line_to(18.,8.).move_to(12.,18.).line_to(12.,22.)),
    tasks: outline(Path::new().move_to(2.,6.).line_to(5.,9.).line_to(10.,3.)
        .move_to(13.,7.).line_to(22.,7.).move_to(2.,16.).line_to(5.,19.).line_to(10.,13.)
        .move_to(13.,17.).line_to(22.,17.)),
    attach: outline(Path::new().move_to(20.,11.).line_to(11.,20.)
        .cubic_to(5.,26.,-3.,17.,4.,10.).line_to(11.,3.).cubic_to(16.,-2.,23.,5.,18.,10.)
        .line_to(10.,18.).cubic_to(7.5,20.5,4.,17.,6.5,14.5).line_to(14.,7.)),
    command: outline(rounded(2.,4.,20.,16.,3.).move_to(6.,9.).line_to(9.,12.).line_to(6.,15.)
        .move_to(12.,15.).line_to(18.,15.)),
    export: outline(Path::new().move_to(12.,2.).line_to(12.,15.).move_to(6.5,9.5)
        .line_to(12.,15.).line_to(17.5,9.5).move_to(3.,15.).line_to(3.,18.)
        .quad_to(3.,21.,6.,21.).line_to(18.,21.).quad_to(21.,21.,21.,18.).line_to(21.,15.)),
    up: outline(Path::new().move_to(5.,15.).line_to(12.,8.).line_to(19.,15.)),
    down: outline(Path::new().move_to(5.,9.).line_to(12.,16.).line_to(19.,9.)),
    right: outline(Path::new().move_to(9.,5.).line_to(16.,12.).line_to(9.,19.)),
    check: outline(Path::new().move_to(3.,12.).line_to(9.,18.).line_to(21.,5.)),
    star: outline(Path::new().move_to(12.,2.).line_to(15.,8.5).line_to(22.,9.5)
        .line_to(17.,14.5).line_to(18.,21.5).line_to(12.,18.).line_to(6.,21.5)
        .line_to(7.,14.5).line_to(2.,9.5).line_to(9.,8.5).close()),
    more: solid(Path::new().circle(4.5,12.,1.8).circle(12.,12.,1.8).circle(19.5,12.,1.8)),
    dot: solid(Path::new().circle(12.,12.,8.)),
    history: outline(Path::new().move_to(3.,4.).line_to(3.,10.).line_to(9.,10.)
        .move_to(3.,10.).cubic_to(6.,-1.,21.,1.,21.,12.).cubic_to(21.,22.,8.,24.,4.,16.)
        .move_to(12.,7.).line_to(12.,12.).line_to(16.,14.)),
    chat: outline(Path::new().move_to(3.,8.).quad_to(3.,3.,8.,3.).line_to(16.,3.)
        .quad_to(21.,3.,21.,8.).line_to(21.,14.).quad_to(21.,19.,16.,19.)
        .line_to(9.,19.).line_to(3.,22.).close().move_to(7.,9.).line_to(17.,9.)
        .move_to(7.,13.).line_to(13.,13.)),
    keyboard: outline(rounded(1.5,5.,21.,14.,3.).move_to(5.,10.).line_to(7.,10.)
        .move_to(9.,10.).line_to(11.,10.).move_to(13.,10.).line_to(15.,10.)
        .move_to(17.,10.).line_to(19.,10.).move_to(7.,14.5).line_to(17.,14.5)),
    theme: outline(Path::new().circle(12.,12.,9.)).fill(Path::new().move_to(12.,3.)
        .cubic_to(0.,3.,0.,21.,12.,21.).close()),
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn all_glyphs_register_once_per_workbench() {
        let mut ui = optics_ui::Ui::headless().unwrap();
        let mut icons = IconSet::default();
        let input = optics_ui::Input::new((640., 480.), 1. / 60.);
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
