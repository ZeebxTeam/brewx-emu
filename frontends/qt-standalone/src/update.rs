//! The updater as the QML side sees it: `check` and `install` start a background thread, and the
//! QML timer reads the outcome through `poll`.
//!
//! Polling instead of signals keeps the QObject out of the worker thread: `Qt` would need a queued
//! connection to touch it from there, and nothing here is too fast for a 400 ms timer.

#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
    }

    extern "RustQt" {
        #[qobject]
        #[qml_element]
        type Updater = super::UpdaterRust;

        /// Looks for a newer nightly. Does nothing when one is already being downloaded.
        #[qinvokable]
        #[cxx_name = "check"]
        fn check(self: &Updater);

        /// Downloads the nightly found by `check`, installs it and asks the window to close.
        #[qinvokable]
        #[cxx_name = "install"]
        fn install(self: &Updater);

        /// `{ "build": …, "remote": …, "status": …, "available": …, "busy": …, "error": …, "quit": … }`
        #[qinvokable]
        #[cxx_name = "poll"]
        fn poll(self: &Updater) -> QString;

        /// Whether this binary is a nightly: a build from a working tree must not replace itself.
        #[qinvokable]
        #[cxx_name = "automatic"]
        fn automatic(self: &Updater) -> bool;
    }
}

use std::sync::{Mutex, MutexGuard};

use cxx_qt_lib::QString;

use brewx_update::{Check, Release};

#[derive(Default)]
pub struct UpdaterRust;

/// What the worker thread reports and the QML timer reads. One process, one update.
struct State {
    build: &'static str,
    remote: String,
    status: String,
    available: Option<Release>,
    busy: bool,
    error: bool,
    quit: bool,
}

impl Default for State {
    fn default() -> Self {
        Self {
            build: brewx_update::current_build(),
            remote: String::new(),
            status: String::new(),
            available: None,
            busy: false,
            error: false,
            quit: false,
        }
    }
}

static STATE: Mutex<State> = Mutex::new(State {
    build: brewx_update::current_build(),
    remote: String::new(),
    status: String::new(),
    available: None,
    busy: false,
    error: false,
    quit: false,
});

fn shared() -> MutexGuard<'static, State> {
    STATE.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

impl qobject::Updater {
    fn check(&self) {
        let mut state = shared();
        if state.busy || state.available.is_some() {
            return;
        }
        state.busy = true;
        state.status = "verificando a nightly…".into();
        drop(state);

        std::thread::spawn(|| {
            let result = brewx_update::check();
            let mut state = shared();
            state.busy = false;
            state.build = brewx_update::current_build();
            match result {
                Ok(Check::Available(release)) => {
                    state.remote = release.build.clone();
                    state.status = format!("nightly {} disponível", release.build);
                    state.available = Some(release);
                }
                Ok(Check::UpToDate { build }) => {
                    state.remote = build.clone();
                    state.status = format!("você está na última nightly ({build})");
                }
                Ok(Check::NotNightly { remote }) => {
                    state.remote = remote;
                    state.status = "este build não é uma nightly".into();
                }
                Err(e) => {
                    state.status = format!("não consegui conferir a atualização: {e}");
                    state.error = true;
                }
            }
        });
    }

    fn install(&self) {
        let mut state = shared();
        if state.busy {
            return;
        }
        let Some(release) = state.available.clone() else {
            return;
        };
        state.busy = true;
        state.error = false;
        state.status = "iniciando a atualização…".into();
        drop(state);

        std::thread::spawn(move || {
            let mut report = |line: &str| {
                let mut state = shared();
                state.status = line.to_owned();
            };
            // Relaunches the same binary with the same command line once the swap is done.
            match brewx_update::install(&release, true, &mut report) {
                Ok(()) => {
                    let mut state = shared();
                    state.status = "atualizado; reiniciando…".into();
                    state.quit = true;
                }
                Err(e) => {
                    let mut state = shared();
                    state.busy = false;
                    state.error = true;
                    state.status = format!("não consegui atualizar: {e}");
                }
            }
        });
    }

    fn poll(&self) -> QString {
        let state = shared();
        let available = state.available.is_some();
        let json = format!(
            "{{\"build\":{},\"remote\":{},\"status\":{},\"available\":{},\"busy\":{},\"error\":{},\"quit\":{}}}",
            json_string(&state.build),
            json_string(&state.remote),
            json_string(&state.status),
            available,
            state.busy,
            state.error,
            state.quit,
        );
        QString::from(&json)
    }

    fn automatic(&self) -> bool {
        brewx_update::is_nightly(brewx_update::current_build())
    }
}

fn json_string(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}
