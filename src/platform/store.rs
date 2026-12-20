//! Desktop-owned lightweight thread persistence (`$XDG_DATA_HOME/nuo-desktop/threads/`).
//!
//! Intentionally independent of `nuo-server`'s SQLite `nuo-persistence` schema:
//! each desktop thread is stored as one atomic JSON document under `nuo-desktop`'s
//! own XDG data directory, and implements [`nuo_agent::SessionPort`] directly so
//! `nuo-desktop` can run monolithic in-process agent orchestration without
//! spinning up a server or sharing storage with `nuo-server`.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use async_trait::async_trait;
use nuo_agent::session::{ConversationStore, SubagentSessionFactory, TurnStore, UsageStore};
use nuo_agent::{InMemorySession, SessionPort};
use nuo_context::store::ContextStore;
use nuo_protocol::{
    CommitTurn, ContextProjectionResult, Message, RequestUsageRecord, RetryPoint, RoundInterrupt,
    Thread, ThreadContextBaseline, ThreadId, TodoList,
};
use nuo_tool_execution::preferences::ToolPreferences;
use serde::{Deserialize, Serialize};
use tokio::sync::Mutex;

use crate::state::ThreadItem;

/// Persisted on-disk representation of one desktop-owned local thread.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DesktopThreadRecord {
    pub id: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace: Option<PathBuf>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    #[serde(default)]
    pub messages: Vec<Message>,
    #[serde(default)]
    pub todos: TodoList,
    #[serde(default)]
    pub disabled_tools: HashSet<String>,
    #[serde(default)]
    pub round_counter: u64,
    #[serde(default)]
    pub retry_pending: Option<RetryPoint>,
    #[serde(default)]
    pub usage_records: Vec<RequestUsageRecord>,
    #[serde(default)]
    pub revision: u64,
    #[serde(default)]
    pub updated_at: u64,
}

impl DesktopThreadRecord {
    pub fn to_thread_item(&self) -> ThreadItem {
        let workspace = self
            .workspace
            .as_ref()
            .map(|p| p.display().to_string())
            .unwrap_or_default();
        ThreadItem {
            id: self.id.clone(),
            title: if self.title.trim().is_empty() {
                "Untitled thread".to_string()
            } else {
                self.title.clone()
            },
            workspace,
            status: "Idle".to_string(),
            message_count: self.messages.len(),
            updated_at: self.updated_at,
        }
    }
}

/// Manages `nuo-desktop`'s own local threads directory.
#[derive(Debug, Clone)]
pub struct DesktopThreadStore {
    root: PathBuf,
}

impl DesktopThreadStore {
    pub fn open_default() -> Self {
        Self {
            root: crate::platform::paths::threads_dir(),
        }
    }

    #[cfg(test)]
    pub fn open_in(root: PathBuf) -> Self {
        Self { root }
    }

    fn record_path(&self, id: &str) -> PathBuf {
        self.root.join(format!("{id}.json"))
    }

    /// List all persisted local desktop threads, newest first.
    pub fn list(&self) -> Vec<ThreadItem> {
        let Ok(entries) = std::fs::read_dir(&self.root) else {
            return Vec::new();
        };
        let mut items = Vec::new();
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("json") {
                continue;
            }
            if let Ok(bytes) = std::fs::read(&path)
                && let Ok(record) = serde_json::from_slice::<DesktopThreadRecord>(&bytes)
            {
                items.push(record.to_thread_item());
            }
        }
        items.sort_by_key(|b| std::cmp::Reverse(b.updated_at));
        items
    }

    /// Create and persist a new local desktop thread.
    pub fn create(
        &self,
        workspace: Option<PathBuf>,
        title: Option<String>,
    ) -> Result<DesktopSession, String> {
        let id = uuid::Uuid::new_v4().to_string();
        let now = now_secs();
        let record = DesktopThreadRecord {
            id: id.clone(),
            title: title
                .filter(|t| !t.trim().is_empty())
                .unwrap_or_else(|| "New thread".to_string()),
            workspace,
            role: Some("developer".to_string()),
            messages: Vec::new(),
            todos: TodoList::default(),
            disabled_tools: HashSet::new(),
            round_counter: 0,
            retry_pending: None,
            usage_records: Vec::new(),
            revision: 0,
            updated_at: now,
        };
        let path = self.record_path(&id);
        nuo_host::fsutil::atomic_write_json(&path, &record)
            .map_err(|err| format!("failed to write {}: {err}", path.display()))?;
        Ok(DesktopSession::from_record(path, record))
    }

    /// Load an existing local desktop thread by id.
    pub fn load(&self, id: &str) -> Result<DesktopSession, String> {
        let path = self.record_path(id);
        let bytes =
            std::fs::read(&path).map_err(|err| format!("failed to read thread {id}: {err}"))?;
        let record: DesktopThreadRecord =
            serde_json::from_slice(&bytes).map_err(|err| format!("corrupt thread {id}: {err}"))?;
        Ok(DesktopSession::from_record(path, record))
    }

    /// Rename a persisted local thread, returning its refreshed sidebar row.
    pub fn rename(&self, id: &str, title: Option<String>) -> Result<ThreadItem, String> {
        let path = self.record_path(id);
        let bytes =
            std::fs::read(&path).map_err(|err| format!("failed to read thread {id}: {err}"))?;
        let mut record: DesktopThreadRecord =
            serde_json::from_slice(&bytes).map_err(|err| format!("corrupt thread {id}: {err}"))?;
        record.title = title
            .filter(|t| !t.trim().is_empty())
            .unwrap_or_else(|| "Untitled thread".to_string());
        record.updated_at = now_secs();
        nuo_host::fsutil::atomic_write_json(&path, &record)
            .map_err(|err| format!("failed to persist {}: {err}", path.display()))?;
        Ok(record.to_thread_item())
    }

    /// Delete a local desktop thread file.
    pub fn delete(&self, id: &str) -> Result<(), String> {
        let path = self.record_path(id);
        if path.exists() {
            std::fs::remove_file(&path)
                .map_err(|err| format!("failed to delete thread {id}: {err}"))?;
        }
        Ok(())
    }
}

