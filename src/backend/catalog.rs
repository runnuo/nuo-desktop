//! Reviewed offline packages and signed registry updates.
//! Only a verified private snapshot is handed to the server's owner IPC.
pub(crate) mod artwork;
mod online;
mod package;
#[cfg(test)]
mod tests;

use nuo_protocol::{PluginKind, is_valid_agent_definition_id};
use ring::digest::{SHA256, digest};
use serde::Deserialize;
use std::{
    collections::HashSet,
    fs,
    io::Read,
    path::{Path, PathBuf},
};
use url::Url;

pub use package::Staged;

const MAX_INDEX: usize = 512 * 1024;
const MAX_PACKAGE: usize = 64 * 1024 * 1024;
const BUNDLED_PIN: &str = include_str!("catalog/bundled.sha256");
const INVALID: &str = "This plugin catalog is invalid or incompatible with this version of Nuo.";
const MISSING: &str = "The bundled plugin catalog is missing. Reinstall Desktop with its catalog or refresh the signed catalog.";
const STALE: &str = "The catalog changed. Refresh and review this plugin again.";

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Catalog {
    pub entries: Vec<Entry>,
    #[serde(skip)]
    pub(crate) index_digest: String,
    pub version: u64,
    #[serde(skip)]
    pub source: String,
    schema: u32,
    target: String,
    expires: u64,
}

/// Workflow revisions and composite extensions have no plugin approval verb.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CatalogKind {
    Provider,
    Tool,
    #[serde(rename = "role", alias = "agent")]
    Agent,
    Workflow,
    Extension,
}

impl CatalogKind {
    pub fn plugin(self) -> Option<PluginKind> {
        match self {
            Self::Provider => Some(PluginKind::Provider),
            Self::Tool => Some(PluginKind::Tool),
            Self::Agent => Some(PluginKind::Agent),
            Self::Workflow | Self::Extension => None,
        }
    }

    fn manifest(self) -> &'static str {
        self.plugin().map_or("plugin.toml", |kind| kind.manifest())
    }
}

