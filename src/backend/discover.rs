//! Owner-only extension installation and connection setup. A separate picker
//! socket avoids interrupting a live conversation or creating a user thread.
mod connections;
mod oauth;
use super::{
    ActiveBackendKind, BackendManager, StartupMode, WakeFn,
    bridge::UiSender,
    catalog::{self, Entry},
    wire::Socket,
};
use crate::state::{
    UiEvent,
    discover::{
        Change, ConnectionAction, ConnectionInfo, ConnectionList, ConnectionTarget, InstallPhase,
        InstallProgress, Installed, Operation, Outcome, Package, ProviderAction, Reply, Request,
        inventory,
    },
};
use nuo_protocol::{
    AgentRequest, AgentResponse, ConnectStatus, ConnectionAuth, ControlRequest, PluginActionReport,
    PluginAdmission, PluginInventory, ProviderPickerRow, ProviderPickerSnapshot, ThreadPhase,
    ThreadTarget,
    wire::{Wire, WireFrame},
};
use std::time::Duration;
use tokio::time::timeout;

const LOCAL_ONLY: &str =
    "Plugin setup requires a private local runtime or a native Socket connection.";
const CHANGED: &str = "The installed package changed. Refresh the catalog and review it again.";

struct ProgressSink<'a> {
    id: uuid::Uuid,
    tx: &'a UiSender,
    wake: &'a WakeFn,
}

impl ProgressSink<'_> {
    async fn send(&self, phase: InstallPhase, index: usize) {
        let reply = Reply {
            id: self.id,
            result: Ok(Outcome::Progress(InstallProgress { phase, index })),
        };
        self.tx
            .send(UiEvent::Discover(Box::new(reply)), self.wake)
            .await;
    }
}

pub(super) struct Login {
    id: uuid::Uuid,
    stop: tokio::sync::oneshot::Sender<()>,
    task: tokio::task::JoinHandle<()>,
}
impl BackendManager {
    pub(super) async fn cancel_login(&mut self, id: Option<uuid::Uuid>) {
        if self
            .login
            .as_ref()
            .is_some_and(|login| id.is_none_or(|id| login.id == id))
            && let Some(Login { stop, mut task, .. }) = self.login.take()
        {
            let _ = stop.send(());
            if timeout(Duration::from_secs(2), &mut task).await.is_err() {
                task.abort();
                let _ = task.await;
            }
        }
    }

    pub(super) async fn begin_login(
        &mut self,
        id: uuid::Uuid,
        entry: Entry,
        target: ConnectionTarget,
        tx: UiSender,
        wake: WakeFn,
    ) -> Result<(), String> {
        self.require_owner()?;
        self.cancel_login(None).await;
        verify(&self.query_plugin_inventory().await?, &entry, true)?;
        let (mut picker, snapshot) = self.picker().await?;
        let (stop, cancel) = tokio::sync::oneshot::channel();
        let task = tokio::spawn(async move {
            let result = tokio::select! {
                biased;
                _ = cancel => None,
                result = timeout(
                    Duration::from_secs(600),
                    picker.sign_in(&entry, target, snapshot, id, &tx, &wake),
                ) => Some(result.unwrap_or_else(|_| Err("Sign-in timed out. Start again.".into()))),
            };
            if result.as_ref().is_none_or(Result::is_err) {
                let _ = timeout(Duration::from_secs(1), picker.cancel_authorization()).await;
            }
            picker.finish().await;
            if let Some(result) = result {
                tx.send(UiEvent::Discover(Box::new(Reply { id, result })), &wake)
                    .await;
            }
        });
        self.login = Some(Login { id, stop, task });
        Ok(())
    }

    // A slow registry must not hold the command worker while the user returns
    // to chat. Capture only the original local IPC channel for inventory reads.
    pub(super) fn browse_catalog(
        &self,
        refresh: bool,
    ) -> impl Future<Output = Result<Outcome, String>> + use<> {
        let local = self.active_kind == Some(ActiveBackendKind::LocalDaemon);
        let channel = self.req_tx.clone();
        async move {
            let catalog = catalog::load(refresh).await?;
            let installed = if local {
                inventory(&Self::inventory_on(channel.as_ref()).await?)
            } else {
                vec![]
            };
            Ok(Outcome::Browse(catalog, installed))
        }
    }

    pub(super) async fn discover(&mut self, request: Request, tx: &UiSender, wake: &WakeFn) {
        let result = self
            .run_discover(request.op, tx, wake, Some(request.id))
            .await;
        tx.send(
            UiEvent::Discover(Box::new(Reply {
                id: request.id,
                result,
            })),
            wake,
        )
        .await;
    }

