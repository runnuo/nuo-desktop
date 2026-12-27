//! Manage connections by their exact server names on an owner-only picker.
use super::{
    AgentRequest, AgentResponse, ConnectStatus, ConnectionAction, ConnectionAuth, ConnectionList,
    ConnectionTarget, Entry, Outcome, Picker, ProviderAction, ProviderPickerRow,
    ProviderPickerSnapshot, matches_endpoint, usable_models,
};
use nuo_protocol::{ConnectionBudget, ConnectionTemplateSpec, PluginKind};

const CHANGED: &str = "The connection changed. Reopen Connections and try again.";
const MISMATCH: &str =
    "The provider endpoint or authentication method changed. Review the package again.";
const SAVED: &str = "Connection saved, but model discovery failed. Return to Connections to check the key or refresh models.";

fn account<'a>(
    snapshot: &'a ProviderPickerSnapshot,
    name: &str,
    provider: &str,
) -> Result<&'a ProviderPickerRow, String> {
    // The host looks up names ignoring ASCII case, but credential stores use
    // exact names. Reject stale casing or ambiguous rows before any mutation.
    let mut matches = snapshot
        .rows
        .iter()
        .filter(|row| row.id.eq_ignore_ascii_case(name));
    let row = matches.next().ok_or(CHANGED)?;
    if name.is_empty() || row.id != name || row.provider != provider || matches.next().is_some() {
        return Err(CHANGED.into());
    }
    Ok(row)
}

pub(super) fn template<'a>(
    snapshot: &'a ProviderPickerSnapshot,
    provider: &str,
    endpoint: &str,
    auth: &ConnectionAuth,
) -> Result<&'a ConnectionTemplateSpec, String> {
    let mut templates = snapshot.templates.iter().filter(|item| item.id == provider);
    let item = templates
        .next()
        .ok_or("The installed provider is unavailable. Check server approvals.")?;
    if templates.next().is_some()
        || &item.auth != auth
        || !item
            .default_url
            .as_deref()
            .is_some_and(|url| matches_endpoint(endpoint, url))
    {
        return Err(MISMATCH.into());
    }
    Ok(item)
}

pub(super) fn credential_row<'a>(
    snapshot: &'a ProviderPickerSnapshot,
    name: &str,
    provider: &str,
    endpoint: &str,
    auth: &ConnectionAuth,
) -> Result<&'a ProviderPickerRow, String> {
    let row = account(snapshot, name, provider)?;
    if &row.auth != auth
        || row.builtin
        || !row.headers.is_empty()
        || (!row.base_url.is_empty() && !matches_endpoint(endpoint, &row.base_url))
    {
        return Err("This connection has different settings. Check its provider and endpoint before editing.".into());
    }
    Ok(row)
}

pub(super) fn target_name(
    snapshot: &ProviderPickerSnapshot,
    target: &ConnectionTarget,
    provider: &str,
    endpoint: &str,
    auth: &ConnectionAuth,
) -> Result<String, String> {
    if target.edit {
        credential_row(snapshot, &target.name, provider, endpoint, auth)?;
        Ok(target.name.clone())
    } else {
        ConnectionList::from_snapshot(snapshot).validate_name(&target.name, None)
    }
}

impl Picker {
    pub(super) fn validate_template(
        entry: &Entry,
        snapshot: &ProviderPickerSnapshot,
    ) -> Result<(), String> {
        if entry.kind.plugin() != Some(PluginKind::Provider) {
            return Err(MISMATCH.into());
        }
        let auth = if entry.static_key {
            ConnectionAuth::Static
        } else {
            ConnectionAuth::negotiated(entry.id.clone())
        };
        template(snapshot, &entry.id, &entry.endpoint, &auth).map(|_| ())
    }

