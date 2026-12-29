//! Opt-in release smoke test. Use a disposable profile and an explicitly reviewed revision.
use super::*;
use crate::platform::paths::TestDesktopPathsGuard;
use std::sync::Arc;

#[tokio::test]
#[ignore = "requires an approved live Nuo Hub revision, internet and matching private plugin host"]
async fn signed_https_release_installs_into_an_empty_profile() {
    let revision = std::env::var("NUO_TEST_PUBLIC_REGISTRY")
        .expect("set NUO_TEST_PUBLIC_REGISTRY to the approved release revision")
        .parse::<u64>()
        .expect("specify the approved revision");
    let dir = tempfile::tempdir().unwrap();
    let _guard = TestDesktopPathsGuard::install(dir.path());
    let (tx, _rx) = UiSender::channel(1024);
    let wake: WakeFn = Arc::new(|| {});
    let mut manager = BackendManager::new();
    manager
        .connect(StartupMode::Local, None, wake.clone())
        .await
        .unwrap();
    // Exercise the same automatic fetch as Connect provider before forcing
    // a refresh. An offline fallback cannot satisfy either assertion.
    let initial = catalog::load(false).await.unwrap();
    assert_eq!(initial.version, revision);
    let Outcome::Browse(view, installed) = manager
        .discover_op(Operation::Browse { refresh: true }, &tx, &wake)
        .await
        .unwrap()
    else {
        panic!("expected the signed catalog")
    };
    assert!(installed.is_empty());
    assert_eq!(initial, view);
    assert_eq!(
        view.source,
        "https://runnuo-hub.github.io/registry/stable/linux-x86_64/"
    );
    assert_eq!(view.version, revision);
    let icons = catalog::listing_artwork(&view)
        .await
        .expect("signed listing artwork");
    assert_eq!(icons.catalog_sha256, view.index_digest);
    assert!(view.entries.iter().any(|e| e.id == "commandcode-goat"));
    let mut entries = view.entries.clone();
    entries.sort_by_key(|entry| match entry.kind {
        catalog::CatalogKind::Provider => 0,
        catalog::CatalogKind::Tool => 1,
        catalog::CatalogKind::Agent => 2,
        _ => 3,
    });
    let mut rows = vec![];
    for entry in &entries {
        let packages: Vec<_> = view
            .resolve(&entry.id)
            .unwrap()
            .into_iter()
            .map(|e| Package {
                entry: e.clone(),
                before: Package::current(e, &rows),
            })
            .collect();
        let Outcome::Preview(plan) = manager
            .discover_op(Operation::Preview(packages.clone()), &tx, &wake)
            .await
            .unwrap()
        else {
            panic!("missing preview")
        };
        let op = Operation::Install(packages, Some(plan));
        let Outcome::Installed(installed) = manager
            .discover_op(op, &tx, &wake)
            .await
            .unwrap_or_else(|error| panic!("could not install {}: {error}", entry.id))
        else {
            panic!("missing inventory for {}", entry.id)
        };
        rows = installed;
        let before = Package::current(entry, &rows);
        assert_eq!(
            (Package {
                entry: entry.clone(),
                before
            })
            .change(),
            Ok(Change::Keep),
            "{}",
            entry.id
        );
        println!(
            "Verified {} {} from the signed HTTPS release",
            entry.id, entry.version
        );
    }
    let Outcome::Connections(connections) = manager
        .discover_op(Operation::Connections, &tx, &wake)
        .await
        .unwrap()
    else {
        panic!("expected the connection list")
    };
    assert!(
        connections.rows.is_empty(),
        "installation created an account"
    );
    manager.disconnect().await;
    manager
        .connect(StartupMode::Managed, None, wake.clone())
        .await
        .unwrap();
    let Outcome::Browse(reopened, installed) = manager
        .discover_op(Operation::Browse { refresh: false }, &tx, &wake)
        .await
        .unwrap()
    else {
        panic!("catalog missing after restart")
    };
    assert_eq!(view, reopened);
    for entry in entries {
        let before = Package::current(&entry, &installed);
        assert_eq!((Package { entry, before }).change(), Ok(Change::Keep));
    }
    manager.disconnect().await;
}