    pub(super) async fn discover_op(
        &mut self,
        op: Operation,
        tx: &UiSender,
        wake: &WakeFn,
    ) -> Result<Outcome, String> {
        self.run_discover(op, tx, wake, None).await
    }

    async fn run_discover(
        &mut self,
        op: Operation,
        tx: &UiSender,
        wake: &WakeFn,
        request_id: Option<uuid::Uuid>,
    ) -> Result<Outcome, String> {
        match op {
            Operation::Browse { refresh } => self.browse_catalog(refresh).await,
            Operation::Install(packages) => {
                let updates = request_id.map(|id| ProgressSink { id, tx, wake });
                let installed = if self.active_kind == Some(ActiveBackendKind::Local) {
                    // Keep the current backend, tabs and drafts intact until
                    // installation succeeds. Only forward package progress.
                    let mut next = Self::new();
                    next.connect(StartupMode::Managed, None, wake.clone())
                        .await?;
                    let installed = match next.install_reviewed(&packages, updates).await {
                        Ok(installed) => installed,
                        Err(error) => {
                            next.disconnect().await;
                            return Err(error);
                        }
                    };
                    let (socket, hello) = next.companion.as_ref().ok_or(LOCAL_ONLY)?.open().await?;
                    next.stop_wire().await;
                    self.disconnect().await;
                    tx.send(UiEvent::ManagedStarted, wake).await;
                    next.attach_wire(socket, hello, Some(tx.clone()), wake.clone());
                    *self = next;
                    installed
                } else {
                    self.install_reviewed(&packages, updates).await?
                };
                Ok(Outcome::Installed(installed))
            }
            Operation::Connections => {
                let (mut picker, snapshot) = self.picker().await?;
                picker.finish().await;
                Ok(Outcome::Connections(ConnectionList::from_snapshot(
                    &snapshot,
                )))
            }
            Operation::Manage {
                name,
                provider,
                action,
            } => {
                let (mut picker, snapshot) = self.picker().await?;
                let result = timeout(
                    Duration::from_secs(60),
                    picker.manage(&name, &provider, action, snapshot),
                )
                .await;
                picker.finish().await;
                result.map_err(|_| {
                    "Connection operation timed out. Check Connections before retrying.".to_string()
                })?
            }
            Operation::Provider { entry, action } => {
                self.require_owner()?;
                verify(&self.query_plugin_inventory().await?, &entry, true)?;
                let (mut picker, snapshot) = self.picker().await?;
                let result = timeout(
                    Duration::from_secs(60),
                    picker.configure(&entry, action, snapshot),
                )
                .await;
                picker.finish().await;
                result.map_err(|_| {
                    "Provider setup timed out. Check the connection and retry.".to_string()
                })?
            }
            Operation::Default => {
                let (mut picker, snapshot) = self.picker().await?;
                picker.finish().await;
                Ok(Outcome::Default(
                    snapshot
                        .rows
                        .iter()
                        .find(|row| {
                            row.key_ready && row.id == snapshot.default_id && !row.model.is_empty()
                        })
                        .map(|row| (row.id.clone(), row.model.clone())),
                ))
            }
        }
    }

    fn require_owner(&self) -> Result<(), String> {
        if self.active_kind == Some(ActiveBackendKind::LocalDaemon) {
            Ok(())
        } else {
            Err(LOCAL_ONLY.into())
        }
    }

