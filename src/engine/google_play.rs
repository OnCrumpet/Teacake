//! Google Play: the real Play Store, in Teacake's own engine or in Droidloom,
//! whose package `droidloom-gapps` adds it. The person signs in and installs
//! there; Teacake only opens an app's page in it, and sees neither the account
//! nor the files.

use std::{
    env, fs,
    io::{self, IsTerminal},
};

use serde::Serialize;

use super::{
    Engine, EngineId, Services, apk_starter,
    droidloom::{self, InUse},
};
use crate::brand;
use crate::error::{Code, Error, Result};

const STORE: &str = "com.android.vending";

#[derive(Debug, Serialize)]
pub struct Status {
    /// The engine that the rest is about.
    pub engine: EngineId,
    pub state: State,
    /// Why it cannot run here, whatever is installed.
    pub problem: Option<Problem>,
    /// Whether Droidloom's Android runs now.
    pub running: bool,
    /// Whether adding it means that Android starts over empty, so that the
    /// person can be asked before `setup`.
    pub start_over: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    /// Droidloom is not installed.
    NoDroidloom,
    /// The engine is not there, or has no Google Play.
    NotAdded,
    /// Droidloom has microG instead, which has no store.
    Microg,
    /// Android started without it once, and cannot take it in any more.
    NeedsNewStorage,
    /// It can be opened. Whether somebody is signed in is not known.
    Ready,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Problem {
    Processor,
    NoGraphics,
    NoWayland,
}

impl State {
    pub fn advice(self) -> &'static str {
        match self {
            State::NoDroidloom | State::NotAdded => "Google Play is not installed yet",
            State::Microg => {
                "Android has microG on this computer, which has no app store. \
                 Google Play can take its place"
            }
            State::NeedsNewStorage => {
                "Google Play is installed, but Android was set up without it and has to start over \
                 to use it"
            }
            State::Ready => "Google Play is ready to open",
        }
    }
}

impl Status {
    /// How to get it in a terminal.
    pub fn how(&self) -> String {
        format!(
            "To set it up: {} setup {} --with google-play{}",
            brand::COMMAND,
            self.engine.name(),
            if self.start_over { " --start-over" } else { "" }
        )
    }
}

impl Problem {
    pub fn reason(self) -> &'static str {
        match self {
            Problem::Processor => "Google Play does not run on this computer's processor",
            Problem::NoGraphics => {
                "Google Play needs a graphics card, and its driver was not found"
            }
            Problem::NoWayland => {
                "Google Play needs a Wayland desktop. Log out, and choose one without \"X11\" in its name \
                 on the login screen"
            }
        }
    }
}

/// Quick, and does not start Android. Without a choice it is about the engine
/// that has Google Play, and else about the light one, where adding it needs no
/// administrator, no certain desktop, and no fresh start of Android.
pub fn status(asked: Option<EngineId>) -> Status {
    let about = |id| match id {
        EngineId::Droidloom => in_droidloom(),
        EngineId::ApkStarter => in_apk_starter(),
    };
    if let Some(id) = asked {
        return about(id);
    }
    EngineId::ALL
        .into_iter()
        .map(about)
        .find(|status| status.state == State::Ready && status.problem.is_none())
        .unwrap_or_else(in_apk_starter)
}

fn in_apk_starter() -> Status {
    Status {
        engine: EngineId::ApkStarter,
        state: if apk_starter::has_google_play() {
            State::Ready
        } else {
            State::NotAdded
        },
        problem: super::abis().is_empty().then_some(Problem::Processor),
        running: false,
        start_over: false,
    }
}

fn in_droidloom() -> Status {
    let droidloom = droidloom::find();
    Status {
        engine: EngineId::Droidloom,
        running: droidloom.as_ref().is_some_and(|d| d.running()),
        state: if droidloom.is_some() {
            state(droidloom::added(), droidloom::in_use())
        } else {
            State::NoDroidloom
        },
        problem: problem(),
        start_over: droidloom::in_use().blocks(Services::GooglePlay),
    }
}

