//! Compiler for the fixed SVG template documented in assets/README.md.
//! Fail on unsupported markup to keep native paths in sync with the preview.

const HEADER: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">"#;

pub fn compile_icon(svg: &str) -> Result<String, &'static str> {
    let paths = svg
        .trim()
        .strip_prefix(HEADER)
        .and_then(|s| s.strip_suffix("</svg>"))
        .ok_or("expected the Nuo 24×24 SVG template")?
        .trim();
    if paths.is_empty() {
        return Err("expected at least one path");
    }
    let mut icon = String::from("VectorIcon::new()");
    for line in paths.lines().map(str::trim) {
        let (style, data) = line
            .strip_prefix("<path ")
            .and_then(|s| s.strip_suffix("\"/>"))
            .and_then(|s| s.split_once("\" d=\""))
            .ok_or("expected one path per line")?;
        let (paint, color) = style
            .split_once("=\"")
            .ok_or("expected a paint attribute")?;
        if !matches!(paint, "stroke" | "fill") || !data.starts_with("M ") {
            return Err("expected stroke or fill and an absolute move");
        }
        let path = compile_path(data)?;
        if color == "currentColor" {
            icon.push_str(&format!(".{paint}({path})"));
        } else {
            let hex = color
                .strip_prefix('#')
                .filter(|s| s.len() == 6 && s.bytes().all(|b| b.is_ascii_hexdigit()))
                .ok_or("expected currentColor or #RRGGBB")?;
            let (r, g, b) = (&hex[..2], &hex[2..4], &hex[4..]);
            icon.push_str(&format!(
                ".{paint}_colored({path}, optics_app::ui::Color::rgb(0x{r}, 0x{g}, 0x{b}))"
            ));
        }
    }
    Ok(icon)
}

fn compile_path(data: &str) -> Result<String, &'static str> {
    let mut path = String::from("Path::new()");
    let mut tokens = data.split_ascii_whitespace();
    let mut draws = false;
    while let Some(cmd) = tokens.next() {
        let (method, count) = match cmd {
            "M" => ("move_to", 2),
            "L" => ("line_to", 2),
            "Q" => ("quad_to", 4),
            "C" => ("cubic_to", 6),
            "Z" => ("close", 0),
            _ => return Err("expected an explicit M, L, Q, C or Z command"),
        };
        draws |= matches!(cmd, "L" | "Q" | "C");
        path.push_str(&format!(".{method}("));
        for _ in 0..count {
            let n = tokens
                .next()
                .and_then(|s| s.parse::<f32>().ok())
                .filter(|n| n.is_finite())
                .ok_or("expected a finite coordinate")?;
            path.push_str(&format!("{n:?},"));
        }
        path.push(')');
    }
    if !draws {
        return Err("path has no segments");
    }
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mixed_ink_and_fixed_color_keep_path_order() {
        let svg = format!(
            r##"{HEADER}
            <path stroke="currentColor" d="M 3 3 L 21 21"/>
            <path fill="#1234aB" d="M 12 3 Q 21 12 12 21 Z"/>
        </svg>"##
        );
        let icon = compile_icon(&svg).unwrap();
        assert!(icon.starts_with("VectorIcon::new().stroke(Path::new()"));
        assert!(icon.contains(".fill_colored(Path::new()"));
        assert!(icon.ends_with("optics_app::ui::Color::rgb(0x12, 0x34, 0xaB))"));
    }

    #[test]
    fn malformed_or_unsupported_paths_fail_the_build() {
        let svg = format!(r#"{HEADER}<path stroke="currentColor" d="M 3 3 L 21 21"/></svg>"#);
        for (from, to) in [
            ("currentColor", "#xyz"),
            ("viewBox", "transform"),
            ("M ", "m "),
            (" L ", " A "),
            (" L ", " L NaN "),
            (" L ", " Q "),
            (" L ", " L 1 2 3 "),
        ] {
            assert!(compile_icon(&svg.replace(from, to)).is_err(), "{to}");
        }
    }
}