    async fn install_reviewed(
        &self,
        packages: &[Package],
        updates: Option<ProgressSink<'_>>,
    ) -> Result<Vec<Installed>, String> {
        self.require_owner()?;
        if packages.is_empty() {
            return Err("Select at least one extension.".into());
        }
        if packages.len() != 1 && packages.iter().any(|p| p.entry.kind.plugin().is_none()) {
            return Err("Review workflow dependencies separately in Extensions.".into());
        }
        let mut staged = vec![];
        // Verify every required download before making any changes.
        let mut current = self.query_plugin_inventory().await?;
        for (index, p) in packages.iter().enumerate() {
            if let Some(progress) = &updates {
                progress.send(InstallPhase::Preparing, index).await;
            }
            let actual = Package::current(&p.entry, &inventory(&current));
            let mut checked = p.clone();
            if actual != p.before {
                // A dormant private profile may already have the exact
                // revision. Never replace a revision the user did not see.
                checked.before = actual;
                if !matches!(checked.change(), Ok(Change::Keep | Change::Approve)) {
                    return Err(CHANGED.into());
                }
            }
            let change = checked.change()?;
            let stage = if matches!(change, Change::Install | Change::Update) {
                Some(catalog::stage(&p.entry).await?)
            } else {
                None
            };
            staged.push((checked, change, stage));
        }
        for (index, (p, change, stage)) in staged.into_iter().enumerate() {
            if let Some(progress) = &updates {
                let phase = if change == Change::Keep {
                    InstallPhase::Verifying
                } else {
                    InstallPhase::Installing
                };
                progress.send(phase, index).await;
            }
            let e = &p.entry;
            current = self.query_plugin_inventory().await?;
            if Package::current(e, &inventory(&current)) != p.before {
                return Err(CHANGED.into());
            }
            if let Some(stage) = stage {
                let source = stage
                    .path()
                    .to_str()
                    .ok_or("Invalid staging path")?
                    .to_owned();
                let report: PluginActionReport = self
                    .extension_reply(ControlRequest::InstallPlugin {
                        source,
                        force: change == Change::Update,
                    })
                    .await
                    .map_err(|error| {
                        if e.kind.plugin().is_none() && !e.dependencies.is_empty() {
                            let tools = e.dependencies.join(", ");
                            format!("{error} Check {tools} in Extensions → Tools before retrying.")
                        } else {
                            error
                        }
                    })?;
                current = report.inventory;
            }
            let Some(kind) = e.kind.plugin() else {
                if Package::current(e, &inventory(&current)).is_none() {
                    return Err(CHANGED.into());
                }
                // Installation only stages a revision. Activation, grants
                // and scheduling require separate owner actions.
                continue;
            };
            let decision = verify(&current, e, false)?;
            if matches!(
                decision,
                PluginAdmission::Pending | PluginAdmission::DigestChanged
            ) {
                let report: PluginActionReport = self
                    .extension_reply(ControlRequest::ApprovePlugin {
                        kind,
                        id: e.id.clone(),
                    })
                    .await?;
                current = report.inventory;
            }
            verify(&current, e, true)?;
        }
        Ok(inventory(&current))
    }

    async fn picker(&self) -> Result<(Picker, ProviderPickerSnapshot), String> {
        self.require_owner()?;
        timeout(Duration::from_secs(15), async {
            let (socket, hello) = if let Some(companion) = &self.companion {
                companion.open().await?
            } else {
                let (_, socket, hello) = Socket::open(None).await?;
                (socket, hello)
            };
            if socket.kind() != ActiveBackendKind::LocalDaemon
                || Some(&hello.server_id) != self.server_id.as_ref()
            {
                return Err("Local server changed. Reconnect before setting up a provider.".into());
            }
            Picker::start(socket).await
        })
        .await
        .map_err(|_| "The local provider picker timed out.".to_string())?
    }
}

fn verify(inv: &PluginInventory, entry: &Entry, approved: bool) -> Result<PluginAdmission, String> {
    let row = inv
        .entries
        .iter()
        .find(|p| Some(p.kind) == entry.kind.plugin() && p.id == entry.id)
        .ok_or(CHANGED)?;
    if (row.kind == nuo_protocol::PluginKind::Provider && row.reload_pending)
        || row.origin.is_some()
        || row.digest.as_deref() != Some(entry.digest.as_str())
        || row.version.as_deref() != Some(entry.version.as_str())
    {
        return Err(CHANGED.into());
    }
    match row.admission {
        PluginAdmission::NotRequired | PluginAdmission::Trusted => Ok(row.admission),
        PluginAdmission::Pending | PluginAdmission::DigestChanged if !approved => Ok(row.admission),
        _ => Err(format!(
            "{} is not approved. Check the Server plugins panel.",
            entry.name
        )),
    }
}

struct Picker {
    socket: Socket,
    thread_id: String,
    generation: u64,
}

