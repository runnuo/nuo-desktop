//! Relay native `optics` shared-library rpaths to the `nuo-desktop` binary
//! and test executables so `cargo run` and `cargo test` work out of the box.

fn main() {
    optics_build::relay_rpaths(
        &[
            "DEP_OPTICS_APP_RS_RPATHS",
            "DEP_OPTICS_WINDOW_RS_RPATHS",
            "DEP_OPTICS_UI_RS_RPATHS",
        ],
        false,
    );
}