    async fn existing_budget(
        &mut self,
        entry: &Entry,
        name: &str,
    ) -> Result<ConnectionBudget, String> {
        self.send(AgentRequest::QueryConnectionDetail {
            id: name.into(),
            force_refresh: false,
        })
        .await?;
        loop {
            if let AgentResponse::ConnectionDetail(detail) = self.next().await? {
                let local_key = detail.api_key_source == "credentials.toml"
                    || (detail.api_key_source == "Not configured"
                        && detail.api_key_masked.is_none());
                if detail.name != name
                    || detail.provider != entry.id
                    || !local_key
                    || !detail.headers.is_empty()
                    || (!detail.base_url.is_empty()
                        && !matches_endpoint(&entry.endpoint, &detail.base_url))
                {
                    return Err("This connection uses settings managed outside Desktop. Check its configuration before editing.".into());
                }
                return Ok(detail.budget);
            }
        }
    }

    pub(super) async fn configure(
        &mut self,
        entry: &Entry,
        action: ProviderAction,
        snapshot: ProviderPickerSnapshot,
    ) -> Result<Outcome, String> {
        let ProviderAction::Save { target, key } = action;
        Self::validate_template(entry, &snapshot)?;
        if !entry.static_key {
            return Err("Sign in to this account in a browser.".into());
        }
        let name = target_name(
            &snapshot,
            &target,
            &entry.id,
            &entry.endpoint,
            &ConnectionAuth::Static,
        )?;
        let key = key.into_inner();
        if key.is_empty() || key.len() > 8192 || !key.bytes().all(|b| b.is_ascii_graphic()) {
            return Err("Enter an API key without spaces or control characters.".into());
        }
        let api_key = nuo_protocol::SecretString::from(key);
        let request = if target.edit {
            AgentRequest::EditConnection {
                name: name.clone(),
                provider: entry.id.clone(),
                api_key,
                headers: None,
                budget: self.existing_budget(entry, &name).await?,
                entitlement: None,
            }
        } else {
            AgentRequest::AddConnection {
                name: name.clone(),
                provider: entry.id.clone(),
                api_key,
                models: vec![],
                auth: ConnectionAuth::Static,
                headers: None,
                budget: Default::default(),
                entitlement: None,
            }
        };
        self.send(request).await?;
        let mut saved = loop {
            match self.next().await? {
                AgentResponse::ProviderPicker(view) => break view,
                AgentResponse::ConnectStatus(ConnectStatus::CatalogSyncWarning {
                    provider,
                    ..
                }) if provider == name => return Err(SAVED.into()),
                _ => {}
            }
        };
        let checked = |view: &ProviderPickerSnapshot| -> Result<bool, String> {
            Ok(credential_row(
                view,
                &name,
                &entry.id,
                &entry.endpoint,
                &ConnectionAuth::Static,
            )?
            .key_ready)
        };
        let mut ready = checked(&saved)?;
        if target.edit {
            // A previously rejected key can have an empty model list until a fresh sync.
            saved = self.refresh(&name, true).await?;
            ready = checked(&saved)?;
        }
        if !ready {
            return Err(SAVED.into());
        }
        Ok(Outcome::Connections(ConnectionList::from_snapshot(&saved)))
    }

    async fn refresh(
        &mut self,
        name: &str,
        after_save: bool,
    ) -> Result<ProviderPickerSnapshot, String> {
        // This protocol refreshes every catalog. Wait for the final snapshot
        // so a faster sibling cannot supply a stale model list for this row.
        self.send(AgentRequest::RefreshProviderModels).await?;
        let mut finished = false;
        let mut failed = false;
        loop {
            match self.next().await? {
                AgentResponse::ProviderKeys(_) => finished = true,
                AgentResponse::ConnectStatus(ConnectStatus::CatalogSyncWarning {
                    provider,
                    ..
                }) if !after_save || provider == name => failed = true,
                AgentResponse::ProviderPicker(view) if finished => {
                    if failed {
                        return Err(if after_save { SAVED } else {
                            "Some models could not be refreshed. Check account access and the network."
                        }.into());
                    }
                    return Ok(view);
                }
                _ => {}
            }
        }
    }

