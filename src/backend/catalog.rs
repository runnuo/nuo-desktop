//! Desktop paths and the build-specific offline release pin.
pub use nuo_host::marketplace::{Catalog, CatalogKind, Entry, Staged, Store, artwork};

pub fn store() -> Result<Store, String> {
    #[cfg(test)]
    if let (Some(path), Ok(pin)) = (
        std::env::var_os("NUO_TEST_CATALOG_DIR"),
        std::env::var("NUO_TEST_CATALOG_SHA256"),
    ) {
        let dirs = crate::platform::paths::get();
        return Store::new(
            &dirs.state_dir,
            dirs.cache_dir,
            Some((path.into(), pin)),
            false,
        );
    }
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let bin = exe.parent().ok_or("Missing executable directory")?;
    let bundle = if cfg!(debug_assertions) && !bin.ends_with("bin") {
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/discover")
    } else {
        bin.parent()
            .ok_or("Missing installation root")?
            .join("share/nuo-desktop/discover")
    };
    let pin = option_env!("NUO_BUNDLED_CATALOG_SHA256")
        .unwrap_or(include_str!("catalog/bundled.sha256"))
        .trim()
        .to_string();
    let dirs = crate::platform::paths::get();
    Store::new(
        &dirs.state_dir,
        dirs.cache_dir,
        Some((bundle, pin)),
        !cfg!(test) || std::env::var_os("NUO_TEST_PUBLIC_REGISTRY").is_some(),
    )
}

pub async fn load(refresh: bool) -> Result<Catalog, String> {
    store()?.load(refresh).await
}

pub async fn stage(entry: &Entry) -> Result<Staged, String> {
    store()?.stage(entry).await
}

pub async fn cached_artwork() -> Option<artwork::Artwork> {
    artwork::cached(&store().ok()?).await
}
pub async fn listing_artwork(catalog: &Catalog) -> Option<artwork::Artwork> {
    catalog.artwork_in(&store().ok()?).await
}
