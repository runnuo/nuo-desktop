//! `nuo-desktop` entry point: CLI flags, `NUO_HOME` startup configuration,
//! background Tokio bridge, pre-fold global shortcuts, and the
//! `optics_app::Application` main loop.

#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used, clippy::panic))]

mod backend;
mod platform;
mod state;
mod ui;

use std::cell::RefCell;
use std::path::PathBuf;

use optics_app::{Application, Config, window};
use tracing_subscriber::EnvFilter;

use crate::backend::bridge::BackendBridge;
use crate::platform::config::DesktopConfig;
use crate::platform::shortcuts::{self, GlobalShortcut};
use crate::platform::single_instance::DesktopInstanceLock;
use crate::state::{AppState, BackendCmd, ShellCommand, StartupMode, UserAction, reducer};

struct CliArgs {
    standalone: bool,
    mode: StartupMode,
    sandbox_dir: Option<PathBuf>,
    extension: Option<Vec<String>>,
    data: Option<Vec<String>>,
}

fn parse_args(mut args: impl Iterator<Item = String>) -> Result<CliArgs, String> {
    let mut extension = None;
    let mut data = None;
    let mut client = false;
    let mut standalone = false;
    let mut connect_url: Option<String> = None;
    let mut token: Option<String> = None;
    let mut sandbox_dir: Option<PathBuf> = None;

    while let Some(arg) = args.next() {
        match arg.as_str() {
            "data" => {
                data = Some(args.collect());
                break;
            }
            "extension" => {
                extension = Some(args.collect());
                break;
            }
            "--client" | "--daemon" => client = true,
            "--standalone" => standalone = true,
            // Legacy switches default to standalone and allow --connect to override.
            "--embedded" | "--local" | "--auto" => {}
            "--connect" => {
                let url = args
                    .next()
                    .filter(|url| !url.trim().is_empty() && !url.starts_with("--"))
                    .ok_or_else(|| "--connect requires a ws:// or wss:// URL".to_string())?;
                connect_url = Some(url);
            }
            "--token" => {
                let t = args
                    .next()
                    .ok_or_else(|| "--token requires a bearer token value".to_string())?;
                token = Some(t);
            }
            "--sandbox-dir" => {
                let dir = args
                    .next()
                    .ok_or_else(|| "--sandbox-dir requires a directory path".to_string())?;
                sandbox_dir = Some(PathBuf::from(dir));
            }
            "-V" | "--version" => {
                println!("nuo-desktop {}", env!("CARGO_PKG_VERSION"));
                std::process::exit(0);
            }
            "-h" | "--help" => {
                println!(
                    "nuo-desktop {}

Usage:
  nuo-desktop [--sandbox-dir <dir>] [--standalone]
  nuo-desktop [--sandbox-dir <dir>] --client [--connect <url> [--token <token>]]
  nuo-desktop [--sandbox-dir <dir>] {}

Data commands (standalone or --client over local IPC)
{}

  --standalone  Run the built-in agent in this process (also --embedded).
                Without a mode flag, Desktop resumes Local plugins if enabled.
  --client      Discover the local nuo-server over IPC (also --daemon).
  --connect     Connect directly to a WebSocket server. Implies --client.
                Use wss:// or loopback ws:// and supply NUO_TOKEN or --token.",
                    env!("CARGO_PKG_VERSION"),
                    nuo_host::extensions::USAGE,
                    nuo_host::data::USAGE
                );
                std::process::exit(0);
            }
            other => return Err(format!("unknown argument: {other}")),
        }
    }

    if standalone && (client || connect_url.is_some()) {
        return Err("--standalone cannot be combined with --client, --daemon or --connect".into());
    }
    let mode = if let Some(url) = connect_url {
        StartupMode::Remote { url, token }
    } else if client {
        StartupMode::LocalDaemon
    } else {
        StartupMode::Local
    };

    Ok(CliArgs {
        standalone,
        mode,
        sandbox_dir,
        extension,
        data,
    })
}

