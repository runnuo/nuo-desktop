//! Workspace navigation, extension discovery and provider setup.
mod connections;
use super::{ActiveBackendKind, AppState, BackendCmd, ProviderKey, TextBuf, UserAction};
use crate::backend::catalog::{Catalog, CatalogKind, Entry};
pub use connections::{ConnectionAction, ConnectionInfo, ConnectionList, ConnectionTarget};
#[cfg(test)]
use nuo_protocol::PluginAdmission;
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
    Skills,
    Bundles,
    Scenarios,
    Installed,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum DiscoverStep {
    #[default]
    Closed,
    Browse,
    Connections,
    Workflows,
    ChooseProvider,
    PickModel,
    Rename,
    Delete,
    Review,
    Connect,
    Models,
}

/// The main surface stays selected while a review or connection dialog is open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiscoverPage {
    Marketplace,
    Connections,
    Workflows,
}

impl DiscoverPage {
    pub fn label(self) -> &'static str {
        match self {
            Self::Marketplace => "Marketplace",
            Self::Connections => "Connections",
            Self::Workflows => "Workflows",
        }
    }

    pub fn query_mut(self, discover: &mut Discover) -> &mut TextBuf {
        match self {
            Self::Marketplace => &mut discover.query,
            Self::Connections => &mut discover.connection_query,
            Self::Workflows => &mut discover.workflow_query,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DiscoverAction {
    Open(DiscoverFilter),
    Resume,
    Connections,
    Workflows,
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
    RemovePackage,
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
    pub files: Vec<String>,
    pub exports: Vec<String>,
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
    pub workflow_query: TextBuf,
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
    pub preview: Option<Box<Plan>>,
    pub confirm_removal: bool,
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
            workflow_query: TextBuf::new(256, ""),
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
            preview: None,
            confirm_removal: false,
        }
    }
}

pub use nuo_host::marketplace::install::{Change, Installed, Package, Plan};

#[derive(Debug, Clone, PartialEq)]
pub enum Operation {
    Browse {
        refresh: bool,
    },
    Preview(Vec<Package>),
    Remove(Installed),
    Install(Vec<Package>, Option<Box<Plan>>),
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

pub use nuo_host::marketplace::install::InstallPhase;
/// The index refers to the immutable list shown at review time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InstallProgress {
    pub phase: InstallPhase,
    pub index: usize,
}

#[derive(Debug)]
pub enum Outcome {
    Browse(Catalog, Vec<Installed>),
    Progress(InstallProgress),
    Preview(Box<Plan>),
    Installed(Vec<Installed>),
    Removed(Vec<Installed>),
    Connections(ConnectionList),
    Selected(String, String),
}

#[derive(Debug)]
pub struct Reply {
    pub id: Uuid,
    pub result: Result<Outcome, String>,
}

