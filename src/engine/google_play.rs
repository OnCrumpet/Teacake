//! Google Play inside Droidloom: the real Play Store, which Droidloom's package
//! `droidloom-gapps` adds. The person signs in and installs there; Teacake
//! only opens an app's page in it, and sees neither the account nor the files.

use std::{env, fs};

use serde::Serialize;

use super::{
    Engine, Services,
    droidloom::{self, InUse},
};
use crate::error::{Code, Error, Result};

const STORE: &str = "com.android.vending";

#[derive(Debug, Serialize)]
pub struct Status {
    pub state: State,
    /// Why Droidloom cannot run here, whatever is installed.
    pub problem: Option<Problem>,
    /// Whether Android runs now.
    pub running: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    /// Droidloom is not installed.
    NoDroidloom,
    /// Droidloom is there without Google Play.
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
            State::NoDroidloom => "Google Play needs Droidloom, which is not installed",
            State::NotAdded => {
                "Droidloom is here without Google Play, which is its package droidloom-gapps"
            }
            State::Microg => {
                "Droidloom has microG here, which stands in for Google's services but has no Google Play"
            }
            State::NeedsNewStorage => {
                "Google Play is installed, but Android has already started without it and needs new storage for it. \
                 \"droidloomctl reset-data\" makes that: Android starts empty, and its apps and their data \
                 stay in a renamed folder beside it"
            }
            State::Ready => "Google Play is ready to open",
        }
    }
}

impl Problem {
    pub fn reason(self) -> &'static str {
        match self {
            Problem::Processor => "Droidloom does not run on this kind of processor",
            Problem::NoGraphics => "Droidloom needs a graphics card with its driver",
            Problem::NoWayland => "Droidloom needs a Wayland session, and this is none",
        }
    }
}

/// Quick, and does not start Android.
pub fn status() -> Status {
    let droidloom = droidloom::find();
    Status {
        running: droidloom.as_ref().is_some_and(|d| d.running()),
        state: if droidloom.is_some() {
            state(droidloom::added(), droidloom::in_use())
        } else {
            State::NoDroidloom
        },
        problem: problem(),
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
pub fn open(package: &str) -> Result<()> {
    let status = status();
    let engine = droidloom::find()
        .filter(|_| status.state == State::Ready)
        .ok_or_else(|| Error::new(Code::NoGooglePlay, status.state.advice()))?;
    if let Some(problem) = status.problem {
        let code = match problem {
            Problem::NoWayland => Code::NoWayland,
            Problem::Processor | Problem::NoGraphics => Code::EngineStart,
        };
        return Err(Error::new(code, problem.reason()));
    }
    // Droidloom opens no https links in apps, so not the page's web address.
    engine.launch(STORE, Some(&format!("market://details?id={package}")))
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
