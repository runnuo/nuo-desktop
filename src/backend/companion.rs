//! A private plugin runtime owned by this Desktop profile and window.
//! Neither executable lookup nor discovery may fall back to a user server.

use super::wire::Socket;
use nuo_host::{
    discovery::{self, Discovery},
    ipc, process,
};
use nuo_protocol::wire::ServerHelloInfo;
use std::{
    fs, io,
    path::{Path, PathBuf},
    process::Stdio,
    time::{Duration, Instant},
};
use tokio::process::{Child, Command};

pub(super) struct Companion {
    runtime: Option<Runtime>,
    server_id: Option<String>,
}

struct Runtime {
    child: Child,
    identity: process::ProcessIdentity,
    _tree: process::OwnedProcessTree,
    instance: PathBuf,
    _alias: Option<tempfile::TempDir>,
}

fn server_checkout(desktop: &Path) -> PathBuf {
    // Never fall through to a different checkout if the matching build is missing.
    desktop.with_file_name(if desktop.ends_with("nuo-desktop-local") {
        "nuo-server-local"
    } else {
        "nuo-server"
    })
}

fn executable() -> Result<PathBuf, String> {
    let name = format!("nuo-server{}", std::env::consts::EXE_SUFFIX);
    let exe = std::env::current_exe().map_err(|e| format!("Cannot locate Desktop: {e}"))?;
    let bin = exe
        .parent()
        .ok_or("Cannot locate the Desktop installation.")?;
    let (path, missing) = if cfg!(debug_assertions) && !bin.ends_with("bin") {
        (
            server_checkout(Path::new(env!("CARGO_MANIFEST_DIR")))
                .join("target/debug")
                .join(name),
            "Build the matching nuo-server debug binary in the adjacent checkout.",
        )
    } else {
        let prefix = bin
            .parent()
            .ok_or("Cannot locate the Desktop installation.")?;
        let libexec = prefix.join("libexec");
        let runtime = libexec.join("nuo-desktop");
        let missing = "The private plugin runtime is missing. Install Desktop with --with-plugins.";
        for dir in [&libexec, &runtime] {
            if !dir.symlink_metadata().is_ok_and(|m| m.is_dir()) {
                return Err(missing.into());
            }
        }
        (runtime.join(name), missing)
    };
    let meta = path.symlink_metadata().map_err(|_| missing)?;
    if !meta.is_file() {
        return Err("The bundled plugin runtime must be a regular file.".into());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if meta.mode() & 0o022 != 0 {
            return Err("The bundled plugin runtime is writable by other users.".into());
        }
    }
    Ok(path)
}

fn private_dir(dir: &Path) -> io::Result<()> {
    let mut builder = fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    if let Err(e) = builder.create(dir)
        && e.kind() != io::ErrorKind::AlreadyExists
    {
        return Err(e);
    }
    let meta = dir.symlink_metadata()?;
    if !meta.is_dir() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if meta.mode() & 0o077 != 0 {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
    }
    Ok(())
}

struct Profile {
    home: PathBuf,
    instance: PathBuf,
    alias: Option<tempfile::TempDir>,
}

fn profile() -> io::Result<Profile> {
    let data = std::path::absolute(crate::platform::paths::get().data_dir)?;
    fs::create_dir_all(&data)?;
    let home = data.join("runtime");
    private_dir(&home)?;
    // Workspace-free tool sessions use the child cwd as their file root.
    // Keep the server's credentials and transcripts outside that directory.
    private_dir(&home.join("workspace"))?;
    let server = home.join("nuo-server");
    private_dir(&server)?;
    for name in ["instance", "state", "config", "data", "cache"] {
        private_dir(&server.join(name))?;
    }
    let instance = server.join("instance");
    // Only socket discovery may use a transient name. NUO_HOME participates
    // in reviewed installation paths and receipts across child restarts.
    #[cfg(unix)]
    if instance.join("server.sock").as_os_str().len() >= 104 {
        use std::os::unix::fs::PermissionsExt;
        // Reserve space for the private directory, link and socket name.
        const SUFFIX: &str = "/nuo-XXXXXX/instance/server.sock";
        let base = std::env::var_os("XDG_RUNTIME_DIR")
            .map(PathBuf::from)
            .into_iter()
            .chain([std::env::temp_dir()])
            .find(|p| p.is_absolute() && p.as_os_str().len() + SUFFIX.len() < 104 && p.is_dir())
            .unwrap_or_else(|| PathBuf::from("/tmp"));
        let alias = tempfile::Builder::new()
            .prefix("nuo-")
            .permissions(fs::Permissions::from_mode(0o700))
            .tempdir_in(base)?;
        let short = alias.path().join("instance");
        std::os::unix::fs::symlink(&instance, &short)?;
        return Ok(Profile {
            home,
            instance: short,
            alias: Some(alias),
        });
    }
    Ok(Profile {
        home,
        instance,
        alias: None,
    })
}

#[cfg(target_os = "linux")]
fn terminate_on_parent_exit(cmd: &mut Command) {
    let parent = std::process::id();
    // SAFETY: the post-fork closure uses only Linux process syscalls and
    // errno. Check the parent again to cover death between fork and prctl.
    #[allow(unsafe_code)]
    unsafe {
        cmd.pre_exec(move || {
            if libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM) != 0 {
                return Err(io::Error::last_os_error());
            }
            if libc::getppid() as u32 != parent {
                return Err(io::Error::from_raw_os_error(libc::ESRCH));
            }
            Ok(())
        });
    }
}

