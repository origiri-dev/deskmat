//! `deskmat-lock`: locks the session until the user enters their password.
//!
//! It is a program of its own, so that the session stays locked whatever
//! happens to the shell. If this program itself ends before the password was
//! entered, the compositor keeps everything hidden.

mod password;

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::io::{Write, stdout};
use std::path::PathBuf;
use std::rc::{Rc, Weak};
use std::thread;
use std::time::Duration;

use anyhow::{Result, ensure};
use clap::Parser;
use deskmat_core::clock::Moment;
use deskmat_core::config::DeskmatConfig;
use deskmat_platform::{Lock, ShellRuntime, Windows};
use deskmat_ui::{Appearance, LockPhase, LockScreen};
use slint::{ComponentHandle, Timer, TimerMode};
use tracing::{error, warn};

use crate::password::{Checker, Typed};

#[derive(Parser)]
#[command(
    about = "Locks the session until the password is entered. Prints `locked` once it is",
    version
)]
struct Args {
    /// The configuration file to take the look from
    #[arg(short, long, value_name = "FILE")]
    config: Option<PathBuf>,

    /// Lock nothing: ask for the password in the terminal, and tell whether
    /// it would unlock the session
    #[arg(long)]
    check: bool,
}

thread_local! {
    /// The screens, for the answer from the thread that checks.
    static SCREENS: RefCell<Weak<Screens>> = const { RefCell::new(Weak::new()) };
}

struct Screens {
    windows: Windows,
    appearance: Appearance,
    checker: Checker,
    lock: Lock,
    /// By the name of their output.
    screens: RefCell<BTreeMap<String, LockScreen>>,
    typed: RefCell<Typed>,
    phase: Cell<LockPhase>,
    trouble: RefCell<String>,
    clock: Timer,
}

fn main() -> Result<()> {
    let args = Args::parse();
    tracing_subscriber::fmt()
        .with_writer(std::io::stderr)
        .init();

    let config = args
        .config
        .or_else(DeskmatConfig::default_config_path)
        .map(|path| DeskmatConfig::load(&path))
        .unwrap_or_else(|| Ok(DeskmatConfig::default()))
        .unwrap_or_else(|error| {
            // How it looks matters less than that it locks.
            warn!("{error}");
            DeskmatConfig::default()
        });
    // Before the session is locked: without it nothing could unlock it.
    let checker = Checker::new()?;

    if args.check {
        ensure!(
            checker.check(password::ask()?)?,
            "That is not the password. The session would stay locked"
        );
        println!("That is the password. It would unlock the session");
        return Ok(());
    }

    let mut runtime = ShellRuntime::new()?;
    let lock = runtime.lock_session(|| {
        let mut out = stdout();
        // Whoever started it may not listen.
        let _ = writeln!(out, "locked").and_then(|()| out.flush());
    })?;
    let screens = Rc::new(Screens {
        windows: runtime.windows(),
        appearance: Appearance::new(config.theme.to_settings()),
        checker,
        lock,
        screens: RefCell::default(),
        typed: RefCell::new(Typed::new()),
        phase: Cell::new(LockPhase::Waiting),
        trouble: RefCell::default(),
        clock: Timer::default(),
    });
    SCREENS.set(Rc::downgrade(&screens));
    let weak = Rc::downgrade(&screens);
    screens
        .clock
        .start(TimerMode::Repeated, Duration::from_secs(1), move || {
            if let Some(screens) = weak.upgrade() {
                screens.show();
            }
        });
    let weak = Rc::downgrade(&screens);
    runtime.on_outputs_changed(move |outputs| {
        if let Some(screens) = weak.upgrade()
            && let Err(error) = screens.place(outputs)
        {
            // What it does not cover, the compositor hides.
            error!("Not every output has a lock screen: {error:#}");
        }
    });
    runtime.run()
}

impl Screens {
    /// Have a screen on each of `outputs`.
    fn place(self: &Rc<Self>, outputs: &[String]) -> Result<()> {
        let mut screens = self.screens.borrow_mut();
        for (_, gone) in screens.extract_if(.., |output, _| !outputs.contains(output)) {
            // A shown window keeps its component.
            gone.hide()?;
        }
        for output in outputs {
            if screens.contains_key(output) {
                continue;
            }
            let screen = self.windows.create_lock(output, LockScreen::new)?;
            self.appearance.attach(&screen);
            self.connect(&screen);
            screen.set_user(self.checker.user.as_str().into());
            screen.show()?;
            screen.invoke_take_focus();
            screens.insert(output.clone(), screen);
        }
        drop(screens);
        self.show();
        Ok(())
    }

    fn connect(self: &Rc<Self>, screen: &LockScreen) {
        let type_on = |change: fn(&mut Typed, &str)| {
            let screens = Rc::downgrade(self);
            move |text: &str| {
                if let Some(screens) = screens.upgrade() {
                    screens.change(|typed| change(typed, text));
                }
            }
        };
        let add = type_on(Typed::add);
        screen.on_key_typed(move |text| add(&text));
        let erase = type_on(|typed, _| typed.erase());
        screen.on_erased(move || erase(""));
        let clear = type_on(|typed, _| {
            typed.take();
        });
        screen.on_cleared(move || clear(""));
        let screens = Rc::downgrade(self);
        screen.on_submitted(move || {
            if let Some(screens) = screens.upgrade() {
                screens.submit();
            }
        });
    }

    fn change(&self, change: impl FnOnce(&mut Typed)) {
        // What is being checked is no longer to be changed.
        if self.phase.get() == LockPhase::Checking {
            return;
        }
        change(&mut self.typed.borrow_mut());
        self.phase.set(LockPhase::Waiting);
        self.show();
    }

    /// Have the password checked. That takes a while, so it is done elsewhere.
    fn submit(&self) {
        if self.phase.get() == LockPhase::Checking {
            return;
        }
        let password = self.typed.borrow_mut().take();
        let checker = self.checker.clone();
        let started = thread::Builder::new()
            .name("password".into())
            .spawn(move || {
                let answer = checker.check(password);
                let _ = slint::invoke_from_event_loop(move || {
                    if let Some(screens) = SCREENS.with_borrow(Weak::upgrade) {
                        screens.answer(answer);
                    }
                });
            });
        match started {
            Ok(_) => self.phase.set(LockPhase::Checking),
            Err(error) => self.fail(&error.into()),
        }
        self.show();
    }

    fn answer(&self, answer: Result<bool>) {
        match answer {
            // The only way out.
            Ok(true) => self.lock.unlock(),
            Ok(false) => self.phase.set(LockPhase::Wrong),
            Err(error) => self.fail(&error),
        }
        self.show();
    }

    fn fail(&self, error: &anyhow::Error) {
        error!("{error:#}");
        self.trouble.replace(format!("{error:#}"));
        self.phase.set(LockPhase::Broken);
    }

    fn show(&self) {
        let now = Moment::now();
        for screen in self.screens.borrow().values() {
            screen.set_time(now.time().into());
            screen.set_date(now.date().into());
            screen.set_typed(self.typed.borrow().count() as i32);
            screen.set_phase(self.phase.get());
            screen.set_trouble(self.trouble.borrow().as_str().into());
        }
    }
}
