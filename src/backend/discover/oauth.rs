//! Interactive OAuth on a dedicated picker. The server owns the exchange,
//! callback listener and credential store for the lifetime of the request.
use super::{
    AgentRequest, AgentResponse, ConnectStatus, ConnectionAuth, ConnectionList, ConnectionTarget,
    Entry, Outcome, Picker, ProviderPickerSnapshot, UiEvent, UiSender, WakeFn, catalog,
    connections::{credential_row, target_name, template},
};
use crate::state::discover::LoginPrompt;
use nuo_protocol::{LoginMethod, PluginKind, ProviderOAuthFlow, ProviderPluginManifest};
use std::collections::HashMap;
use url::Url;
use uuid::Uuid;

const CHANGED: &str = "The sign-in method or provider endpoint changed. Review the package again.";
const INVALID: &str = "The sign-in link did not match the reviewed provider. Sign-in stopped.";
const FAILED: &str = "Sign-in did not complete. Check your account and try again.";

struct Flow {
    provider: String,
    endpoint: String,
    method: LoginMethod,
    login: Url,
    client: String,
    redirect: Option<String>,
}

fn https(raw: &str) -> Result<Url, String> {
    if raw.len() > 8192 || !raw.bytes().all(|c| c.is_ascii_graphic() && c != b'\\') {
        return Err(INVALID.into());
    }
    let url = Url::parse(raw).map_err(|_| INVALID)?;
    if url.scheme() != "https"
        || !url.has_host()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.fragment().is_some()
    {
        return Err(INVALID.into());
    }
    Ok(url)
}

impl Flow {
    async fn reviewed(entry: &Entry) -> Result<Self, String> {
        if entry.kind.plugin() != Some(PluginKind::Provider) || entry.static_key {
            return Err(CHANGED.into());
        }
        let staged = catalog::stage(entry).await?;
        let text =
            std::fs::read_to_string(staged.path().join("provider.toml")).map_err(|_| CHANGED)?;
        let mut manifest: ProviderPluginManifest = toml::from_str(&text).map_err(|_| CHANGED)?;
        manifest.validate(&entry.id).map_err(|_| CHANGED)?;
        let spec = manifest.auth.oauth.ok_or(CHANGED)?;
        let (method, login) = match spec.flow {
            ProviderOAuthFlow::Pkce => (LoginMethod::Browser, spec.authorize_url),
            ProviderOAuthFlow::Device => (LoginMethod::Device, spec.device_url),
        };
        https(&spec.token_url)?;
        Ok(Self {
            provider: entry.id.clone(),
            endpoint: entry.endpoint.clone(),
            method,
            login: https(&login.ok_or(CHANGED)?)?,
            client: spec.client_id,
            redirect: spec.redirect_uri,
        })
    }

    fn target(
        &self,
        snapshot: &ProviderPickerSnapshot,
        target: &ConnectionTarget,
    ) -> Result<String, String> {
        let auth = ConnectionAuth::negotiated(self.provider.clone());
        let reviewed = template(snapshot, &self.provider, &self.endpoint, &auth)?;
        if reviewed.default_login_method != Some(self.method) {
            return Err(CHANGED.into());
        }
        target_name(snapshot, target, &self.provider, &self.endpoint, &auth)
    }

    fn prompt(&self, raw: String, code: String) -> Result<LoginPrompt, String> {
        let url = https(&raw)?;
        if url.origin() != self.login.origin() {
            return Err(INVALID.into());
        }
        let mut params = HashMap::new();
        for (field, value) in url.query_pairs() {
            if params.insert(field, value).is_some() {
                return Err(INVALID.into());
            }
        }
        match self.method {
            LoginMethod::Device => {
                // The user verification page may differ from the device API.
                if !(1..=32).contains(&code.len())
                    || !code.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
                    || params.iter().any(|(k, v)| k != "user_code" || v != &code)
                {
                    return Err(INVALID.into());
                }
            }
            LoginMethod::Browser => {
                let param = |name: &str| params.get(name).map(|v| v.as_ref()).unwrap_or_default();
                let redirect = param("redirect_uri");
                let callback = match &self.redirect {
                    Some(pinned) => pinned == redirect,
                    None => Url::parse(redirect).is_ok_and(|url| {
                        url.scheme() == "http"
                            && url.host_str() == Some("127.0.0.1")
                            && url.port().is_some()
                            && url.path() == "/callback"
                            && url.username().is_empty()
                            && url.password().is_none()
                            && url.fragment().is_none()
                            && url.query().is_none()
                    }),
                };
                if !code.is_empty()
                    || self.login.path() != url.path()
                    || !callback
                    || param("client_id") != self.client
                    || param("response_type") != "code"
                    || param("code_challenge_method") != "S256"
                    || param("code_challenge").is_empty()
                    || param("state").is_empty()
                    || params.keys().any(|k| {
                        !matches!(
                            k.as_ref(),
                            "response_type"
                                | "client_id"
                                | "redirect_uri"
                                | "scope"
                                | "state"
                                | "code_challenge"
                                | "code_challenge_method"
                                | "nonce"
                        )
                    })
                {
                    return Err(INVALID.into());
                }
            }
        }
        Ok(LoginPrompt { url: raw, code })
    }
}