    async fn mutate_inventory(
        &mut self,
        request: AgentRequest,
    ) -> Result<ProviderPickerSnapshot, String> {
        // Removing the final account can report a failed model activation
        // after the deletion succeeded. Use the post-operation inventory as
        // the authority, with an ordered barrier in case no update was sent.
        self.send(request).await?;
        self.send(AgentRequest::QueryThreadContext).await?;
        let mut latest = None;
        loop {
            match self.receive().await? {
                AgentResponse::ProviderPicker(view) => latest = Some(view),
                AgentResponse::ThreadContext(_) => {
                    return latest.ok_or_else(|| CHANGED.to_string());
                }
                _ => {}
            }
        }
    }

    pub(super) async fn manage(
        &mut self,
        name: &str,
        provider: &str,
        action: ConnectionAction,
        snapshot: ProviderPickerSnapshot,
    ) -> Result<Outcome, String> {
        let row = account(&snapshot, name, provider)?;
        let updated = match action {
            ConnectionAction::Rename(_) | ConnectionAction::Delete if row.builtin => {
                return Err("Built-in connections cannot be renamed or deleted.".into());
            }
            ConnectionAction::Rename(to) => {
                let to = ConnectionList::from_snapshot(&snapshot).validate_name(&to, Some(name))?;
                let next = self
                    .mutate_inventory(AgentRequest::RenameConnection {
                        from: name.into(),
                        to: to.clone(),
                    })
                    .await?;
                let renamed = account(&next, &to, provider)?;
                if renamed.auth != row.auth
                    || (to != name && next.rows.iter().any(|item| item.id == name))
                {
                    return Err(CHANGED.into());
                }
                next
            }
            ConnectionAction::Delete => {
                let next = self
                    .mutate_inventory(AgentRequest::DeleteConnection { name: name.into() })
                    .await?;
                if next
                    .rows
                    .iter()
                    .any(|item| item.id.eq_ignore_ascii_case(name))
                {
                    return Err(
                        "The connection was not removed. Refresh Connections and try again.".into(),
                    );
                }
                next
            }
            ConnectionAction::Refresh => {
                if !row.key_ready {
                    return Err("Connect this account before refreshing models.".into());
                }
                let next = self.refresh(name, false).await?;
                account(&next, name, provider)?;
                next
            }
            ConnectionAction::Select(model) => {
                if !row.key_ready || !usable_models(row).contains(&model) {
                    return Err("This model is no longer available. Refresh models.".into());
                }
                self.send(AgentRequest::SwitchConnection {
                    provider: name.into(),
                    model: model.clone(),
                    api_key: None,
                    base_url: None,
                })
                .await?;
                let mut switched = false;
                loop {
                    match self.next().await? {
                        AgentResponse::ProviderSwitched {
                            provider: active,
                            model: selected,
                            ..
                        } => {
                            if active != name || selected != model {
                                return Err(
                                    "The server selected a different model. Check Connections."
                                        .into(),
                                );
                            }
                            switched = true;
                        }
                        AgentResponse::ProviderPicker(view) if switched => {
                            let active = account(&view, name, provider)?;
                            if view.default_id != name || !active.key_ready || active.model != model
                            {
                                return Err("The server could not select this model.".into());
                            }
                            return Ok(Outcome::Selected(name.into(), model));
                        }
                        _ => {}
                    }
                }
            }
        };
        Ok(Outcome::Connections(ConnectionList::from_snapshot(
            &updated,
        )))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::wire::Socket;
    use futures::{SinkExt, StreamExt};
    use nuo_protocol::wire::{NativeWireCodec, Wire, WireFrame};
    use tokio::io::DuplexStream;
    use tokio_util::codec::Framed;

    fn snapshot() -> ProviderPickerSnapshot {
        let mut view: ProviderPickerSnapshot = serde_json::from_value(serde_json::json!({
            "default_id": "desktop-demo", "templates": [{
                "id": "demo", "label": "Example", "protocol": "openai-responses",
                "default_url": "https://api.example.org/responses", "auth": "static"
            }],
            "rows": [{
                "id": "desktop-demo", "name": "Example", "provider": "demo",
                "model": "small", "models": ["small"], "builtin": false,
                "protocol": "openai-responses", "base_url": "https://api.example.org",
                "auth": "static", "key_ready": true, "last_used_ms": null
            }]
        }))
        .unwrap();
        let mut work = view.rows[0].clone();
        work.id = "Work".into();
        work.models.push("unavailable".into());
        work.model_info.push(nuo_protocol::ProviderModelInfo {
            model: "unavailable".into(),
            advertised: Some(false),
            ..Default::default()
        });
        view.rows.push(work);
        view
    }

    #[test]
    fn credentials_require_the_requested_name_and_reviewed_settings() {
        let key = |view: &ProviderPickerSnapshot, name: &str, edit| {
            let target = ConnectionTarget {
                name: name.into(),
                edit,
            };
            target_name(
                view,
                &target,
                "demo",
                "https://api.example.org",
                &ConnectionAuth::Static,
            )
        };
        let mut view = snapshot();
        assert_eq!(key(&view, "Work", true).unwrap(), "Work");
        assert_eq!(key(&view, " Personal ", false).unwrap(), "Personal");
        assert!(key(&view, "Personal", true).is_err());
        assert!(key(&view, "work", true).is_err());
        assert!(key(&view, "work", false).is_err());
        assert!(key(&view, "desktop-demo", false).is_err());
        view.rows[1].builtin = true;
        assert!(key(&view, "Work", true).is_err());
        view.rows[1].builtin = false;
        view.rows[1]
            .headers
            .insert("Demo".into(), "private-header".into());
        assert!(key(&view, "Work", true).is_err());
        let list = ConnectionList::from_snapshot(&view);
        assert_eq!(list.rows[1].name, "Work");
        assert_eq!(list.rows[1].models, ["small"]);
        assert!(!format!("{list:?}").contains("private-header"));
        view.rows[1].headers.clear();
        view.rows[1].base_url = "https://api.example.org.evil".into();
        assert!(key(&view, "Work", true).is_err());
        assert!(key(&view, "desktop-demo", true).is_ok());
    }

    type Peer = Framed<DuplexStream, NativeWireCodec>;

    fn pair() -> (Picker, Peer) {
        let (io, peer) = tokio::io::duplex(16384);
        (
            Picker {
                socket: Socket::Native(Framed::new(Box::new(io), NativeWireCodec)),
                thread_id: "picker".into(),
                generation: 1,
            },
            Framed::new(peer, NativeWireCodec),
        )
    }

    async fn respond(peer: &mut Peer, response: AgentResponse) {
        peer.send(Wire::Response {
            thread_id: "picker".into(),
            generation: 1,
            response,
        })
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn picker_accepts_startup_inventory_before_ready_or_in_the_snapshot() {
        use nuo_protocol::{PrepareStage, ThreadPhase, ThreadPhaseUpdate};

        for embedded in [true, false] {
            let (picker, mut peer) = pair();
            peer.send(Wire::Subscribed {
                request_id: 1,
                thread_id: "picker".into(),
                generation: 1,
                phase: ThreadPhase::Preparing {
                    stage: PrepareStage::Thread,
                },
            })
            .await
            .unwrap();
            if !embedded {
                respond(&mut peer, AgentResponse::ProviderPicker(snapshot())).await;
            }
            let initial = serde_json::from_value(serde_json::json!({
                "thread_id": "picker", "round_counter": 0, "messages": [],
                "provider": "", "model": "", "provider_picker": embedded.then(snapshot)
            }))
            .unwrap();
            respond(&mut peer, AgentResponse::ThreadSnapshot(initial)).await;
            respond(
                &mut peer,
                AgentResponse::ThreadPhase(ThreadPhaseUpdate {
                    thread_id: "picker".into(),
                    phase: ThreadPhase::Ready,
                }),
            )
            .await;
            let start = Picker::start(picker.socket);
            tokio::pin!(start);
            assert!(futures::poll!(&mut start).is_pending());
            assert!(matches!(
                peer.next().await,
                Some(Ok(WireFrame::Wire(Wire::Subscribe {
                    target: nuo_protocol::ThreadTarget::Picker { .. },
                    ..
                })))
            ));
            assert!(matches!(
                peer.next().await,
                Some(Ok(WireFrame::Wire(Wire::Request {
                    request: AgentRequest::QueryThreadContext,
                    ..
                })))
            ));
            respond(&mut peer, AgentResponse::ThreadContext(Default::default())).await;
            let (_, inventory) = start.await.unwrap();
            assert_eq!(inventory.rows[1].id, "Work");
        }
    }

    #[tokio::test]
    async fn stale_targets_collisions_and_unavailable_models_send_nothing() {
        let (mut picker, mut peer) = pair();
        let mut view = snapshot();
        for (provider, action) in [
            ("other", ConnectionAction::Delete),
            ("demo", ConnectionAction::Rename("Desktop-Demo".into())),
            ("demo", ConnectionAction::Select("unavailable".into())),
        ] {
            assert!(
                picker
                    .manage("Work", provider, action, view.clone())
                    .await
                    .is_err()
            );
        }
        view.rows[1].key_ready = false;
        assert!(
            picker
                .manage(
                    "Work",
                    "demo",
                    ConnectionAction::Select("small".into()),
                    view
                )
                .await
                .is_err()
        );
        assert!(futures::poll!(peer.next()).is_pending());
    }

    #[tokio::test]
    async fn last_deletion_checks_inventory_even_when_fallback_activation_fails() {
        for removed in [true, false] {
            let (mut picker, mut peer) = pair();
            let mut before = snapshot();
            before.rows.truncate(1);
            let after = if removed {
                ProviderPickerSnapshot::default()
            } else {
                before.clone()
            };
            respond(&mut peer, AgentResponse::Error("no fallback route".into())).await;
            respond(&mut peer, AgentResponse::ProviderPicker(after)).await;
            respond(&mut peer, AgentResponse::ThreadContext(Default::default())).await;
            let result = picker
                .manage("desktop-demo", "demo", ConnectionAction::Delete, before)
                .await;
            assert!(
                matches!(peer.next().await, Some(Ok(WireFrame::Wire(Wire::Request {
                request: AgentRequest::DeleteConnection { name }, ..
            }))) if name == "desktop-demo")
            );
            assert_eq!(
                matches!(result, Ok(Outcome::Connections(ref list)) if list.rows.is_empty()),
                removed
            );
        }
    }

    #[tokio::test]
    async fn interactive_refresh_waits_for_the_final_inventory_and_surfaces_failures() {
        for failed in [true, false] {
            let (mut picker, mut peer) = pair();
            let mut view = snapshot();
            respond(&mut peer, AgentResponse::ProviderPicker(view.clone())).await;
            if failed {
                respond(
                    &mut peer,
                    AgentResponse::ConnectStatus(ConnectStatus::CatalogSyncWarning {
                        provider: "Work".into(),
                        message: "private server text".into(),
                        kind: Default::default(),
                    }),
                )
                .await;
            }
            view.rows[1].models = vec!["new".into()];
            respond(&mut peer, AgentResponse::ProviderKeys(vec![])).await;
            respond(&mut peer, AgentResponse::ProviderPicker(view)).await;
            let result = picker
                .manage("Work", "demo", ConnectionAction::Refresh, snapshot())
                .await;
            if failed {
                assert!(!result.unwrap_err().contains("private server text"));
            } else {
                assert!(
                    matches!(result, Ok(Outcome::Connections(list)) if list.rows[1].models == ["new"])
                );
            }
        }
    }
}
