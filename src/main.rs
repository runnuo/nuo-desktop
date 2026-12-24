//! `nuo-desktop` entry point: CLI flags, `NUO_HOME` startup configuration,
//! background Tokio bridge, pre-fold global shortcuts, and the
//! `optics_app::Application` main loop.

#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used, clippy::panic))]

mod backend;
mod platform;
mod state;
mod ui;

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use optics_app::{Application, Config};
use tracing_subscriber::EnvFilter;

use crate::backend::bridge::BackendBridge;
use crate::platform::config::DesktopConfig;
use crate::platform::shortcuts::{self, GlobalShortcut};
use crate::platform::single_instance::DesktopInstanceLock;
use crate::state::{AppState, BackendCmd, ShellCommand, StartupMode, UserAction, reducer};

struct CliArgs {
    mode: StartupMode,
    sandbox_dir: Option<PathBuf>,
    extension: Option<Vec<String>>,
}

fn parse_args() -> Result<CliArgs, String> {
    let mut args = std::env::args().skip(1);
    let mut extension = None;
    let mut daemon = false;
    let mut connect_url: Option<String> = None;
    let mut token: Option<String> = None;
    let mut sandbox_dir: Option<PathBuf> = None;

    while let Some(arg) = args.next() {
        match arg.as_str() {
            "extension" => {
                extension = Some(args.collect());
                break;
            }
            "--daemon" => daemon = true,
            // Explicit local/embedded mode aliases (Local is the default).
            "--embedded" | "--local" | "--auto" => {}
            "--connect" => {
                let url = args
                    .next()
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
                    "nuo-desktop {}\n\nUsage:\n  nuo-desktop [--sandbox-dir <dir>] [--embedded | --daemon | --connect <url> [--token <token>]]\n  nuo-desktop [--sandbox-dir <dir>] {}",
                    env!("CARGO_PKG_VERSION"),
                    nuo_host::extensions::USAGE
                );
                std::process::exit(0);
            }
            other => return Err(format!("unknown argument: {other}")),
        }
    }

    let mode = if let Some(url) = connect_url {
        StartupMode::Remote { url, token }
    } else if daemon {
        StartupMode::LocalDaemon
    } else {
        StartupMode::Local
    };

    Ok(CliArgs {
        mode,
        sandbox_dir,
        extension,
    })
}

fn init_tracing() {
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
    let _ = tracing_subscriber::fmt().with_env_filter(filter).try_init();
}

fn shortcut_action(state: &AppState, shortcut: GlobalShortcut) -> Option<UserAction> {
    match shortcut {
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

    let cli = parse_args().map_err(std::io::Error::other)?;

    // Optional `--sandbox-dir` isolates `nuo-desktop`'s own XDG directories
    // (`desktop.json`, `desktop.lock`, logs) without altering `nuo-server`.
    if let Some(dir) = &cli.sandbox_dir {
        crate::platform::paths::install_sandbox(dir);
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
    let saved_config = DesktopConfig::load().sanitized();

    let mut bridge = BackendBridge::start().map_err(std::io::Error::other)?;
    let shutdown = bridge.shutdown_handle();

    let sandbox_display = cli.sandbox_dir.as_ref().map(|p| p.display().to_string());
    let mut app_state = AppState::with_config(&cli.mode, sandbox_display, saved_config.clone());
    app_state.desktop_plugins = platform::plugins::DesktopPlugins::load();
    bridge.send(BackendCmd::Connect(cli.mode));

    let shortcut_queue: Arc<Mutex<Vec<GlobalShortcut>>> = Arc::new(Mutex::new(Vec::new()));
    let event_queue = Arc::clone(&shortcut_queue);
    let build_queue = Arc::clone(&shortcut_queue);
    let latest_config = Arc::new(Mutex::new(saved_config));
    let stop_config = Arc::clone(&latest_config);
    let frame_config = Arc::clone(&latest_config);

    let config = Config::new("Nuo Desktop")?
        .app_id("dev.runnuo.desktop")?
        .size(1200, 780);

    Application::builder(config)
        .on_event(move |ev| {
            if let Some(shortcut) = shortcuts::classify(ev) {
                if let Ok(mut queue) = event_queue.lock() {
                    queue.push(shortcut);
                }
                false
            } else {
                true
            }
        })
        .on_start(|_host| {
            optics_window::window_set_min_size(760, 520);
            true
        })
        .on_stop(move |_stop| {
            if let Ok(cfg) = stop_config.lock() {
                let _ = cfg.save();
            }
            shutdown.shutdown_blocking();
        })
        .run(move |frame, input| {
            // 1. Claimed global shortcuts (pre-fold event filter)
            let pending_shortcuts = build_queue
                .lock()
                .map(|mut queue| std::mem::take(&mut *queue))
                .unwrap_or_default();
            for shortcut in pending_shortcuts {
                if let Some(action) = shortcut_action(&app_state, shortcut) {
                    for cmd in reducer::apply_action(&mut app_state, action) {
                        bridge.send(cmd);
                    }
                }
            }

            // 2. Background backend events
            for event in bridge.drain_events() {
                for cmd in reducer::apply_event(&mut app_state, event) {
                    bridge.send(cmd);
                }
            }

            // 3. Immediate-mode UI + resulting actions
            let actions = ui::build(&mut app_state, frame, input);
            for action in actions {
                for cmd in reducer::apply_action(&mut app_state, action) {
                    bridge.send(cmd);
                }
            }

            if let Ok(mut cfg) = frame_config.lock() {
                *cfg = app_state.config_snapshot();
            }
        })?;

    Ok(())
}
