//! State transitions shared by provider setup and the extension browser.
mod connections;
use super::{ActiveBackendKind, AppState, BackendCmd, ProviderKey, TextBuf, UserAction};
use crate::backend::catalog::{Catalog, CatalogKind, Entry};
pub use connections::{ConnectionAction, ConnectionInfo, ConnectionList, ConnectionTarget};
use nuo_protocol::{PluginAdmission, PluginInventory};
use optics_app::ui::patterns::ToastLevel;
use uuid::Uuid;

#[derive(Debug, Default, Copy, Clone, PartialEq, Eq)]
pub enum DiscoverFilter {
    #[default]
    All,
    Providers,
    Tools,
    Agents,
    Workflows,
    Scenarios,
    Installed,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum DiscoverStep {
    #[default]
    Closed,
    Browse,
    Connections,
    ChooseProvider,
    PickModel,
    Rename,
    Delete,
    Review,
    Connect,
    Models,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DiscoverAction {
    Open(DiscoverFilter),
    Resume,
    Connections,
    AddConnection,
    PickModel,
    Pick(String, String),
    ChooseProvider(String),
    Account(String),
    Rename,
    ConfirmRename,
    Delete,
    ConfirmDelete,
    Goat,
    SignIn,
    CopyLoginUrl,
    CopyLoginCode,
    Filter(DiscoverFilter),
    Review(String),
    Manage(String),
    ToggleDetails(usize),
    CopyDigest(usize),
    ConfirmReview,
    Connect,
    Model(String),
    EditKey,
    Refresh,
    Back,
    Close,
}

#[derive(Debug, Clone, Default)]
pub struct DiscoverItem {
    pub oauth: bool,
    pub id: String,
    pub name: String,
    pub description: String,
    pub version: String,
    pub digest: String,
    pub publisher: String,
    pub endpoint: String,
    pub permissions: Vec<String>,
    pub status: String,
    pub cta: String,
    pub filter: DiscoverFilter,
    pub enabled: bool,
    pub installed: bool,
    pub can_connect: bool,
}

/// A scenario is a shortcut to an agent. Review and artwork use the same package.
pub(crate) fn package_id(listing_id: &str) -> &str {
    listing_id.strip_prefix("scenario/").unwrap_or(listing_id)
}

pub struct LoginPrompt {
    pub url: String,
    pub code: String,
}
impl std::fmt::Debug for LoginPrompt {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("LoginPrompt([redacted])")
    }
}
pub struct Discover {
    pub login: Option<LoginPrompt>,
    pub signing_in: bool,
    pub step: DiscoverStep,
    pub filter: DiscoverFilter,
    pub query: TextBuf,
    pub model_query: TextBuf,
    pub focus_search: bool,
    pub key: TextBuf,
    pub connection_query: TextBuf,
    pub connection_name: TextBuf,
    pub connections: Option<ConnectionList>,
    pub focus_name: bool,
    account: Option<String>,
    requested_provider: Option<String>,
    in_connections: bool,
    pub busy: bool,
    pub progress: Option<InstallProgress>,
    pub error: Option<String>,
    pub source: String,
    pub items: Vec<DiscoverItem>,
    pub review: Vec<DiscoverItem>,
    pub expanded_package: Option<usize>,
    pub selected: Option<DiscoverItem>,
    catalog: Option<Catalog>,
    pub(crate) artwork: Option<std::sync::Arc<crate::backend::catalog::artwork::Artwork>>,
    pending: Option<Uuid>,
    artwork_request: Option<Uuid>,
    shortcut: bool,
    installed: Vec<Installed>,
    plan: Vec<Package>,
}

impl Default for Discover {
    fn default() -> Self {
        Self {
            login: None,
            signing_in: false,
            step: DiscoverStep::Closed,
            filter: DiscoverFilter::All,
            query: TextBuf::new(256, ""),
            model_query: TextBuf::new(256, ""),
            focus_search: false,
            key: TextBuf::new(8192, ""),
            connection_query: TextBuf::new(256, ""),
            connection_name: TextBuf::new(512, ""),
            connections: None,
            focus_name: false,
            account: None,
            requested_provider: None,
            in_connections: false,
            busy: false,
            progress: None,
            error: None,
            source: String::new(),
            items: vec![],
            review: vec![],
            expanded_package: None,
            selected: None,
            catalog: None,
            artwork: None,
            pending: None,
            artwork_request: None,
            shortcut: false,
            installed: vec![],
            plan: vec![],
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Installed {
    kind: CatalogKind,
    id: String,
    version: String,
    digest: Option<String>,
    admission: PluginAdmission,
    member: bool,
}

#[cfg(test)]
impl Installed {
    pub(crate) fn trusted(entry: &Entry) -> Self {
        Self {
            kind: entry.kind,
            id: entry.id.clone(),
            version: entry.version.clone(),
            digest: Some(entry.digest.clone()),
            admission: PluginAdmission::Trusted,
            member: false,
        }
    }
}

pub fn inventory(plugins: &PluginInventory) -> Vec<Installed> {
    plugins
        .entries
        .iter()
        .map(|p| Installed {
            kind: p.kind.into(),
            id: p.id.clone(),
            version: p.version.clone().unwrap_or_default(),
            digest: p.digest.clone(),
            admission: p.admission,
            member: p.origin.is_some(),
        })
        .chain(plugins.extensions.iter().map(|r| Installed {
            kind: CatalogKind::Extension,
            id: r.metadata.id.clone(),
            version: r.metadata.version.clone(),
            digest: Some(r.digest.clone()),
            admission: PluginAdmission::NotRequired,
            member: false,
        }))
        .chain(plugins.bundles.iter().map(|r| Installed {
            kind: CatalogKind::Workflow,
            id: r.manifest.id.clone(),
            version: r.manifest.version.clone(),
            digest: Some(r.digest.clone()),
            admission: PluginAdmission::NotRequired,
            member: r.manifest.origin.is_some(),
        }))
        .collect()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Package {
    pub entry: Entry,
    pub before: Option<Installed>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Operation {
    Browse {
        refresh: bool,
    },
    Install(Vec<Package>),
    Connections,
    Manage {
        name: String,
        provider: String,
        action: ConnectionAction,
    },
    Provider {
        entry: Box<Entry>,
        action: ProviderAction,
    },
    Default,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ProviderAction {
    Save {
        target: ConnectionTarget,
        key: ProviderKey,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct Request {
    pub id: Uuid,
    pub op: Operation,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InstallPhase {
    Preparing,
    Installing,
    Verifying,
}

/// The index refers to the immutable list shown at review time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InstallProgress {
    pub phase: InstallPhase,
    pub index: usize,
}

#[derive(Debug)]
pub enum Outcome {
    Default(Option<(String, String)>),
    Browse(Catalog, Vec<Installed>),
    Progress(InstallProgress),
    Installed(Vec<Installed>),
    Connections(ConnectionList),
    Selected(String, String),
}

#[derive(Debug)]
pub struct Reply {
    pub id: Uuid,
    pub result: Result<Outcome, String>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Change {
    Install,
    Update,
    Approve,
    Keep,
}

impl Package {
    pub fn current(entry: &Entry, installed: &[Installed]) -> Option<Installed> {
        installed
            .iter()
            // Multiple immutable revisions may coexist, even at one version.
            .find(|p| {
                p.id == entry.id
                    && p.kind == entry.kind
                    && (entry.kind.plugin().is_some()
                        || (!p.member
                            && p.digest.as_ref() == Some(&entry.digest)
                            && p.version == entry.version))
            })
            .cloned()
    }

    pub fn change(&self) -> Result<Change, String> {
        let Some(old) = &self.before else {
            return Ok(Change::Install);
        };
        if self.entry.kind.plugin().is_none() {
            return if Self::current(&self.entry, std::slice::from_ref(old)).is_some() {
                Ok(Change::Keep)
            } else {
                Err("Refresh the catalog".into())
            };
        }
        if old.member
            || matches!(
                old.admission,
                PluginAdmission::Revoked | PluginAdmission::Invalid | PluginAdmission::Expired
            )
        {
            return Err("Manage in Server".into());
        }
        let Some(digest) = &old.digest else {
            return Err("Missing digest".into());
        };
        if digest == &self.entry.digest {
            return match old.admission {
                PluginAdmission::Trusted | PluginAdmission::NotRequired => Ok(Change::Keep),
                PluginAdmission::Pending | PluginAdmission::DigestChanged => Ok(Change::Approve),
                _ => Err("Manage in Server".into()),
            };
        }
        let newer = semver::Version::parse(&self.entry.version)
            .ok()
            .zip(semver::Version::parse(&old.version).ok())
            .is_some_and(|(new, old)| new.cmp_precedence(&old).is_gt());
        if newer {
            Ok(Change::Update)
        } else {
            Err("Version conflict".into())
        }
    }
    fn item(&self) -> DiscoverItem {
        let e = &self.entry;
        let provider = e.kind == CatalogKind::Provider;
        let (status, cta, enabled) = match self.change() {
            Ok(Change::Keep) if e.kind == CatalogKind::Extension => {
                ("Installed".into(), "Open Server", true)
            }
            Ok(Change::Keep) if e.kind == CatalogKind::Workflow => {
                ("Installed".into(), "Configure", true)
            }
            Ok(Change::Keep) if provider => ("Installed".into(), "Add connection", true),
            Ok(Change::Keep) if e.kind == CatalogKind::Agent => {
                ("Installed".into(), "Use agent", true)
            }
            Ok(Change::Keep) => ("Installed".into(), "Installed", false),
            Ok(Change::Approve) => ("Approval required".into(), "Review", true),
            Ok(Change::Install) => (String::new(), "Install", true),
            Ok(Change::Update) => (format!("Update to {}", e.version), "Review update", true),
            Err(problem) => (problem, "Unavailable", false),
        };
        DiscoverItem {
            oauth: provider && !e.static_key,
            installed: self.before.is_some(),
            can_connect: provider && self.change() == Ok(Change::Keep),
            id: e.id.clone(),
            name: e.name.clone(),
            description: e.description.clone(),
            version: e.version.clone(),
            digest: e.digest.clone(),
            publisher: e.publisher.clone(),
            endpoint: e.endpoint.clone(),
            permissions: e.permissions.clone(),
            status,
            cta: cta.into(),
            enabled,
            filter: match e.kind {
                CatalogKind::Provider => DiscoverFilter::Providers,
                CatalogKind::Tool => DiscoverFilter::Tools,
                CatalogKind::Agent => DiscoverFilter::Agents,
                CatalogKind::Workflow | CatalogKind::Extension => DiscoverFilter::Workflows,
            },
        }
    }
}

// A scenario is a view of an agent plus its declared dependencies. All
// packages are reviewed together, including native tools and their grants.
const SCENARIOS: &[(&str, &str, &str)] = &[
    (
        "developer",
        "Development",
        "Edit files, search code, run commands and browse the web.",
    ),
    (
        "operator",
        "System administration",
        "Inspect and manage systems. This agent can operate outside the workspace.",
    ),
    (
        "philosophist",
        "Philosophy research",
        "Explore a local corpus and look up web sources.",
    ),
];

impl Discover {
    pub(super) fn accept_artwork(
        &mut self,
        icons: std::sync::Arc<crate::backend::catalog::artwork::Artwork>,
    ) {
        if self
            .catalog
            .as_ref()
            .is_some_and(|c| c.index_digest == icons.catalog_sha256)
            && self.artwork.is_none()
        {
            self.artwork = Some(icons);
        }
    }

    pub fn scenario_tools(&self, id: &str) -> usize {
        self.catalog
            .as_ref()
            .and_then(|c| c.entries.iter().find(|e| e.id == package_id(id)))
            .map_or(0, |e| e.dependencies.len())
    }

    pub fn active(&self) -> bool {
        self.step != DiscoverStep::Closed
    }

    pub fn modal(&self) -> bool {
        !matches!(
            self.step,
            DiscoverStep::Closed | DiscoverStep::Browse | DiscoverStep::Connections
        )
    }

    // Keep only navigation state. A new visit checks the current runtime's inventory.
    pub fn leave(&mut self) {
        let filter = self.filter;
        let query = self.query.as_str().into_owned();
        *self = Self::default();
        self.filter = filter;
        self.query.set(&query);
    }

    fn browse(&mut self) {
        self.step = DiscoverStep::Browse;
        self.in_connections = false;
        self.connection_name.set("");
        self.focus_name = false;
        self.account = None;
        self.requested_provider = None;
        self.selected = None;
        self.plan.clear();
        self.review.clear();
        self.expanded_package = None;
        self.key = TextBuf::new(8192, "");
        self.model_query.set("");
        self.error = None;
        self.login = None;
        self.signing_in = false;
        self.shortcut = false;
    }

    pub fn request(&mut self, op: Operation) -> Vec<BackendCmd> {
        let id = Uuid::new_v4();
        self.pending = Some(id);
        if matches!(op, Operation::Browse { .. } | Operation::Connections) {
            self.artwork_request =
                (self.in_connections && matches!(op, Operation::Connections)).then_some(id);
        }
        self.busy = true;
        self.progress = matches!(&op, Operation::Install(packages) if !packages.is_empty())
            .then_some(InstallProgress {
                phase: InstallPhase::Preparing,
                index: 0,
            });
        self.error = None;
        vec![BackendCmd::Discover(Box::new(Request { id, op }))]
    }

    fn set_inventory(&mut self, installed: Vec<Installed>) {
        let Some(catalog) = &self.catalog else {
            return;
        };
        self.items = catalog
            .entries
            .iter()
            .map(|e| {
                Package {
                    entry: e.clone(),
                    before: Package::current(e, &installed),
                }
                .item()
            })
            .collect();
        for (id, name, description) in SCENARIOS {
            if let Some(agent) = self
                .items
                .iter()
                .find(|p| p.id == *id && p.filter == DiscoverFilter::Agents)
                .cloned()
            {
                self.items.push(DiscoverItem {
                    id: format!("scenario/{id}"),
                    name: (*name).into(),
                    description: (*description).into(),
                    filter: DiscoverFilter::Scenarios,
                    ..agent
                });
            }
        }
        self.items
            .sort_by_key(|item| (item.id != "commandcode-goat", item.name.to_lowercase()));
        self.installed = installed;
    }

    pub fn can_connect_provider(&self) -> bool {
        self.plan.last().is_some_and(|package| {
            package.entry.kind == CatalogKind::Provider && package.change() == Ok(Change::Keep)
        })
    }

    fn choose(&mut self, id: &str) -> Result<(), String> {
        let selected = self
            .items
            .iter()
            .find(|item| item.id == id && item.enabled)
            .cloned()
            .ok_or("Package unavailable. Refresh the catalog.")?;
        let entries = &self
            .catalog
            .as_ref()
            .ok_or("Open Extensions first.")?
            .entries;
        let key = package_id(id);
        let entry = entries
            .iter()
            .find(|e| e.id == key)
            .ok_or("Missing extension.")?;
        let mut plan = Vec::new();
        // Only agent installs include a reviewed tool approval plan. A
        // workflow installation is always a single immutable revision.
        if entry.kind == CatalogKind::Agent {
            for dependency in &entry.dependencies {
                let tool = entries
                    .iter()
                    .find(|e| e.kind == CatalogKind::Tool && e.id == *dependency)
                    .ok_or_else(|| format!("Required tool {dependency} is missing."))?;
                plan.push(Package {
                    entry: tool.clone(),
                    before: Package::current(tool, &self.installed),
                });
            }
        }
        plan.push(Package {
            entry: entry.clone(),
            before: Package::current(entry, &self.installed),
        });
        for p in &plan {
            p.change()
                .map_err(|why| format!("{} · {why}", p.entry.name))?;
        }
        self.review = plan.iter().map(Package::item).collect();
        if entry.kind.plugin().is_none()
            && let Some(item) = self.review.last_mut()
        {
            let setup = if entry.kind == CatalogKind::Extension {
                "Activate members separately in Server, then configure schedules in Workflows."
            } else {
                "Configure this workflow in Workflows."
            };
            item.permissions.insert(0, setup.into());
            for id in &entry.dependencies {
                let status = match self
                    .installed
                    .iter()
                    .find(|p| p.kind == CatalogKind::Tool && p.id == *id)
                {
                    Some(p)
                        if matches!(
                            p.admission,
                            PluginAdmission::Trusted | PluginAdmission::NotRequired
                        ) =>
                    {
                        "installed"
                    }
                    Some(_) => "review approval in Server",
                    None => "install separately in Extensions → Tools",
                };
                item.permissions
                    .push(format!("Required tool · {id} · {status}"));
            }
            for id in &entry.required_agents {
                item.permissions.push(format!("Required agent · {id}"));
            }
        }
        self.selected = Some(selected);
        self.plan = plan;
        self.step = DiscoverStep::Review;
        self.error = None;
        Ok(())
    }

    fn provider(&mut self, action: ProviderAction) -> Vec<BackendCmd> {
        let Some(pkg) = self
            .plan
            .last()
            .filter(|p| p.entry.kind == CatalogKind::Provider)
        else {
            return vec![];
        };
        self.request(Operation::Provider {
            entry: Box::new(pkg.entry.clone()),
            action,
        })
    }
}

impl AppState {
    pub fn supports_extension_install(&self) -> bool {
        self.is_local() || self.active_kind() == Some(ActiveBackendKind::LocalDaemon)
    }

    pub fn extension_install_blocker(&self) -> Option<&'static str> {
        if !self.supports_extension_install() {
            Some("Use Standalone or a local Socket connection to install extensions.")
        } else if !self.is_idle() || self.session.first_prompt.is_some() {
            Some("Finish the current turn before installing extensions.")
        } else {
            None
        }
    }
}

pub fn apply(state: &mut AppState, action: DiscoverAction) -> Vec<BackendCmd> {
    use DiscoverAction as A;
    if state.discover.signing_in {
        let d = &mut state.discover;
        if let A::Close | A::Back = action {
            let cancel = d.pending.take();
            let mut commands: Vec<_> = cancel.into_iter().map(BackendCmd::CancelSignIn).collect();
            if action == A::Back {
                d.busy = false;
                d.signing_in = false;
                commands.extend(d.exit_setup());
            } else {
                d.leave();
                state.focus_draft = true;
            }
            return commands;
        }
        if let Some(prompt) = &d.login {
            let text = match action {
                A::CopyLoginUrl => &prompt.url,
                A::CopyLoginCode if !prompt.code.is_empty() => &prompt.code,
                _ => return vec![],
            };
            return vec![BackendCmd::CopyLogin(ProviderKey(text.clone()))];
        }
    }
    // A read-only catalog fetch must never trap the user on the page.
    if state.discover.busy
        && action == A::Back
        && (state.discover.step == DiscoverStep::ChooseProvider
            || (state.discover.step == DiscoverStep::PickModel && state.discover.account.is_none())
            || (state.discover.step == DiscoverStep::Review
                && state.discover.can_connect_provider()))
    {
        let d = &mut state.discover;
        d.pending = None;
        d.busy = false;
    }
    if state.discover.busy
        && (state.discover.modal()
            || !matches!(
                action,
                A::Resume
                    | A::Connections
                    | A::PickModel
                    | A::Open(_)
                    | A::Filter(_)
                    | A::Close
                    | A::Back
                    | A::Goat
            ))
    {
        return vec![];
    }
    let owner = state.active_kind() == Some(ActiveBackendKind::LocalDaemon);
    let blocker = state.extension_install_blocker();
    let connection_blocker =
        blocker.map(|_| "Finish the current turn before changing connections.");
    let d = &mut state.discover;
    match action {
        A::Connections | A::PickModel if !d.modal() || d.step == DiscoverStep::PickModel => {
            super::reducer::close_modals(state);
            super::reducer::close_palette(state);
            state.local_provider = Default::default();
            state.find.open = false;
            state.focus_draft = false;
            let d = &mut state.discover;
            d.connection_query.set("");
            d.connections = None;
            d.pending = None;
            d.busy = false;
            d.show_connections();
            d.focus_search = true;
            if owner {
                if action == A::PickModel {
                    d.step = DiscoverStep::PickModel;
                }
                return d.request(Operation::Connections);
            }
        }
        A::Resume | A::Open(_) | A::Goat
            if !d.modal() || d.step == DiscoverStep::ChooseProvider =>
        {
            let was_open = d.step == DiscoverStep::Browse;
            super::reducer::close_modals(state);
            super::reducer::close_palette(state);
            state.local_provider = Default::default();
            state.find.open = false;
            state.focus_draft = false;
            let d = &mut state.discover;
            if !was_open {
                d.browse();
            }
            if !matches!(action, A::Resume) {
                d.query.set("");
                d.filter = if let A::Open(filter) = action {
                    filter
                } else {
                    DiscoverFilter::Providers
                };
            }
            d.focus_search = true;
            d.shortcut = action == A::Goat;
            if !was_open {
                return d.request(Operation::Browse { refresh: false });
            }
            if !d.busy && std::mem::take(&mut d.shortcut) {
                return apply(state, A::Review("commandcode-goat".into()));
            }
        }
        A::Back if d.step == DiscoverStep::PickModel => {
            d.leave();
            state.focus_draft = true;
        }
        A::Back if d.connections_page() && d.modal() => return d.back_to_connections(),
        A::Back if d.modal() => {
            // A failed install may already have installed some dependencies.
            let refresh = d.step != DiscoverStep::Review || d.error.is_some();
            d.browse();
            if refresh {
                return d.request(Operation::Browse { refresh: false });
            }
        }
        A::Close | A::Back => {
            d.leave();
            state.focus_draft = true;
        }
        A::Filter(filter) if d.step == DiscoverStep::Browse => {
            d.filter = filter;
            d.shortcut = false;
        }
        A::Refresh if d.step == DiscoverStep::Browse => {
            return d.request(Operation::Browse { refresh: true });
        }
        A::Manage(id)
            if d.step == DiscoverStep::Browse
                && d.items.iter().any(|item| item.id == id && item.installed) =>
        {
            let commands = super::reducer::apply_action(
                state,
                UserAction::OpenPluginTab(super::PluginTab::Server),
            );
            state.plugin_search_buf.set(package_id(&id));
            return commands;
        }
        A::Review(id) if d.step == DiscoverStep::Browse => {
            if let Err(error) = d.choose(&id) {
                d.error = Some(error);
            } else if blocker.is_none() && d.can_connect_provider() {
                return d.request(Operation::Connections);
            }
        }
        A::ToggleDetails(index) if d.step == DiscoverStep::Review && index < d.review.len() => {
            d.expanded_package = (d.expanded_package != Some(index)).then_some(index);
        }
        A::CopyDigest(index)
            if d.step == DiscoverStep::Review
                && d.expanded_package == Some(index)
                && let Some(package) = d.review.get(index) =>
        {
            return vec![BackendCmd::CopyToClipboard(package.digest.clone())];
        }
        A::ConfirmReview if d.step == DiscoverStep::Review && !d.plan.is_empty() => {
            if let Some(message) = blocker {
                d.error = Some(message.into());
            } else if d.can_connect_provider() {
                return d.request(Operation::Connections);
            } else {
                return d.request(Operation::Install(d.plan.clone()));
            }
        }
        _ if owner => return d.apply_connection(action, connection_blocker),
        _ => {}
    }
    vec![]
}

pub fn login_pending(d: &mut Discover, id: Uuid, prompt: LoginPrompt) {
    if d.signing_in && d.pending == Some(id) {
        d.login = Some(prompt);
    }
}

pub fn receive(state: &mut AppState, reply: Reply) -> Vec<BackendCmd> {
    let d = &mut state.discover;
    if d.pending != Some(reply.id) {
        return vec![];
    }
    if !matches!(reply.result, Ok(Outcome::Progress(_))) {
        d.pending = None;
        d.busy = false;
        d.progress = None;
        d.login = None;
        d.signing_in = false;
    }
    let result = match reply.result {
        Ok(result) => result,
        Err(err) => {
            d.error = Some(err);
            return vec![];
        }
    };
    match result {
        Outcome::Progress(progress) => {
            if d.progress.is_some() && progress.index < d.review.len() {
                d.progress = Some(progress);
            }
        }
        Outcome::Default(route) => {
            state.plugin_model = route;
        }
        Outcome::Browse(catalog, installed) => {
            d.source = catalog.source_label();
            if d.artwork
                .as_ref()
                .is_some_and(|icons| icons.catalog_sha256 != catalog.index_digest)
            {
                d.artwork = None;
            }
            d.catalog = Some(catalog);
            d.set_inventory(installed);
            if d.step == DiscoverStep::ChooseProvider {
                if let Some(provider) = d.requested_provider.clone() {
                    d.choose_provider(&provider);
                }
                return vec![];
            }
            if std::mem::take(&mut d.shortcut) {
                return apply(state, DiscoverAction::Review("commandcode-goat".into()));
            }
        }
        Outcome::Installed(installed) => {
            let Some(pkg) = d.plan.pop() else {
                return vec![];
            };
            // Complete the review with the server's verified inventory. Connecting
            // an account is a separate user action, even for the GOAT shortcut.
            d.browse();
            d.set_inventory(installed);
            let mut commands = vec![BackendCmd::RefreshPlugins];
            let message = match pkg.entry.kind {
                CatalogKind::Provider => match pkg.change() {
                    Ok(Change::Update) => "Provider updated",
                    Ok(Change::Approve) => "Provider approved",
                    _ => "Installed. Add a connection anytime.",
                },
                CatalogKind::Agent => {
                    state.selected_role = Some(pkg.entry.id);
                    commands.push(BackendCmd::SaveConfig(state.config_snapshot()));
                    "Agent selected for new threads"
                }
                CatalogKind::Tool => "Plugin installed",
                CatalogKind::Workflow | CatalogKind::Extension => {
                    let (tab, message) = if pkg.entry.kind == CatalogKind::Extension {
                        (
                            super::PluginTab::Server,
                            "Extension installed. Activate members in Server.",
                        )
                    } else {
                        (
                            super::PluginTab::Workflows,
                            "Workflow installed. Configure it in Workflows.",
                        )
                    };
                    commands.extend(super::reducer::apply_action(
                        state,
                        UserAction::OpenPluginTab(tab),
                    ));
                    message
                }
            };
            state.toast(message, ToastLevel::Success);
            return commands;
        }
        Outcome::Connections(list) => return connections::received(state, list),
        Outcome::Selected(provider, model) => {
            state.plugin_model = Some((provider, model));
            state.discover.leave();
            state.focus_draft = true;
            state.toast("Model selected for new threads", ToastLevel::Success);
        }
    }
    vec![]
}

#[cfg(test)]
mod tests;
