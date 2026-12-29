//! Opt-in release smoke test. Use a disposable profile and an explicitly reviewed revision.
use super::*;
use crate::platform::paths::TestDesktopPathsGuard;
use nuo_protocol::{SkillPackagePlan, SkillPackageRequest};
use std::{fs, path::Path, sync::Arc};

#[tokio::test]
#[ignore = "requires an approved live Nuo Hub revision, internet and matching private plugin host"]
async fn signed_https_release_installs_into_an_empty_profile() {
    let revision = std::env::var("NUO_TEST_PUBLIC_REGISTRY")
        .expect("set NUO_TEST_PUBLIC_REGISTRY to the approved release revision")
        .parse::<u64>()
        .expect("specify the approved revision");
    verify_installation(Some(revision)).await;
}

#[tokio::test]
#[ignore = "requires a reviewed offline catalog with all six package kinds and a private plugin host"]
async fn pinned_schema3_candidate_installs_into_an_empty_profile() {
    std::env::var_os("NUO_TEST_CATALOG_DIR").expect("provide a reviewed offline catalog");
    std::env::var("NUO_TEST_CATALOG_SHA256").expect("provide its independently verified digest");
    verify_installation(None).await;
}

async fn verify_installation(public_revision: Option<u64>) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir
        .path()
        .canonicalize()
        .unwrap()
        .join("long-profile-".repeat(10));
    let _guard = TestDesktopPathsGuard::install(&root);
    let skills = root.join("data/runtime/nuo-server/data/skills");
    let (tx, _rx) = UiSender::channel(1024);
    let wake: WakeFn = Arc::new(|| {});
    let mut manager = BackendManager::new();
    manager
        .connect(StartupMode::Local, None, wake.clone())
        .await
        .unwrap();
    // Exercise the same automatic fetch as Connect provider before forcing
    // a refresh. Check the origin separately so fallback cannot pass the live test.
    let initial = catalog::load(false).await.unwrap();
    let Outcome::Browse(view, installed) = manager
        .discover_op(Operation::Browse { refresh: true }, &tx, &wake)
        .await
        .unwrap()
    else {
        panic!("expected a catalog")
    };
    assert!(installed.is_empty());
    assert_eq!(initial, view);
    if let Some(revision) = public_revision {
        assert_eq!(
            view.source,
            "https://runnuo-hub.github.io/registry/stable/linux-x86_64/"
        );
        assert_eq!(view.version, revision);
        if revision == 5 {
            assert_eq!(view.entries.len(), 32);
        }
        let icons = catalog::listing_artwork(&view)
            .await
            .expect("signed listing artwork");
        assert_eq!(icons.catalog_sha256, view.index_digest);
    } else {
        assert_eq!(view.source, "Bundled");
        assert_eq!(view.version, 1);
        for kind in [
            catalog::CatalogKind::Provider,
            catalog::CatalogKind::Tool,
            catalog::CatalogKind::Agent,
            catalog::CatalogKind::Workflow,
            catalog::CatalogKind::Skill,
            catalog::CatalogKind::Bundle,
        ] {
            assert!(
                view.entries.iter().any(|e| e.kind == kind),
                "missing {kind:?}"
            );
        }
    }
    assert!(view.entries.iter().any(|e| e.id == "commandcode-goat"));
    // The first preview and install use separate private runtimes. Force the
    // Unix socket alias to change between them while the skill path stays fixed.
    let mut entries = view.entries.clone();
    entries.sort_by_key(|entry| match entry.kind {
        catalog::CatalogKind::Skill => 0,
        catalog::CatalogKind::Provider => 1,
        catalog::CatalogKind::Tool => 2,
        catalog::CatalogKind::Agent => 3,
        _ => 4,
    });
    assert_eq!(entries[0].kind, catalog::CatalogKind::Skill);
    let mut reviewed_skills = vec![];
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
        if entry.kind == catalog::CatalogKind::Skill {
            let skill = plan.items.last().unwrap().skill.as_ref().unwrap();
            assert_eq!(Path::new(&skill.path), skills.join(&entry.id));
            assert!(!Path::new(&skill.path).exists());
            reviewed_skills.push(skill.clone());
        }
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
            "Verified {} {} from {}",
            entry.id, entry.version, view.source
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
    let records = manager
        .package_request(ControlRequest::ManageSkillPackage {
            request: SkillPackageRequest::List {
                target: SkillInstallTarget::User,
            },
        })
        .await
        .unwrap();
    let receipts: Vec<SkillPackagePlan> = serde_json::from_str(&records).unwrap();
    assert_eq!(receipts.len(), reviewed_skills.len());
    for skill in reviewed_skills {
        let receipt = receipts.iter().find(|r| r.name == skill.name).unwrap();
        assert_eq!(receipt.path, skill.path);
        assert_eq!(receipt.digest, skill.digest);
        assert_eq!(receipt.files, skill.files);
        assert!(!receipt.modified);
        let file = skills.join(&skill.name).join("SKILL.md");
        assert!(file.symlink_metadata().unwrap().is_file());
        assert_eq!(fs::read_to_string(file).unwrap(), skill.instructions);
    }
    for entry in entries {
        let before = Package::current(&entry, &installed);
        assert_eq!((Package { entry, before }).change(), Ok(Change::Keep));
    }
    manager.disconnect().await;
}