/// Live handle to one desktop-owned local thread, implementing
/// [`nuo_agent::SessionPort`] over atomic JSON persistence.
pub struct DesktopSession {
    id: String,
    role: Option<String>,
    workspace: Option<PathBuf>,
    path: PathBuf,
    state: Mutex<DesktopSessionState>,
}

struct DesktopSessionState {
    record: DesktopThreadRecord,
    thread: Thread,
    baseline: Option<ThreadContextBaseline>,
}

impl DesktopSession {
    fn from_record(path: PathBuf, record: DesktopThreadRecord) -> Self {
        let id = record.id.clone();
        let role = record.role.clone();
        let workspace = record.workspace.clone();
        let thread = Thread::new(ThreadId(id.clone()), record.updated_at * 1000);
        Self {
            id,
            role,
            workspace,
            path,
            state: Mutex::new(DesktopSessionState {
                record,
                thread,
                baseline: None,
            }),
        }
    }

    pub async fn snapshot(&self) -> DesktopThreadRecord {
        self.state.lock().await.record.clone()
    }

    fn flush(path: &Path, record: &DesktopThreadRecord) -> Result<(), String> {
        nuo_host::fsutil::atomic_write_json(path, record)
            .map_err(|err| format!("failed to persist {}: {err}", path.display()))
    }
}

#[async_trait]
impl ConversationStore for DesktopSession {
    async fn id(&self) -> String {
        self.id.clone()
    }

    fn role(&self) -> Option<String> {
        self.role.clone()
    }

    fn workspace(&self) -> Option<PathBuf> {
        self.workspace.clone()
    }

    async fn model_window(&self) -> Vec<Message> {
        self.state.lock().await.record.messages.clone()
    }

    async fn full_transcript(&self) -> Vec<Message> {
        self.state.lock().await.record.messages.clone()
    }
}

#[async_trait]
impl ContextStore for DesktopSession {
    async fn thread(&self) -> Thread {
        self.state.lock().await.thread.clone()
    }

    async fn todos(&self) -> TodoList {
        self.state.lock().await.record.todos.clone()
    }

    async fn set_todos(&self, todos: TodoList) -> Result<(), String> {
        let mut st = self.state.lock().await;
        st.record.todos = todos;
        st.record.updated_at = now_secs();
        Self::flush(&self.path, &st.record)
    }

    async fn commit_thread(&self, thread: &Thread) -> Result<(), String> {
        let mut st = self.state.lock().await;
        st.thread = thread.clone();
        let branch = st.thread.state.active_branch.clone();
        if let Ok(window) = nuo_protocol::ThreadWindow::from_thread(&st.thread, &branch, usize::MAX)
        {
            st.record.messages = nuo_protocol::RequestView::from_window(&window).messages;
        }
        st.record.revision = st.record.revision.saturating_add(1);
        st.record.updated_at = now_secs();
        Self::flush(&self.path, &st.record)
    }

    async fn commit_context_projection(
        &self,
        result: ContextProjectionResult,
    ) -> Result<(), String> {
        let mut st = self.state.lock().await;
        st.record.messages = result.model_window;
        st.record.revision = st.record.revision.saturating_add(1);
        st.record.updated_at = now_secs();
        Self::flush(&self.path, &st.record)
    }

    async fn ensure_context_baseline(
        &self,
        baseline: ThreadContextBaseline,
    ) -> Result<bool, String> {
        let mut st = self.state.lock().await;
        if st.baseline.is_some() {
            return Ok(false);
        }
        st.baseline = Some(baseline);
        Ok(true)
    }