/// From the services that are installed for Android, and those that it uses.
fn state(added: Option<Services>, in_use: InUse) -> State {
    match (added, in_use) {
        (Some(Services::GooglePlay), InUse::Undecided | InUse::Has(Services::GooglePlay)) => {
            State::Ready
        }
        (Some(Services::GooglePlay), _) => State::NeedsNewStorage,
        (Some(Services::Microg), _) => State::Microg,
        (None, _) => State::NotAdded,
    }
}

fn problem() -> Option<Problem> {
    let graphics = || {
        fs::read_dir("/dev/dri")
            .into_iter()
            .flatten()
            .flatten()
            .any(|node| node.file_name().to_string_lossy().starts_with("renderD"))
    };
    if super::abis().is_empty() {
        Some(Problem::Processor)
    } else if !graphics() {
        Some(Problem::NoGraphics)
    } else if env::var_os("WAYLAND_DISPLAY").is_none() {
        Some(Problem::NoWayland)
    } else {
        None
    }
}

/// Opens an app's page in the Play Store.
pub fn open(package: &str, asked: Option<EngineId>) -> Result<EngineId> {
    let status = status(asked);
    if status.state != State::Ready {
        return Err(Error::new(
            Code::NoGooglePlay,
            format!("{}. {}", status.state.advice(), status.how()),
        ));
    }
    if let Some(problem) = status.problem {
        let code = match problem {
            Problem::NoWayland => Code::NoWayland,
            Problem::Processor | Problem::NoGraphics => Code::EngineStart,
        };
        return Err(Error::new(code, problem.reason()));
    }
    // Droidloom opens no https links in apps, so not the page's web address.
    let page = format!("market://details?id={package}");
    let gone = || Error::new(Code::NoGooglePlay, State::NotAdded.advice());
    if status.engine == EngineId::ApkStarter {
        let engine = apk_starter::find().ok_or_else(gone)?;
        engine.launch(STORE, Some(&page))?;
        return Ok(status.engine);
    }
    let engine = droidloom::find().ok_or_else(gone)?;
    engine.launch(STORE, Some(&page))?;
    // Opened together with a new Android, its window now and then stays blank
    // for good, until it is closed and opened again.
    if !status.running && engine.stays_blank(STORE) {
        engine.close(STORE);
        engine.launch(STORE, Some(&page))?;
    }
    Ok(status.engine)
}

/// Asks in a terminal before Google's software comes into the light engine.
/// Another program asks the person itself and says so with `--agreed`.
pub fn agrees() -> Result<()> {
    if !io::stdin().is_terminal() {
        return Err(Error::new(
            Code::NoEngine,
            format!(
                "this asks a question first. Run it in a terminal: {} setup apk-starter --with \
                 google-play",
                brand::COMMAND
            ),
        ));
    }
    println!(
        "This adds Google Play to {}'s own engine, about 200 MB with the engine itself. You sign in \
         with your Google account, and get apps as on a phone. It is Google's own software under \
         Google's terms, not open source, and Google has not approved its use here. It connects to \
         Google when you open it. microG, which is open source, comes with it in the place of \
         Google's other services.",
        brand::NAME
    );
    if super::yes("Install it now?")? {
        Ok(())
    } else {
        Err(Error::new(Code::Cancelled, "Google Play was not installed"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tells_whether_it_can_open() {
        let (play, microg) = (Services::GooglePlay, Services::Microg);
        for (added, in_use, expected) in [
            (None, InUse::Has(play), State::NotAdded),
            (None, InUse::Undecided, State::NotAdded),
            (Some(play), InUse::Undecided, State::Ready),
            (Some(play), InUse::Has(play), State::Ready),
            (Some(play), InUse::Has(microg), State::NeedsNewStorage),
            (Some(play), InUse::Nothing, State::NeedsNewStorage),
            (Some(microg), InUse::Has(microg), State::Microg),
        ] {
            assert_eq!(state(added, in_use), expected);
        }
    }
}
