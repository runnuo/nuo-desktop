//! Provider packages supply templates. Only explicit, named operations change accounts.
use super::{
    AppState, BackendCmd, Discover, DiscoverAction as Action, DiscoverFilter, DiscoverStep as Step,
    Operation, ProviderAction, ProviderKey, TextBuf, ToastLevel, Uuid,
};
use crate::state::session_view::ModelOption;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ConnectionInfo {
    pub name: String,
    pub provider: String,
    pub model: String,
    pub models: Vec<String>,
    pub ready: bool,
    pub oauth: bool,
    pub builtin: bool,
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct ConnectionList {
    pub rows: Vec<ConnectionInfo>,
    pub default_id: String,
    pub options: Vec<ModelOption>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConnectionTarget {
    pub name: String,
    pub edit: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConnectionAction {
    Rename(String),
    Delete,
    Refresh,
    Select(String),
}

impl ConnectionList {
    pub fn validate_name(&self, name: &str, editing: Option<&str>) -> Result<String, String> {
        let name = name.trim();
        if name.is_empty() {
            return Err("Enter a connection name.".into());
        }
        if name.chars().any(char::is_control) {
            return Err("Use a single line for the connection name.".into());
        }
        if self
            .rows
            .iter()
            .any(|r| Some(r.name.as_str()) != editing && r.name.eq_ignore_ascii_case(name))
        {
            return Err("This connection name is taken. Choose another name.".into());
        }
        Ok(name.to_owned())
    }

    fn suggest_name(&self, provider: &str) -> String {
        let base = provider.trim();
        let mut candidate = base.to_owned();
        for n in 2.. {
            if !self
                .rows
                .iter()
                .any(|r| r.name.eq_ignore_ascii_case(&candidate))
            {
                break;
            }
            candidate = format!("{base} {n}");
        }
        candidate
    }

    pub(in crate::state) fn update_home(&self, state: &mut AppState) {
        state.plugin_model = self.default_model();
        state.plugin_model_names = self
            .options
            .iter()
            .filter(|m| !m.display_name.trim().is_empty())
            .map(|m| {
                (
                    (m.provider.clone(), m.model.clone()),
                    m.display_name.clone(),
                )
            })
            .collect();
    }

    fn default_model(&self) -> Option<(String, String)> {
        self.rows
            .iter()
            .find(|row| row.name == self.default_id && row.ready && !row.model.is_empty())
            .map(|row| (row.name.clone(), row.model.clone()))
    }
}

impl Discover {
    pub(in crate::state) fn accept_connection_artwork(
        &mut self,
        id: Uuid,
        icons: std::sync::Arc<crate::backend::catalog::artwork::Artwork>,
    ) {
        if self.in_connections && self.artwork_request == Some(id) {
            self.artwork_request = None;
            if self.catalog.is_none() {
                self.artwork = Some(icons);
            } else {
                self.accept_artwork(icons);
            }
        }
    }

    pub fn account(&self) -> Option<&ConnectionInfo> {
        let name = self.account.as_ref()?;
        self.connections
            .as_ref()?
            .rows
            .iter()
            .find(|r| r.name == *name)
    }

    pub fn provider_choices(&self) -> impl Iterator<Item = &super::DiscoverItem> {
        self.items
            .iter()
            .filter(|item| item.filter == DiscoverFilter::Providers && item.can_connect)
    }

    pub(super) fn show_connections(&mut self) {
        self.browse();
        self.step = Step::Connections;
        self.in_connections = true;
    }

    pub(crate) fn show_account(&mut self, name: String) {
        self.show_connections();
        self.account = Some(name);
        if self.account().is_none() {
            self.account = None;
            self.error = Some("This connection is unavailable. Refresh the list.".into());
            return;
        }
        self.focus_search = true;
        self.step = Step::Models;
    }

    fn start_form(&mut self) {
        let Some(item) = &self.selected else { return };
        if let Some(name) = &self.account {
            self.connection_name.set(name);
        } else if let Some(list) = &self.connections {
            self.connection_name.set(&list.suggest_name(&item.name));
            self.focus_name = true;
        }
        self.step = Step::Connect;
        self.error = None;
    }

    pub(super) fn choose_provider(&mut self, provider: &str) {
        if !self.provider_choices().any(|item| {
            item.id == provider
                && self.account().is_none_or(|row| {
                    row.provider == provider && !row.builtin && row.oauth == item.oauth
                })
        }) {
            self.error = Some(
                "This provider needs review in Marketplace before you can change credentials."
                    .into(),
            );
            return;
        }
        if let Err(error) = self.choose(provider) {
            self.error = Some(error);
            return;
        }
        self.start_form();
    }

    pub(super) fn exit_setup(&mut self) -> Vec<BackendCmd> {
        if self.in_connections {
            self.show_connections();
            self.request(Operation::Connections)
        } else {
            self.browse();
            self.request(Operation::Browse { refresh: false })
        }
    }

    pub(super) fn back_to_connections(&mut self) -> Vec<BackendCmd> {
        if self.error.is_some() {
            return self.exit_setup();
        }
        if matches!(
            self.step,
            Step::Rename | Step::Delete | Step::Connect | Step::ChooseProvider
        ) && let Some(name) = self.account.clone()
        {
            self.show_account(name);
        } else if self.step == Step::Connect && self.requested_provider.is_none() {
            self.show_connections();
            self.step = Step::ChooseProvider;
        } else {
            self.show_connections();
        }
        vec![]
    }

    fn manage(&mut self, action: ConnectionAction) -> Vec<BackendCmd> {
        let Some(row) = self.account() else {
            return vec![];
        };
        self.request(Operation::Manage {
            name: row.name.clone(),
            provider: row.provider.clone(),
            action,
        })
    }

    fn target(&self) -> Result<ConnectionTarget, String> {
        let list = self
            .connections
            .as_ref()
            .ok_or("Refresh connections and try again.")?;
        if let Some(name) = &self.account {
            // An edit targets only the row the user opened, never an editable text field.
            return Ok(ConnectionTarget {
                name: name.clone(),
                edit: true,
            });
        }
        Ok(ConnectionTarget {
            name: list.validate_name(&self.connection_name.as_str(), None)?,
            edit: false,
        })
    }

    pub(super) fn apply_connection(
        &mut self,
        action: Action,
        blocker: Option<&'static str>,
    ) -> Vec<BackendCmd> {
        if let Some(message) = blocker
            && matches!(
                action,
                Action::SignIn
                    | Action::Connect
                    | Action::ConfirmRename
                    | Action::ConfirmDelete
                    | Action::Pick(..)
                    | Action::Model(_)
            )
        {
            self.error = Some(message.into());
            return vec![];
        }
        match (self.step, action) {
            (Step::PickModel, Action::Pick(name, model))
                if self.connections.as_ref().is_some_and(|list| {
                    list.rows
                        .iter()
                        .any(|r| r.name == name && r.ready && r.models.contains(&model))
                }) =>
            {
                self.account = Some(name);
                return self.manage(ConnectionAction::Select(model));
            }
            (Step::Connections | Step::PickModel, Action::Refresh) => {
                return self.request(Operation::Connections);
            }
            (Step::Connections, Action::Account(name)) => self.show_account(name),
            (Step::Connections, action @ (Action::AddConnection | Action::ChooseProvider(_)))
                if self.connections.is_some() =>
            {
                self.show_connections();
                if let Action::ChooseProvider(id) = action {
                    self.requested_provider = Some(id);
                }
                self.step = Step::ChooseProvider;
                return self.request(Operation::Browse { refresh: false });
            }
            (Step::ChooseProvider, Action::ChooseProvider(provider)) if self.account.is_none() => {
                self.choose_provider(&provider);
            }
            (Step::ChooseProvider, Action::Refresh) => {
                return self.request(Operation::Browse { refresh: true });
            }
            (Step::Models, Action::Refresh) => return self.manage(ConnectionAction::Refresh),
            (Step::Models, Action::Model(model))
                if self
                    .account()
                    .is_some_and(|row| row.ready && row.models.contains(&model)) =>
            {
                return self.manage(ConnectionAction::Select(model));
            }
            (Step::Models, action @ (Action::Rename | Action::Delete | Action::EditKey))
                if self.account().is_some_and(|row| !row.builtin) =>
            {
                self.error = None;
                match action {
                    Action::Rename => {
                        self.step = Step::Rename;
                        self.connection_name
                            .set(self.account.as_deref().unwrap_or_default());
                        self.focus_name = true;
                    }
                    Action::Delete => self.step = Step::Delete,
                    _ => {
                        self.requested_provider = self.account().map(|row| row.provider.clone());
                        self.step = Step::ChooseProvider;
                        return self.request(Operation::Browse { refresh: false });
                    }
                }
            }
            (Step::Rename, Action::ConfirmRename) => {
                let (Some(list), Some(row)) = (&self.connections, self.account()) else {
                    return vec![];
                };
                match list.validate_name(&self.connection_name.as_str(), Some(&row.name)) {
                    Ok(name) if name != row.name => {
                        return self.manage(ConnectionAction::Rename(name));
                    }
                    Ok(_) => return self.back_to_connections(),
                    Err(error) => self.error = Some(error),
                }
            }
            (Step::Delete, Action::ConfirmDelete) => return self.manage(ConnectionAction::Delete),
            (Step::Connect, action @ (Action::SignIn | Action::Connect))
                if self.can_connect_provider() =>
            {
                let target = match self.target() {
                    Ok(target) => target,
                    Err(error) => {
                        self.error = Some(error);
                        return vec![];
                    }
                };
                let Some(package) = self.plan.last() else {
                    return vec![];
                };
                if action == Action::SignIn && !package.entry.static_key {
                    self.busy = true;
                    self.error = None;
                    self.signing_in = true;
                    let id = Uuid::new_v4();
                    self.pending = Some(id);
                    return vec![BackendCmd::SignIn {
                        id,
                        entry: Box::new(package.entry.clone()),
                        target,
                    }];
                }
                if action == Action::Connect && package.entry.static_key {
                    let key = self.key.as_str().trim().to_owned();
                    self.key = TextBuf::new(8192, "");
                    if key.is_empty() || !key.bytes().all(|b| b.is_ascii_graphic()) {
                        self.error = Some(
                            "Enter an API key without spaces or special control characters.".into(),
                        );
                    } else {
                        return self.provider(ProviderAction::Save {
                            target,
                            key: ProviderKey(key),
                        });
                    }
                }
            }
            _ => {}
        }
        vec![]
    }
}

pub(super) fn received(state: &mut AppState, mut list: ConnectionList) -> Vec<BackendCmd> {
    if state.active_kind() != Some(super::ActiveBackendKind::LocalDaemon) {
        return vec![];
    }
    list.update_home(state);
    let d = &mut state.discover;
    if state.session.thread_id.is_some() {
        state.session.available_models = std::mem::take(&mut list.options);
    }
    d.connections = Some(list);
    let notice = match d.step {
        Step::Review if d.can_connect_provider() => {
            d.start_form();
            return vec![];
        }
        Step::Models => {
            if let Some(name) = d.account.clone() {
                d.show_account(name);
            }
            return vec![];
        }
        Step::Connect if d.account.is_some() => "Connection updated",
        Step::Connect => "Connection added",
        Step::Rename => "Connection renamed",
        Step::Delete => "Connection deleted",
        _ => return vec![],
    };
    d.show_connections();
    d.connection_query.set("");
    state.toast(notice, ToastLevel::Success);
    vec![]
}

#[cfg(test)]
mod tests;
