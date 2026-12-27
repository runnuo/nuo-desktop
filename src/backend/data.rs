//! Headless data management and opt-in standalone retrieval.
use super::{ActiveBackendKind, BackendManager, ControlRequest, StartupMode};
use crate::platform::paths;
use nuo_agent::{Agent, RoundMaterial, RoundRetrieval};
use nuo_host::data::{DataStore, Reader, Source, command};
use nuo_protocol::{AgentRetrievalPolicy, knowledge::merge};
use std::{path::PathBuf, sync::Arc, time::Duration};

pub(crate) async fn run(mode: StartupMode, args: &[String]) -> Result<String, String> {
    match mode {
        StartupMode::Remote { .. } => {
            Err("data management requires local IPC or standalone mode".into())
        }
        StartupMode::Local => {
            let store = DataStore::new(paths::get().data_dir);
            command(args, |r| std::future::ready(store.execute_owner(r))).await
        }
        StartupMode::LocalDaemon | StartupMode::Managed => {
            let mut manager = BackendManager::new();
            let link = manager.connect(mode, None, Arc::new(|| {})).await?;
            // Discovery may fall back to a loopback WebSocket.
            let result = if link.kind == ActiveBackendKind::LocalDaemon {
                let backend = &manager;
                command(args, |request| async move {
                    backend
                        .send_control(ControlRequest::ManageKnowledge {
                            request: Box::new(request),
                        })
                        .await?
                        .ok_or_else(|| "missing data response".into())
                })
                .await
            } else {
                Err("data management requires local IPC".into())
            };
            manager.disconnect().await;
            result
        }
    }
}

pub(super) const ROLE: &str = "developer";

pub(super) struct Retrieval {
    session: String,
    root: PathBuf,
    policy: AgentRetrievalPolicy,
}

impl Retrieval {
    pub(super) fn load(session: &str) -> Option<Arc<Self>> {
        let dirs = paths::get();
        let bytes =
            nuo_host::secure_file::read_private(&dirs.config_dir.join("retrieval.json")).ok()?;
        let policy: AgentRetrievalPolicy = serde_json::from_slice(&bytes).ok()?;
        policy.validate().ok()?;
        if !policy.auto || policy.producers.iter().any(|p| Source::parse(p).is_none()) {
            return None;
        }
        Some(Arc::new(Self {
            session: session.into(),
            root: dirs.data_dir,
            policy,
        }))
    }
}

#[async_trait::async_trait]
impl RoundRetrieval for Retrieval {
    async fn prepare(&self, agent: &Agent, session: &str, query: &str) -> RoundMaterial {
        if self.session != session
            || agent.active_role().as_deref() != Some(ROLE)
            || query.trim().is_empty()
            || query.len() > 16384
        {
            return RoundMaterial::default();
        }
        let deadline =
            tokio::time::Instant::now() + Duration::from_millis(self.policy.max_latency_ms);
        let jobs = self.policy.producers.iter().map(|id| async move {
            let source = Source::parse(id)?;
            if agent.retrieval_denied(source.permission()) {
                return None;
            }
            source
                .search(
                    self.root.clone(),
                    Reader::new(ROLE, session),
                    query,
                    self.policy.top_k,
                    deadline,
                )
                .await
        });
        let batches: Vec<_> = futures::future::join_all(jobs)
            .await
            .into_iter()
            .map(Option::unwrap_or_default)
            .collect();
        RoundMaterial {
            evidence: merge(&self.policy, &batches),
            ..Default::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn remote_data_command_never_falls_back_to_standalone() {
        let args = crate::parse_args(
            ["--connect", "ws://127.0.0.1:1", "data", "request", "-"]
                .into_iter()
                .map(String::from),
        )
        .unwrap();
        assert!(
            run(args.mode, &args.data.unwrap())
                .await
                .unwrap_err()
                .contains("local IPC")
        );
    }
}