    async fn complete_context_baseline(
        &self,
        baseline: ThreadContextBaseline,
    ) -> Result<bool, String> {
        let mut st = self.state.lock().await;
        if st.baseline.is_none() {
            return Ok(false);
        }
        st.baseline = Some(baseline);
        Ok(true)
    }
}

#[async_trait]
impl ToolPreferences for DesktopSession {
    async fn disabled_tools(&self) -> HashSet<String> {
        self.state.lock().await.record.disabled_tools.clone()
    }

    async fn set_disabled_tools(&self, tools: HashSet<String>) -> Result<(), String> {
        let mut st = self.state.lock().await;
        st.record.disabled_tools = tools;
        st.record.updated_at = now_secs();
        Self::flush(&self.path, &st.record)
    }
}

#[async_trait]
impl TurnStore for DesktopSession {
    async fn round_counter(&self) -> u64 {
        self.state.lock().await.record.round_counter
    }

    async fn set_round_counter(&self, round: u64) -> Result<(), String> {
        let mut st = self.state.lock().await;
        st.record.round_counter = round;
        st.record.updated_at = now_secs();
        Self::flush(&self.path, &st.record)
    }

    async fn retry_pending(&self) -> Option<RetryPoint> {
        self.state.lock().await.record.retry_pending.clone()
    }

    async fn clear_retry_pending(&self) -> Result<(), String> {
        let mut st = self.state.lock().await;
        st.record.retry_pending = None;
        st.record.updated_at = now_secs();
        Self::flush(&self.path, &st.record)
    }

    async fn record_round_interrupt(&self, _record: RoundInterrupt) -> Result<(), String> {
        Ok(())
    }

    async fn commit_turn(&self, turn: CommitTurn<'_>) -> Result<u64, String> {
        let mut st = self.state.lock().await;
        if let Some(expected) = turn.expected_revision
            && st.record.revision != expected
        {
            return Err(format!(
                "revision mismatch: expected {expected}, actual {}",
                st.record.revision
            ));
        }
        st.record.messages.extend(turn.appended.iter().cloned());
        if st.record.title == "New thread"
            && let Some(first_user) = st
                .record
                .messages
                .iter()
                .find(|m| matches!(m.role, nuo_protocol::Role::User))
        {
            let preview: String = first_user
                .content
                .lines()
                .next()
                .unwrap_or("")
                .chars()
                .take(48)
                .collect();
            if !preview.trim().is_empty() {
                st.record.title = preview;
            }
        }
        if let Some(round) = turn.round_counter {
            st.record.round_counter = round;
        }
        if !turn.usage_records.is_empty() {
            st.record
                .usage_records
                .extend(turn.usage_records.iter().cloned());
        }
        if let Some(retry) = turn.retry_point {
            st.record.retry_pending = retry;
        }
        st.record.revision = st.record.revision.saturating_add(1);
        st.record.updated_at = now_secs();
        Self::flush(&self.path, &st.record)?;
        Ok(st.record.revision)
    }
}

#[async_trait]
impl UsageStore for DesktopSession {
    async fn request_usage_records(&self) -> Vec<RequestUsageRecord> {
        self.state.lock().await.record.usage_records.clone()
    }

    async fn set_request_usage_records(
        &self,
        records: Vec<RequestUsageRecord>,
    ) -> Result<(), String> {
        let mut st = self.state.lock().await;
        st.record.usage_records = records;
        st.record.updated_at = now_secs();
        Self::flush(&self.path, &st.record)
    }
}

#[async_trait]
impl SubagentSessionFactory for DesktopSession {
    async fn open_subagent_session(
        &self,
        subagent_id: &str,
    ) -> Result<Arc<dyn SessionPort>, String> {
        Ok(Arc::new(InMemorySession::new(
            format!("{}:sub:{subagent_id}", self.id),
            self.role.clone(),
            self.workspace.clone(),
        )))
    }
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

#[cfg(test)]
mod integration {
    use super::*;

    #[tokio::test]
    async fn desktop_thread_store_round_trips_and_commits_turns() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let store = DesktopThreadStore::open_in(tmp.path().join("threads"));

        let session = store
            .create(Some(tmp.path().to_path_buf()), None)
            .expect("create succeeds");
        let id = session.id().await;

        let msg = Message::new(nuo_protocol::Role::User, "Hello desktop orchestration");
        let rev = session
            .commit_turn(CommitTurn::new(&[msg]))
            .await
            .expect("commit succeeds");
        assert_eq!(rev, 1);

        let reloaded = store.load(&id).expect("reload succeeds");
        let window = reloaded.model_window().await;
        assert_eq!(window.len(), 1);
        assert_eq!(window[0].content, "Hello desktop orchestration");

        let list = store.list();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].id, id);
        assert_eq!(list[0].title, "Hello desktop orchestration");

        store.delete(&id).expect("delete succeeds");
        assert!(store.list().is_empty());
    }
}