impl Companion {
    pub(super) async fn start() -> Result<(Self, Socket, ServerHelloInfo), String> {
        let program = executable()?;
        let Profile {
            home,
            instance,
            alias,
        } = profile().map_err(|e| format!("Cannot open private runtime profile: {e}"))?;
        if nuo_host::lock::ProcessLock::is_locked(&instance.join("server.lock")) {
            return Err("A plugin runtime is already using this Desktop profile.".into());
        }
        let mut cmd = Command::new(program);
        cmd.args(["run", "--zero-tcp", "--grace", "1", "--idle-exit", "1"])
            .current_dir(home.join("workspace"))
            .env_clear()
            .env("NUO_HOME", &home)
            .env("HOME", home.join("workspace"))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .kill_on_drop(true);
        #[cfg(unix)]
        {
            cmd.env("PATH", "/usr/bin:/bin");
            if alias.is_some() {
                cmd.arg("--instance-alias").arg(&instance);
            }
        }
        #[cfg(target_os = "linux")]
        terminate_on_parent_exit(&mut cmd);
        let (child, tree) = process::spawn_owned(&mut cmd)
            .map_err(|e| format!("Cannot start the bundled plugin runtime: {e}"))?;
        let pid = child.id().ok_or("The plugin runtime exited at startup.")?;
        let identity = process::process_identity(pid)
            .map_err(|_| "Cannot identify the plugin runtime process.")?;
        let mut companion = Self {
            runtime: Some(Runtime {
                child,
                identity,
                _tree: tree,
                instance,
                _alias: alias,
            }),
            server_id: None,
        };
        let (socket, hello) = companion.open().await?;
        companion.server_id = Some(hello.server_id.clone());
        Ok((companion, socket, hello))
    }

    /// Open an independent owner connection, pinned to the original child.
    pub(super) async fn open(&self) -> Result<(Socket, ServerHelloInfo), String> {
        let runtime = self
            .runtime
            .as_ref()
            .ok_or("The plugin runtime is closed.")?;
        tokio::time::timeout(Duration::from_secs(15), async {
            loop {
                if !process::process_is_alive(runtime.identity) {
                    return Err("The plugin runtime exited unexpectedly.".into());
                }
                if let Some(info) = discovery::read_at(&runtime.instance.join("server.json"))
                    && info.pid == runtime.identity.pid
                {
                    let (socket, hello) = runtime.dial(info).await?;
                    if self
                        .server_id
                        .as_ref()
                        .is_some_and(|id| id != &hello.server_id)
                    {
                        return Err("The plugin runtime instance changed.".into());
                    }
                    if hello.phase.admits_work() {
                        return Ok((socket, hello));
                    }
                    if !hello.phase.is_initializing() {
                        return Err("The plugin runtime is unavailable.".into());
                    }
                } else if self.server_id.is_some() {
                    return Err("The plugin runtime discovery record changed.".into());
                }
                tokio::time::sleep(Duration::from_millis(40)).await;
            }
        })
        .await
        .map_err(|_| "The plugin runtime did not become ready in time.")?
    }

    pub(super) async fn shutdown(&mut self) {
        if let Some(runtime) = self.runtime.take() {
            let _ = tokio::task::spawn_blocking(move || drop(runtime)).await;
        }
    }
}

impl Runtime {
    async fn dial(&self, info: Discovery) -> Result<(Socket, ServerHelloInfo), String> {
        let key = format!(
            "server-{}",
            nuo_host::paths::project_bucket_name(&self.instance)
        );
        let expected = ipc::endpoint_for_instance(self.instance.join("server.sock"), &key)
            .map_err(|e| format!("Cannot resolve private IPC: {e}"))?;
        if info.pid != self.identity.pid
            || info.process_birth_token != Some(self.identity.birth_token)
            || info.port != 0
            || info.local_endpoint.as_ref() != Some(&expected)
        {
            return Err("The plugin runtime published an unexpected address or identity.".into());
        }
        if info.protocol != nuo_protocol::PROTOCOL_VERSION
            || info.version != env!("CARGO_PKG_VERSION")
        {
            return Err("The bundled plugin runtime does not match this Desktop build.".into());
        }
        let started_at = info.started_at;
        #[cfg(target_os = "linux")]
        let mut socket = {
            let ipc::LocalEndpoint::UnixSocket(path) = expected else {
                return Err("The plugin runtime requires a Unix socket.".into());
            };
            let stream = tokio::net::UnixStream::connect(path)
                .await
                .map_err(|e| format!("Cannot open private IPC: {e}"))?;
            if stream.peer_cred().ok().and_then(|cred| cred.pid()) != Some(info.pid as i32) {
                return Err("The plugin runtime socket belongs to another process.".into());
            }
            Socket::Native(tokio_util::codec::Framed::new(
                Box::new(stream),
                nuo_protocol::wire::NativeWireCodec,
            ))
        };
        #[cfg(not(target_os = "linux"))]
        let (_, mut socket) = Socket::dial_local(info).await?;
        let hello = socket.handshake().await?;
        if hello.protocol != nuo_protocol::PROTOCOL_VERSION
            || hello.version != env!("CARGO_PKG_VERSION")
            || hello.started_at != started_at
            || !process::process_is_alive(self.identity)
        {
            return Err("The plugin runtime failed identity verification.".into());
        }
        Ok((socket, hello))
    }
}

impl Drop for Runtime {
    fn drop(&mut self) {
        // Also covers cancelled startup and teardown after the async runtime
        // has stopped. The process-tree guard contains any remaining children.
        if process::request_termination(self.identity).is_ok() {
            let deadline = Instant::now() + Duration::from_millis(1500);
            while Instant::now() < deadline {
                if !matches!(self.child.try_wait(), Ok(None)) {
                    return;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
        }
        let _ = self.child.start_kill();
        let _ = self.child.try_wait();
    }
}

#[cfg(test)]
mod tests;