trait Listing {
    fn item(&self) -> DiscoverItem;
}
impl Listing for Package {
    fn item(&self) -> DiscoverItem {
        let e = &self.entry;
        let provider = e.kind == CatalogKind::Provider;
        let (status, cta, enabled) = match self.change() {
            Ok(Change::Keep) if matches!(e.kind, CatalogKind::Bundle | CatalogKind::Skill) => {
                ("Installed".into(), "Review", true)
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
            permissions: e
                .permissions
                .iter()
                .cloned()
                .chain(
                    e.required_agents
                        .iter()
                        .map(|id| format!("Required agent · {id}")),
                )
                .collect(),
            files: e.files.iter().map(|f| f.path.clone()).collect(),
            exports: e.exports.clone(),
            status,
            cta: cta.into(),
            enabled,
            filter: match e.kind {
                CatalogKind::Provider => DiscoverFilter::Providers,
                CatalogKind::Tool => DiscoverFilter::Tools,
                CatalogKind::Agent => DiscoverFilter::Agents,
                CatalogKind::Workflow => DiscoverFilter::Workflows,
                CatalogKind::Skill => DiscoverFilter::Skills,
                CatalogKind::Bundle => DiscoverFilter::Bundles,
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
        self.page().is_some()
    }

    pub fn page(&self) -> Option<DiscoverPage> {
        match self.step {
            DiscoverStep::Closed => None,
            DiscoverStep::Workflows => Some(DiscoverPage::Workflows),
            DiscoverStep::Connections => Some(DiscoverPage::Connections),
            _ if self.in_connections => Some(DiscoverPage::Connections),
            _ => Some(DiscoverPage::Marketplace),
        }
    }

    pub fn clear_search(&mut self) -> bool {
        let Some(page) = self.page() else {
            return false;
        };
        let query = page.query_mut(self);
        if query.as_str().is_empty() {
            return false;
        }
        query.set("");
        self.focus_search = true;
        true
    }

    pub fn modal(&self) -> bool {
        !matches!(
            self.step,
            DiscoverStep::Closed
                | DiscoverStep::Browse
                | DiscoverStep::Connections
                | DiscoverStep::Workflows
        )
    }

    // Keep only navigation state. A new visit checks the current runtime's inventory.
    pub fn leave(&mut self) {
        let filter = self.filter;
        let query = self.query.as_str().into_owned();
        // Home can reuse verified artwork after leaving the marketplace.
        let artwork = self.artwork.take();
        *self = Self::default();
        self.artwork = artwork;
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
        self.preview = None;
        self.confirm_removal = false;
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
        self.progress = matches!(&op, Operation::Install(packages,_) if !packages.is_empty())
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

    pub fn removable(&self) -> Option<&Installed> {
        let item = self.preview.as_ref()?.items.last()?;
        item.before.as_ref().filter(|before| {
            matches!(before.kind, CatalogKind::Skill | CatalogKind::Bundle)
                && before.digest.is_some()
        })
    }

    pub fn needs_preview(&self) -> bool {
        self.preview.is_none()
            && self
                .plan
                .iter()
                .any(|p| matches!(p.entry.kind, CatalogKind::Skill | CatalogKind::Bundle))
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
        let catalog = self.catalog.as_ref().ok_or("Open Marketplace first.")?;
        let plan: Vec<_> = catalog
            .resolve(package_id(id))?
            .into_iter()
            .map(|entry| Package {
                entry: entry.clone(),
                before: Package::current(entry, &self.installed),
            })
            .collect();
        for package in &plan {
            package
                .change()
                .map_err(|why| format!("{} · {why}", package.entry.name))?;
        }
        self.preview = None;
        self.confirm_removal = false;
        self.review = plan.iter().map(Package::item).collect();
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
    pub fn supports_workflows(&self) -> bool {
        matches!(
            self.active_kind(),
            Some(ActiveBackendKind::LocalDaemon | ActiveBackendKind::Remote)
        )
    }

    pub fn supports_extension_install(&self) -> bool {
        self.is_local() || self.active_kind() == Some(ActiveBackendKind::LocalDaemon)
    }

    pub fn extension_install_blocker(&self) -> Option<&'static str> {
        if !self.supports_extension_install() {
            Some("Use Standalone or a local Socket connection to install packages.")
        } else if !self.is_idle() || self.session.first_prompt.is_some() {
            Some("Finish the current turn before installing packages.")
        } else {
            None
        }
    }
}

fn enter_page(state: &mut AppState) {
    super::reducer::close_modals(state);
    super::reducer::close_palette(state);
    state.local_provider = Default::default();
    state.find.open = false;
    state.focus_draft = false;
    state.discover.focus_search = true;
}

fn open_workflows(state: &mut AppState, package: Option<&str>) {
    let d = &mut state.discover;
    if d.step != DiscoverStep::Workflows {
        // Retire pending catalog and account reads before switching pages.
        d.leave();
        d.step = DiscoverStep::Workflows;
    }
    if let Some(id) = package {
        d.workflow_query.set(id);
    }
    enter_page(state);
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
                    | A::Workflows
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
    let workflows = state.supports_workflows();
    let blocker = state.extension_install_blocker();
    let connection_blocker =
        blocker.map(|_| "Finish the current turn before changing connections.");
    let d = &mut state.discover;
    match action {
        A::Workflows if workflows && !d.modal() => open_workflows(state, None),
        A::Connections | A::PickModel if !d.modal() || d.step == DiscoverStep::PickModel => {
            enter_page(state);
            let d = &mut state.discover;
            d.connection_query.set("");
            d.connections = None;
            d.pending = None;
            d.busy = false;
            d.show_connections();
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
            enter_page(state);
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
        A::Back if d.page() == Some(DiscoverPage::Connections) && d.modal() => {
            return d.back_to_connections();
        }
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
            } else if owner
                && d.plan.last().is_some_and(|pkg| {
                    pkg.entry.kind == CatalogKind::Workflow && pkg.change() == Ok(Change::Keep)
                })
            {
                // Configure navigates to an already installed revision. Setup
                // and its permission review still require explicit user actions.
                open_workflows(state, Some(&id));
                return super::reducer::apply_action(state, UserAction::RefreshPlugins);
            } else if blocker.is_none() && d.needs_preview() {
                return d.request(Operation::Preview(d.plan.clone()));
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
        A::RemovePackage if owner && blocker.is_none() && d.step == DiscoverStep::Review => {
            if let Some(package) = d.removable().cloned() {
                if d.confirm_removal {
                    return d.request(Operation::Remove(package));
                }
                d.confirm_removal = true;
            }
        }
        A::ConfirmReview
            if !d.confirm_removal && d.step == DiscoverStep::Review && !d.plan.is_empty() =>
        {
            if let Some(message) = blocker {
                d.error = Some(message.into());
            } else if d.can_connect_provider() {
                return d.request(Operation::Connections);
            } else {
                if d.needs_preview() {
                    return d.request(Operation::Preview(d.plan.clone()));
                }
                return d.request(Operation::Install(d.plan.clone(), d.preview.clone()));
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
        Outcome::Preview(plan) => {
            for (package, item) in d.plan.iter_mut().zip(&plan.items) {
                package.before = item.before.clone();
            }
            d.review = d.plan.iter().map(Package::item).collect();
            d.preview = Some(plan);
        }
        Outcome::Removed(installed) => {
            let message = if d.removable().is_some_and(|p| p.kind == CatalogKind::Bundle) {
                "Bundle receipt removed. Member packages remain installed."
            } else {
                "Skill uninstalled"
            };
            d.browse();
            d.set_inventory(installed);
            state.toast(message, ToastLevel::Success);
            return vec![BackendCmd::RefreshPlugins];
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
                    state
                        .choices
                        .select(crate::state::conversation::Target::Agent(pkg.entry.id));
                    commands.push(BackendCmd::SaveConfig(state.config_snapshot()));
                    "Agent selected for new threads"
                }
                CatalogKind::Tool => "Plugin installed",
                CatalogKind::Workflow => {
                    state.server_plugins_loading = true;
                    open_workflows(state, Some(&pkg.entry.id));
                    "Workflow installed. Configure it in Workflows."
                }
                CatalogKind::Skill => "Skill installed in the user skill directory",
                CatalogKind::Bundle => "Bundle installed. Configure workflows separately.",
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