impl Picker {
    // EndThread can overtake queued requests on older servers. Wait for the
    // driver to acknowledge cancellation before retiring this private picker.
    pub(super) async fn cancel_authorization(&mut self) -> Result<(), String> {
        self.send(AgentRequest::CancelAuthorizeOAuth).await?;
        loop {
            match self.read_response().await? {
                AgentResponse::ConnectStatus(ConnectStatus::Failed { provider, .. })
                    if provider == "oauth" =>
                {
                    return Ok(());
                }
                AgentResponse::Exit => return Ok(()),
                _ => {}
            }
        }
    }

    pub(super) async fn sign_in(
        &mut self,
        entry: &Entry,
        target: ConnectionTarget,
        snapshot: ProviderPickerSnapshot,
        id: Uuid,
        tx: &UiSender,
        wake: &WakeFn,
    ) -> Result<Outcome, String> {
        let flow = Flow::reviewed(entry).await?;
        self.login(&flow, target, snapshot, id, tx, wake).await
    }

    async fn login(
        &mut self,
        flow: &Flow,
        target: ConnectionTarget,
        snapshot: ProviderPickerSnapshot,
        id: Uuid,
        tx: &UiSender,
        wake: &WakeFn,
    ) -> Result<Outcome, String> {
        let name = flow.target(&snapshot, &target)?;
        let reauth = target.edit;
        let auth = ConnectionAuth::negotiated(flow.provider.clone());
        let method = flow.method;
        let request = if reauth {
            AgentRequest::ConnectConnection {
                name: name.clone(),
                method,
            }
        } else {
            AgentRequest::AuthorizeOAuth {
                auth: auth.clone(),
                method,
            }
        };
        self.send(request).await.map_err(|_| FAILED)?;
        let expected = if reauth { &name } else { &flow.provider };
        let mut shown = false;
        loop {
            match self.next().await.map_err(|_| FAILED)? {
                AgentResponse::ConnectStatus(ConnectStatus::Pending {
                    provider,
                    url,
                    user_code,
                    ..
                }) if provider == *expected && !shown => {
                    let prompt = flow.prompt(url, user_code)?;
                    tx.send(UiEvent::LoginPending { id, prompt }, wake).await;
                    shown = true;
                }
                AgentResponse::ConnectStatus(ConnectStatus::Done { provider })
                    if provider == *expected && shown =>
                {
                    break;
                }
                AgentResponse::ConnectStatus(_) => return Err(FAILED.into()),
                _ => {}
            }
        }
        // New credentials remain attached to this picker until AddConnection
        // consumes them. Reauthentication already saved the account on Done.
        if !reauth {
            self.send(AgentRequest::AddConnection {
                name: name.clone(),
                provider: flow.provider.clone(),
                api_key: Default::default(),
                models: Vec::new(),
                auth: auth.clone(),
                headers: None,
                budget: Default::default(),
                entitlement: None,
            })
            .await
            .map_err(|_| FAILED)?;
        }
        let mut updated = false;
        loop {
            match self.next().await.map_err(|_| FAILED)? {
                AgentResponse::ProviderKeys(_) => updated = true,
                AgentResponse::ProviderPicker(snapshot) if updated => {
                    let row =
                        credential_row(&snapshot, &name, &flow.provider, &flow.endpoint, &auth)?;
                    if !row.key_ready {
                        return Err(FAILED.into());
                    }
                    return Ok(Outcome::Connections(ConnectionList::from_snapshot(
                        &snapshot,
                    )));
                }
                AgentResponse::ConnectStatus(ConnectStatus::CatalogSyncWarning { .. }) => {
                    return Err(
                        "Signed in, but model discovery failed. Refresh the model list.".into(),
                    );
                }
                AgentResponse::ConnectStatus(_) => return Err(FAILED.into()),
                _ => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::wire::Socket;
    use futures::{SinkExt, StreamExt};
    use nuo_protocol::wire::{NativeWireCodec, Wire, WireFrame};
    use std::sync::Arc;
    use tokio_util::codec::Framed;

    fn device() -> Flow {
        Flow {
            provider: "demo".into(),
            endpoint: "https://api.example.org".into(),
            method: LoginMethod::Device,
            login: Url::parse("https://login.example.org/device/code").unwrap(),
            client: "demo-app".into(),
            redirect: None,
        }
    }

    fn snapshot(existing: bool) -> ProviderPickerSnapshot {
        let auth = ConnectionAuth::negotiated("demo");
        let mut view: ProviderPickerSnapshot = serde_json::from_value(serde_json::json!({
            "default_id": "desktop-demo", "templates": [{
                "id": "demo", "label": "Example", "protocol": "openai-responses",
                "default_url": "https://api.example.org/responses",
                "auth": auth, "default_login_method": "device"
            }],
            "rows": [{
                "id": "desktop-demo", "name": "Example", "provider": "demo",
                "model": "small", "models": ["small"], "builtin": false,
                "protocol": "openai-responses", "base_url": "https://api.example.org",
                "auth": auth, "key_ready": true, "last_used_ms": null
            }]
        }))
        .unwrap();
        if !existing {
            view.rows.clear();
        }
        view
    }

    #[test]
    fn validates_template_and_explicit_target_before_sign_in() {
        let flow = device();
        let target = ConnectionTarget {
            name: "desktop-demo".into(),
            edit: true,
        };
        let account = |s: &ProviderPickerSnapshot| flow.target(s, &target).is_ok();
        assert!(!account(&snapshot(false)));
        let create = ConnectionTarget {
            name: "Desktop-demo".into(),
            edit: false,
        };
        assert!(flow.target(&snapshot(true), &create).is_err());
        let create = ConnectionTarget {
            name: "Second account".into(),
            edit: false,
        };
        assert_eq!(
            flow.target(&snapshot(true), &create).unwrap(),
            "Second account"
        );
        let mut view = snapshot(true);
        assert!(account(&view));
        view.templates[0].default_url = Some("https://api.example.org.evil/".into());
        assert!(!account(&view));
        let mut view = snapshot(true);
        view.templates[0].auth = ConnectionAuth::Static;
        assert!(!account(&view));
        let mut view = snapshot(true);
        view.rows[0].provider = "other".into();
        assert!(!account(&view));
        let mut view = snapshot(true);
        view.rows[0].base_url = "https://other.example.org".into();
        assert!(!account(&view));
        let mut view = snapshot(true);
        view.rows[0].auth = ConnectionAuth::negotiated("other");
        assert!(!account(&view));
    }

    #[test]
    fn browser_and_device_prompts_never_display_tokens_or_foreign_origins() {
        let mut flow = device();
        for url in [
            "http://login.example.org/device",
            "https://login.example.org.evil/device",
            "https://user@login.example.org/device",
            "https://login.example.org:444/device",
            "https://login.example.org/device#access_token=hidden",
            "https://login.example.org/device?refresh_token=hidden",
        ] {
            assert!(flow.prompt(url.into(), "ABCD".into()).is_err());
        }
        flow.method = LoginMethod::Browser;
        let url = "https://login.example.org/device/code?response_type=code&client_id=demo-app&redirect_uri=http%3A%2F%2F127.0.0.1%3A3456%2Fcallback&state=sample&code_challenge=x&code_challenge_method=S256";
        assert!(flow.prompt(url.into(), String::new()).is_ok());
        assert!(
            flow.prompt(
                url.replace("127.0.0.1", "foreign.example.org"),
                String::new()
            )
            .is_err()
        );
        assert!(
            flow.prompt(format!("{url}&code=hidden"), String::new())
                .is_err()
        );
        assert!(
            flow.prompt(url.replace("demo-app", "unexpected"), String::new())
                .is_err()
        );
    }

    #[tokio::test]
    async fn cancellation_waits_for_the_driver_before_ending_the_picker() {
        let (io, peer) = tokio::io::duplex(16384);
        let mut peer = Framed::new(peer, NativeWireCodec);
        let mut picker = Picker {
            socket: Socket::Native(Framed::new(Box::new(io), NativeWireCodec)),
            thread_id: "picker".into(),
            generation: 1,
        };
        let cancel = picker.cancel_authorization();
        tokio::pin!(cancel);
        assert!(futures::poll!(&mut cancel).is_pending());
        assert!(matches!(
            peer.next().await,
            Some(Ok(WireFrame::Wire(Wire::Request {
                request: AgentRequest::CancelAuthorizeOAuth,
                ..
            })))
        ));
        for provider in ["demo", "oauth"] {
            peer.send(Wire::Response {
                thread_id: "picker".into(),
                generation: 1,
                response: AgentResponse::ConnectStatus(ConnectStatus::Failed {
                    provider: provider.into(),
                    message: "cancelled".into(),
                }),
            })
            .await
            .unwrap();
            if provider == "demo" {
                assert!(futures::poll!(&mut cancel).is_pending());
            }
        }
        assert!(matches!(
            futures::poll!(&mut cancel),
            std::task::Poll::Ready(Ok(()))
        ));
    }

    #[tokio::test]
    async fn new_account_and_reauth_use_the_same_picker_as_the_login_prompt() {
        for reauth in [false, true] {
            let (io, peer) = tokio::io::duplex(16384);
            let mut peer = Framed::new(peer, NativeWireCodec);
            let mut picker = Picker {
                socket: Socket::Native(Framed::new(Box::new(io), NativeWireCodec)),
                thread_id: "picker".into(),
                generation: 1,
            };
            let (tx, mut rx) = UiSender::channel(2);
            let wake: WakeFn = Arc::new(|| {});
            let id = Uuid::new_v4();
            let flow = device();
            let name = if reauth {
                "Team login"
            } else {
                "Personal login"
            };
            let target = ConnectionTarget {
                name: name.into(),
                edit: reauth,
            };
            let mut before = snapshot(true);
            let mut row = before.rows[0].clone();
            row.id = name.into();
            if reauth {
                before.rows.push(row.clone());
            }
            let mut after = snapshot(true);
            after.rows.push(row);
            let client = picker.login(&flow, target, before, id, &tx, &wake);
            let server = async {
                let Some(Ok(WireFrame::Wire(Wire::Request { thread_id, request }))) =
                    peer.next().await
                else {
                    panic!("expected sign-in request");
                };
                assert_eq!(thread_id, "picker");
                let provider = if reauth {
                    assert!(
                        matches!(request, AgentRequest::ConnectConnection { name, method: LoginMethod::Device } if name == "Team login")
                    );
                    "Team login"
                } else {
                    assert!(
                        matches!(request, AgentRequest::AuthorizeOAuth { auth, method: LoginMethod::Device } if auth.negotiated_provider() == Some("demo"))
                    );
                    "demo"
                };
                let reply = |response| Wire::Response {
                    thread_id: "picker".into(),
                    generation: 1,
                    response,
                };
                peer.send(reply(AgentResponse::ConnectStatus(
                    ConnectStatus::Pending {
                        provider: provider.into(),
                        url: "https://login.example.org/device".into(),
                        user_code: "DEMO-123".into(),
                        message: "Untrusted message".into(),
                    },
                )))
                .await
                .unwrap();
                assert!(
                    matches!(rx.recv().await, Some(UiEvent::LoginPending {id:current, prompt})
                    if id == current && prompt.code == "DEMO-123" && prompt.url == "https://login.example.org/device")
                );
                peer.send(reply(AgentResponse::ConnectStatus(ConnectStatus::Done {
                    provider: provider.into(),
                })))
                .await
                .unwrap();
                if !reauth {
                    assert!(
                        matches!(peer.next().await, Some(Ok(WireFrame::Wire(Wire::Request {
                        thread_id, request:AgentRequest::AddConnection { name,provider,api_key,auth,.. }
                    }))) if thread_id == "picker" && name == "Personal login" && provider == "demo"
                        && auth.negotiated_provider() == Some("demo") && api_key.is_empty())
                    );
                }
                peer.send(reply(AgentResponse::ProviderKeys(vec![])))
                    .await
                    .unwrap();
                peer.send(reply(AgentResponse::ProviderPicker(after)))
                    .await
                    .unwrap();
            };
            let (outcome, ()) = tokio::time::timeout(std::time::Duration::from_secs(3), async {
                tokio::join!(client, server)
            })
            .await
            .unwrap();
            assert!(matches!(outcome, Ok(Outcome::Connections(list))
                if list.rows.len() == 2 && list.rows[1].name == name && list.rows[1].models == ["small"]));
            assert!(rx.try_recv().is_err());
        }
    }

    #[tokio::test]
    #[ignore = "requires scripts/build_catalog.py --require-pin"]
    async fn bundled_oauth_flows_derive_login_origins_from_the_reviewed_manifests() {
        let catalog = catalog::load(false).await.unwrap();
        for (id, method, host) in [
            ("chatgpt-plan", LoginMethod::Browser, "auth.openai.com"),
            ("antigravity", LoginMethod::Browser, "accounts.google.com"),
            ("github-copilot", LoginMethod::Device, "github.com"),
        ] {
            let entry = catalog.entries.iter().find(|entry| entry.id == id).unwrap();
            let flow = Flow::reviewed(entry).await.unwrap();
            assert_eq!(flow.method, method);
            assert_eq!(flow.login.host_str(), Some(host));
        }
    }
}