fn init_tracing() {
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
    let _ = tracing_subscriber::fmt().with_env_filter(filter).try_init();
}

fn shortcut_action(state: &AppState, shortcut: GlobalShortcut) -> Option<UserAction> {
    match shortcut {
        GlobalShortcut::OpenMarketplace => {
            Some(UserAction::RunCommand(ShellCommand::OpenMarketplace))
        }
        GlobalShortcut::OpenPalette => Some(UserAction::OpenPalette),
        GlobalShortcut::NewThread => Some(UserAction::CreateThread),
        GlobalShortcut::OpenSettings => Some(UserAction::OpenSettings),
        GlobalShortcut::ToggleSidebar => Some(UserAction::ToggleSidebar),
        GlobalShortcut::ToggleInspector => Some(UserAction::ToggleInspector),
        GlobalShortcut::OpenModelPicker => Some(UserAction::OpenModelPicker),
        GlobalShortcut::ToggleFind => Some(UserAction::ToggleFind),
        GlobalShortcut::CloseTab => Some(UserAction::RunCommand(ShellCommand::CloseTab)),
        GlobalShortcut::ReopenClosedTab => Some(UserAction::TabReopen),
        GlobalShortcut::NextTab => {
            let len = state.tabs.open.len();
            if len == 0 {
                None
            } else {
                Some(UserAction::TabSelect((state.tabs.active + 1) % len))
            }
        }
        GlobalShortcut::PrevTab => {
            let len = state.tabs.open.len();
            if len == 0 {
                None
            } else {
                Some(UserAction::TabSelect((state.tabs.active + len - 1) % len))
            }
        }
        GlobalShortcut::SelectTab(index) => {
            (index < state.tabs.open.len()).then_some(UserAction::TabSelect(index))
        }
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    init_tracing();

    let cli = parse_args(std::env::args().skip(1)).map_err(std::io::Error::other)?;

    // Optional `--sandbox-dir` isolates `nuo-desktop`'s own XDG directories
    // (`desktop.json`, `desktop.lock`, logs) without altering `nuo-server`.
    if let Some(dir) = &cli.sandbox_dir {
        crate::platform::paths::install_sandbox(dir);
    }

    if let Some(args) = cli.data {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()?;
        let output = runtime.block_on(backend::data::run(cli.mode, &args))?;
        println!("{output}");
        return Ok(());
    }
    if let Some(args) = cli.extension {
        return Ok(nuo_host::extensions::manage(
            &platform::paths::get().config_dir.join("extensions"),
            crate::platform::plugins::EXTENSION_HOST,
            &args,
        )?);
    }
    // Enforce single desktop instance per desktop XDG directory.
    let _instance_lock = DesktopInstanceLock::acquire().map_err(std::io::Error::other)?;
    let saved_config = DesktopConfig::load();

    let bridge = BackendBridge::start().map_err(std::io::Error::other)?;

    let sandbox_display = cli.sandbox_dir.as_ref().map(|p| p.display().to_string());
    let mode = if saved_config.managed && !cli.standalone && cli.mode == StartupMode::Local {
        StartupMode::Managed
    } else {
        cli.mode
    };
    let mut app_state = AppState::with_config(&mode, sandbox_display, saved_config);
    app_state.desktop_plugins = platform::plugins::DesktopPlugins::load();
    bridge.send(BackendCmd::Connect(mode));

    // Optics invokes every lifecycle hook on this thread. The pre-fold hook
    // only queues chords, so it never needs to borrow the running workbench.
    let desktop = RefCell::new((app_state, bridge));
    let shortcut_queue = RefCell::new(Vec::new());
    let mut last_frame = None;

    let config = Config::new("Nuo Desktop")?
        .app_id("dev.runnuo.desktop")?
        .size(1200, 780);

    Application::builder(config)
        .on_event(|ev| {
            let Some(shortcut) = window::event::key_press(ev).and_then(shortcuts::classify) else {
                return true;
            };
            shortcut_queue.borrow_mut().push(shortcut);
            Application::request_frame();
            false
        })
        .on_start(|mut host| {
            window::window_set_min_size(760, 520);
            desktop.borrow_mut().0.listing_images.start(&mut host);
            desktop.borrow_mut().0.view_stage.start(&mut host);
            desktop.borrow_mut().0.capture_textures.start(host);
            true
        })
        .on_stop(|_host| {
            let (state, bridge) = &mut *desktop.borrow_mut();
            state.listing_images.stop();
            state.view_stage.stop();
            state.capture_textures.stop();
            // Let pending saves finish before writing the final window state.
            if let Err(err) = bridge.shutdown_blocking() {
                eprintln!("Desktop backend stopped unexpectedly: {err}");
            }
            if let Err(err) = state.config_snapshot().save() {
                eprintln!("{err}");
            }
        })
        .run(|frame, input| {
            let (state, bridge) = &mut *desktop.borrow_mut();
            // 1. Claimed global shortcuts (pre-fold event filter)
            for shortcut in shortcut_queue.borrow_mut().drain(..) {
                if let Some(action) = shortcut_action(state, shortcut) {
                    for cmd in reducer::apply_action(state, action) {
                        bridge.send(cmd);
                    }
                }
            }

            // 2. Background backend events
            for event in bridge.drain_events() {
                for cmd in reducer::apply_event(state, event) {
                    bridge.send(cmd);
                }
            }

            // 3. Immediate-mode UI + resulting actions
            last_frame = Some((
                input.display_size(),
                state.palette.open,
                state.threads.len(),
            ));
            let actions = ui::build(state, frame, input);
            // Actions update state after this frame's scene has already been built.
            // An idle window may have no animation or backend event to wake it.
            // Toast lifetimes advance with frame time even when the user is idle.
            if !actions.is_empty() || !state.toasts.is_empty() {
                Application::request_frame();
            }
            for action in actions {
                for cmd in reducer::apply_action(state, action) {
                    bridge.send(cmd);
                }
            }
        })
        .map_err(|error| {
            // Platform errors can arrive from the presenter after a frame was
            // built. Keep the last scene's context without logging user content.
            let context = match last_frame {
                Some(((w, h), commands, sessions)) => {
                    format!("last UI frame {w}x{h}, commands={commands}, sessions={sessions}")
                }
                None => "before the first UI frame".into(),
            };
            format!("Optics {} ({context}): {error}", window::version())
        })?;

    Ok(())
}

#[cfg(test)]
mod cli_tests {
    use super::*;

    fn parse(args: &[&str]) -> Result<CliArgs, String> {
        parse_args(args.iter().map(|arg| arg.to_string()))
    }

    #[test]
    fn startup_modes_and_legacy_aliases() {
        assert_eq!(parse(&[]).unwrap().mode, StartupMode::Local);
        for arg in ["--standalone", "--embedded", "--local", "--auto"] {
            assert_eq!(parse(&[arg]).unwrap().mode, StartupMode::Local);
        }
        for arg in ["--client", "--daemon"] {
            assert_eq!(parse(&[arg]).unwrap().mode, StartupMode::LocalDaemon);
        }
        let url = "wss://example.org/nuo";
        for args in [
            vec!["--connect", url],
            vec!["--client", "--connect", url],
            vec!["--connect", url, "--client"],
        ] {
            assert_eq!(
                parse(&args).unwrap().mode,
                StartupMode::Remote {
                    url: url.into(),
                    token: None
                }
            );
        }
        assert_eq!(
            parse(&["--client", "--connect", url, "--token", "test"])
                .unwrap()
                .mode,
            StartupMode::Remote {
                url: url.into(),
                token: Some("test".into())
            }
        );
        assert!(parse(&["--standalone", "--client"]).is_err());
        assert!(parse(&["--standalone", "--connect", url]).is_err());
        assert!(
            parse(&["--client", "--connect", "--token", "test"])
                .is_err_and(|e| e.contains("--connect") && !e.contains("test"))
        );
    }
}