impl Picker {
    async fn finish(&mut self) {
        // A socket close only detaches. Explicitly retire the temporary
        // picker and any native tools it opened, without touching user tabs.
        let _ = self.send(AgentRequest::EndThread).await;
    }
    async fn start(mut socket: Socket) -> Result<(Self, ProviderPickerSnapshot), String> {
        socket
            .send(Wire::Subscribe {
                request_id: 1,
                project: None,
                target: ThreadTarget::Picker { options: None },
            })
            .await?;
        let (thread_id, generation) = loop {
            match socket.recv().await? {
                WireFrame::Wire(Wire::Subscribed {
                    request_id: 1,
                    thread_id,
                    generation,
                    ..
                }) => break (thread_id, generation),
                WireFrame::Wire(Wire::Monitor { .. }) => continue,
                _ => return Err("The local server refused provider setup.".into()),
            }
        };
        let mut picker = Self {
            socket,
            thread_id,
            generation,
        };
        let mut snapshot = false;
        let mut ready = false;
        let mut initial = None;
        loop {
            match picker.receive().await? {
                AgentResponse::ThreadSnapshot(s) if s.thread_id == picker.thread_id => {
                    // A fast driver can publish its only picker before Ready.
                    // The initial snapshot may also carry that buffered view.
                    if initial.is_none() {
                        initial = s.provider_picker;
                    }
                    snapshot = true;
                }
                AgentResponse::ThreadPhase(p)
                    if p.thread_id == picker.thread_id
                        && snapshot
                        && p.phase == ThreadPhase::Ready =>
                {
                    ready = true;
                    // The driver publishes an initial picker before reapplying the
                    // old model. Drain that startup sequence (including a missing
                    // default on a clean install) before issuing any mutations.
                    picker.send(AgentRequest::QueryThreadContext).await?;
                }
                AgentResponse::ProviderPicker(view) => initial = Some(view),
                AgentResponse::ThreadContext(_) if ready => {
                    return Ok((
                        picker,
                        initial.ok_or("The server did not provide a model catalog.")?,
                    ));
                }
                _ => {}
            }
        }
    }

    async fn send(&mut self, request: AgentRequest) -> Result<(), String> {
        self.socket
            .send(Wire::Request {
                thread_id: self.thread_id.clone(),
                request,
            })
            .await
    }
    async fn next(&mut self) -> Result<AgentResponse, String> {
        match self.receive().await? {
            AgentResponse::Error(_) => Err(
                "The server refused this provider operation. Check the connection and try again."
                    .into(),
            ),
            r => Ok(r),
        }
    }
    async fn receive(&mut self) -> Result<AgentResponse, String> {
        match self.read_response().await? {
            AgentResponse::ThreadPhase(p) if matches!(p.phase, ThreadPhase::Failed { .. }) => {
                Err("Could not prepare the provider picker.".into())
            }
            AgentResponse::Exit | AgentResponse::ConnectStatus(ConnectStatus::Failed { .. }) => {
                Err("Provider setup failed. Check the key and connection.".into())
            }
            response => Ok(response),
        }
    }

    async fn read_response(&mut self) -> Result<AgentResponse, String> {
        loop {
            match self.socket.recv().await? {
                WireFrame::Wire(Wire::Monitor { .. }) => continue,
                WireFrame::Wire(Wire::Response {
                    thread_id,
                    generation,
                    response,
                }) if thread_id == self.thread_id && generation == self.generation => {
                    return Ok(response);
                }
                _ => return Err("Unexpected reply while configuring the local provider.".into()),
            }
        }
    }
}

impl ConnectionList {
    /// Expose only picker fields needed for account and model selection.
    pub(crate) fn from_snapshot(snapshot: &ProviderPickerSnapshot) -> Self {
        Self {
            default_id: snapshot.default_id.clone(),
            options: crate::state::session_view::ModelOption::from_picker(snapshot),
            rows: snapshot
                .rows
                .iter()
                .map(|row| ConnectionInfo {
                    name: row.id.clone(),
                    provider: row.provider.clone(),
                    model: row.model.clone(),
                    models: usable_models(row),
                    ready: row.key_ready,
                    oauth: row.auth.is_negotiated(),
                    builtin: row.builtin,
                })
                .collect(),
        }
    }
}

fn matches_endpoint(root: &str, endpoint: &str) -> bool {
    fn parse(raw: &str) -> Option<url::Url> {
        let url = url::Url::parse(raw).ok()?;
        let local_test =
            cfg!(test) && url.scheme() == "http" && url.host_str() == Some("127.0.0.1");
        ((url.scheme() == "https" || local_test)
            && url.has_host()
            && url.username().is_empty()
            && url.password().is_none()
            && url.query().is_none()
            && url.fragment().is_none()
            && !raw.contains(['%', '\\'])
            && !raw.chars().any(char::is_whitespace))
        .then_some(url)
    }
    let (Some(root), Some(endpoint)) = (parse(root), parse(endpoint)) else {
        return false;
    };
    root.origin() == endpoint.origin()
        && endpoint
            .path()
            .strip_prefix(root.path().trim_end_matches('/'))
            .is_some_and(|suffix| suffix.is_empty() || suffix.starts_with('/'))
}

fn usable_models(row: &ProviderPickerRow) -> Vec<String> {
    row.models
        .iter()
        .filter(|model| {
            !model.is_empty()
                && row
                    .model_info
                    .iter()
                    .find(|m| m.model == **model)
                    .is_none_or(|m| {
                        m.advertised != Some(false)
                            && m.availability.as_ref().is_none_or(|a| a.is_usable())
                    })
        })
        .cloned()
        .collect()
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod public_registry;