impl From<PluginKind> for CatalogKind {
    fn from(kind: PluginKind) -> Self {
        match kind {
            PluginKind::Provider => Self::Provider,
            PluginKind::Tool => Self::Tool,
            PluginKind::Agent => Self::Agent,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Entry {
    pub id: String,
    pub kind: CatalogKind,
    pub name: String,
    pub version: String,
    pub description: String,
    pub publisher: String,
    pub endpoint: String,
    pub static_key: bool,
    pub permissions: Vec<String>,
    pub dependencies: Vec<String>,
    #[serde(default)]
    pub required_agents: Vec<String>,
    pub digest: String,
    #[serde(skip)]
    pub source: String,
    #[serde(skip)]
    revision: u64,
    files: Vec<Object>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
struct Object {
    path: String,
    sha256: String,
    size: usize,
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn sha256(bytes: &[u8]) -> String {
    hex(digest(&SHA256, bytes).as_ref())
}

fn valid_digest(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
}

fn regular_file(path: &Path, limit: usize) -> Result<Vec<u8>, String> {
    let meta = path
        .symlink_metadata()
        .map_err(|_| "The catalog file is unavailable.")?;
    if !meta.is_file() || meta.len() > limit as u64 {
        return Err("The catalog contains an unsafe or oversized file.".into());
    }
    let mut bytes = Vec::new();
    fs::File::open(path)
        .and_then(|file| file.take(limit as u64 + 1).read_to_end(&mut bytes))
        .map_err(|_| "Could not read the plugin catalog.")?;
    if bytes.len() > limit {
        return Err("Catalog file larger than expected.".into());
    }
    Ok(bytes)
}

fn safe_directory(path: &Path) -> bool {
    path.symlink_metadata().is_ok_and(|meta| meta.is_dir())
}

fn valid_id(id: &str) -> bool {
    id.len() <= 64 && is_valid_agent_definition_id(id)
}

fn valid_dependencies(ids: &[String]) -> bool {
    ids.len() <= 64
        && ids
            .iter()
            .enumerate()
            .all(|(i, id)| valid_id(id) && !ids[..i].contains(id))
}

fn valid_text(text: &str) -> bool {
    text.len() <= 1024 && !text.chars().any(char::is_control)
}

fn https_endpoint(value: &str) -> bool {
    Url::parse(value).is_ok_and(|url| {
        url.scheme() == "https"
            && url.has_host()
            && url.username().is_empty()
            && url.password().is_none()
            && url.query().is_none()
            && url.fragment().is_none()
    })
}

impl Catalog {
    pub fn source_label(&self) -> String {
        if self.source == online::OFFICIAL_URL {
            format!("Nuo Hub · Signed catalog · Revision {}", self.version)
        } else {
            self.source.clone()
        }
    }

    fn parse(raw: &[u8], source: &str) -> Result<Self, String> {
        let mut catalog: Self = serde_json::from_slice(raw).map_err(|_| INVALID)?;
        if catalog.target != format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH) {
            return Err("This catalog targets a different operating system or CPU.".into());
        }
        if !matches!(catalog.schema, 1 | 2)
            || catalog.version < u64::from(catalog.schema)
            || !(1..=256).contains(&catalog.entries.len())
        {
            return Err(INVALID.into());
        }
        let mut ids = HashSet::new();
        let tools: HashSet<_> = catalog
            .entries
            .iter()
            .filter(|entry| entry.kind == CatalogKind::Tool)
            .map(|entry| entry.id.clone())
            .collect();
        catalog.source = source.to_owned();
        catalog.index_digest = sha256(raw);
        for entry in &mut catalog.entries {
            if !valid_id(&entry.id)
                || !ids.insert(entry.id.clone())
                || !valid_digest(&entry.digest)
                || [&entry.name, &entry.version, &entry.publisher]
                    .iter()
                    .any(|s| s.trim().is_empty() || !valid_text(s))
                || !valid_text(&entry.description)
                || entry.permissions.len() > 64
                || entry.permissions.iter().any(|s| !valid_text(s))
                || (catalog.schema == 1 && entry.kind.plugin().is_none())
                || (entry.kind.plugin().is_some() && !entry.required_agents.is_empty())
                || (!matches!(entry.kind, CatalogKind::Agent | CatalogKind::Extension)
                    && !entry.dependencies.is_empty())
                || !valid_dependencies(&entry.dependencies)
                || !valid_dependencies(&entry.required_agents)
                || entry.dependencies.iter().any(|s| !tools.contains(s))
                || (entry.kind == CatalogKind::Provider && !https_endpoint(&entry.endpoint))
                || (entry.kind != CatalogKind::Provider
                    && (!entry.endpoint.is_empty() || entry.static_key))
            {
                return Err(INVALID.into());
            }
            entry.validate_files()?;
            entry.source = source.to_owned();
            entry.revision = catalog.version;
        }
        Ok(catalog)
    }
}

struct Store {
    bundle: PathBuf,
    pin: String,
    online: Option<online::Registry>,
}

impl Store {
    fn configured() -> Result<Self, String> {
        let exe = std::env::current_exe().map_err(|_| MISSING)?;
        let bin = exe.parent().ok_or(MISSING)?;
        let bundle = if cfg!(debug_assertions) && !bin.ends_with("bin") {
            Path::new(env!("CARGO_MANIFEST_DIR")).join("target/discover")
        } else {
            bin.parent()
                .ok_or(MISSING)?
                .join("share/nuo-desktop/discover")
        };
        Ok(Self {
            bundle,
            pin: option_env!("NUO_BUNDLED_CATALOG_SHA256")
                .unwrap_or(BUNDLED_PIN)
                .trim()
                .to_owned(),
            online: online::Registry::configured()?,
        })
    }

    async fn load(&self, refresh: bool) -> Result<Catalog, String> {
        if let Some(registry) = &self.online {
            if refresh {
                return registry.refresh().await;
            }
            if let Some(catalog) = registry.cached()? {
                return Ok(catalog);
            }
        }
        if !safe_directory(&self.bundle) {
            return Err(MISSING.into());
        }
        let bytes = regular_file(&self.bundle.join("catalog.json"), MAX_INDEX)?;
        if sha256(&bytes) != self.pin {
            return Err("The bundled catalog differs from this Desktop build. Reinstall the matching package set.".into());
        }
        let catalog = Catalog::parse(&bytes, "Bundled")?;
        if catalog.expires != 0 || catalog.version != 1 {
            return Err(INVALID.into());
        }
        Ok(catalog)
    }
}

pub async fn load(refresh: bool) -> Result<Catalog, String> {
    let store = Store::configured()?;
    if refresh || store.online.is_none() {
        return store.load(refresh).await;
    }
    let registry = store.online.as_ref().ok_or(INVALID)?;
    match registry.cached() {
        Ok(Some(catalog)) => Ok(catalog),
        // Once a signed catalog has been accepted, never silently fall back
        // below its revision floor if it expires or its cache is damaged.
        Err(_) => registry.refresh().await,
        Ok(None) => {
            // Bound the initial network wait for first-run offline users.
            let fetch =
                tokio::time::timeout(std::time::Duration::from_secs(6), registry.refresh()).await;
            match fetch {
                Ok(Ok(catalog)) => Ok(catalog),
                failed => store.load(false).await.map_err(|_| match failed {
                    Ok(Err(reason)) => reason,
                    _ => "Plugin registry timed out. Check your network and retry.".into(),
                }),
            }
        }
    }
}

pub async fn stage(entry: &Entry) -> Result<Staged, String> {
    Store::configured()?.stage(entry).await
}
