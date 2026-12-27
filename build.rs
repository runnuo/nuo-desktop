//! Compile Nuo glyphs and relay the native Optics library paths.

use std::{env, fs, path::PathBuf};

#[path = "assets/svg.rs"]
mod svg;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    optics_build::relay_rpaths(&["DEP_OPTICS_APP_RS_RPATHS"], false);

    // Desktop controls are explicit. Extension art arrives with verified catalog data.
    println!("cargo:rerun-if-changed=assets/svg.rs");
    let mut glyphs = String::new();
    for name in WORKBENCH_ICONS {
        let path = format!("assets/icons/{name}.svg");
        println!("cargo:rerun-if-changed={path}");
        let icon = svg::compile_icon(&fs::read_to_string(&path)?)
            .map_err(|reason| format!("{path}: {reason}"))?;
        glyphs.push_str(&format!("{name}: {icon},\n"));
    }
    let out_dir = PathBuf::from(env::var("OUT_DIR")?);
    fs::write(out_dir.join("icons.rs"), format!("glyphs! {{\n{glyphs}}}"))?;
    Ok(())
}

const WORKBENCH_ICONS: &[&str] = &[
    "arrow_right",
    "attach",
    "aurora",
    "bolt",
    "book",
    "branch",
    "brand",
    "chat",
    "check",
    "chevron_left",
    "client",
    "close",
    "code",
    "command",
    "compose",
    "copy",
    "dot",
    "down",
    "export",
    "extensions",
    "file",
    "folder",
    "globe",
    "grid",
    "history",
    "keyboard",
    "layers",
    "model",
    "more",
    "panel",
    "pin",
    "plug",
    "plus",
    "refresh",
    "right",
    "search",
    "send",
    "settings",
    "shield",
    "sidebar",
    "sparkles",
    "standalone",
    "star",
    "stop",
    "tasks",
    "terminal",
    "theme",
    "trash",
    "up",
];
