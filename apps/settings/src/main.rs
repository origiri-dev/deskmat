//! `deskmat-settings`: the settings window of `deskmat`. A change is stored
//! and shown by the running shell at once.

mod screen;
mod single;

use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use clap::Parser;
use deskmat_core::config::DeskmatConfig;
use deskmat_ipc::{IpcCommand, IpcResponse, default_socket_path, send_command};
use slint::{ComponentHandle, Timer, TimerMode};

slint::include_modules!();

origiri_appearance::bind_tokens!(Theme = Tokens);

type Appearance = origiri_appearance::Appearance<Theme>;

/// Dragging a number changes it many times; it is stored when it rests.
const REST: Duration = Duration::from_millis(150);

#[derive(Parser)]
#[command(about = "Settings of the deskmat desktop shell", version)]
struct Args {
    /// The configuration file to change
    #[arg(short, long, value_name = "FILE")]
    config: Option<PathBuf>,
}

fn main() -> Result<()> {
    let path = Args::parse()
        .config
        .or_else(DeskmatConfig::default_config_path)
        .context("There is no home directory to keep the configuration in")?;

    let Some(_only) = single::claim()? else {
        return single::show_other();
    };
    slint::BackendSelector::new().select()?;
    slint::set_xdg_app_id(single::APP_ID)?;
    let window = SettingsWindow::new()?;
    // Without a readable file the screen shows the defaults, but they do not
    // replace the file: storing reads it again and fails the same way.
    let config = DeskmatConfig::load(&path).unwrap_or_else(|error| {
        window.set_error(format!("{error}").into());
        DeskmatConfig::default()
    });
    let appearance = Appearance::new(config.theme.to_settings());
    appearance.attach(&window);
    screen::prepare(&window, appearance.system());
    screen::show(&window, &config);
    window.set_note("Changes apply at once.".into());

    let store = Rc::new({
        let window = window.as_weak();
        move || {
            if let Some(window) = window.upgrade() {
                finish(&window, store(&window, &path));
            }
        }
    });
    let rest = Rc::new(Timer::default());

    let ui = window.global::<Config>();
    ui.on_changed_by_user({
        let (window, appearance) = (window.as_weak(), appearance.clone());
        let (store, rest) = (Rc::clone(&store), Rc::clone(&rest));
        move || {
            let Some(window) = window.upgrade() else {
                return;
            };
            let mut config = DeskmatConfig::default();
            screen::read(&window, &mut config);
            let theme = config.theme.to_settings();
            if appearance.settings() != theme {
                appearance.set_settings(theme);
            }
            let store = Rc::clone(&store);
            rest.start(TimerMode::SingleShot, REST, move || store());
        }
    });
    ui.on_reset_requested({
        let window = window.as_weak();
        move || {
            if let Some(window) = window.upgrade() {
                screen::show(&window, &DeskmatConfig::default());
                window.global::<Config>().invoke_changed_by_user();
            }
        }
    });

    window.run()?;
    // The window may close before the last change rested.
    if rest.running() {
        store();
    }
    Ok(())
}

/// Store what the screen shows and have the shell show it. What the user
/// should know about it, if that worked.
fn store(window: &SettingsWindow, path: &Path) -> Result<&'static str> {
    // Read again: the file may have changed since, and a file that cannot be
    // read must not be replaced.
    let mut config = DeskmatConfig::load(path)?;
    screen::read(window, &mut config);
    config.save_to_file(path)?;

    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    let answer = runtime.block_on(async {
        let socket = default_socket_path();
        let reload = send_command(&socket, &IpcCommand::ReloadConfig);
        tokio::time::timeout(Duration::from_secs(1), reload).await
    });
    match answer {
        Ok(Ok(IpcResponse::Error { message })) => {
            bail!("Stored, but deskmat does not take it: {message}")
        }
        Ok(Ok(_)) => Ok("Changes apply at once."),
        Ok(Err(_)) => Ok("Stored. deskmat is not running."),
        Err(_) => bail!("Stored, but deskmat does not answer."),
    }
}

fn finish(window: &SettingsWindow, stored: Result<&str>) {
    match stored {
        Ok(note) => {
            window.set_error("".into());
            window.set_note(note.into());
        }
        Err(error) => window.set_error(format!("{error:#}").into()),
    }
}
