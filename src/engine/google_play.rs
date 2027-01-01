//! Google Play inside Droidloom: the real Play Store, which Droidloom's package
//! `droidloom-gapps` adds. The person signs in and installs there; Teacake
//! only opens an app's page in it, and sees neither the account nor the files.

use std::{env, fs, path::Path};

use serde::Serialize;
use serde_json::Value;

use super::{Engine, droidloom};
use crate::error::{Code, Error, Result};

const STORE: &str = "com.android.vending";
/// Where Droidloom's package puts it.
const ADDED: &str = "/usr/lib/droidloom/addons/gapps";
/// Droidloom's settings. Only its first start writes them.
const SETTINGS: &str = "/etc/droidloom/cell.json";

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
        state: state(
            droidloom.is_some(),
            Path::new(ADDED).is_dir(),
            fs::read(SETTINGS).ok().as_deref(),
        ),
        problem: problem(),
    }
}

fn state(droidloom: bool, added: bool, settings: Option<&[u8]>) -> State {
    if !droidloom {
        return State::NoDroidloom;
    }
    if !added {
        return State::NotAdded;
    }
    // Without settings Android never started, and takes in what is installed.
    let started_without = settings.is_some_and(|settings| {
        let settings: Value = serde_json::from_slice(settings).unwrap_or_default();
        settings["gapps_dir"] != ADDED
    });
    if started_without {
        State::NeedsNewStorage
    } else {
        State::Ready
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
        let with = br#"{"gapps_dir": "/usr/lib/droidloom/addons/gapps"}"#;
        let microg = br#"{"gapps_dir": "/usr/lib/droidloom/addons/microg"}"#;
        for (droidloom, added, settings, expected) in [
            (false, false, None, State::NoDroidloom),
            (true, false, Some(&with[..]), State::NotAdded),
            (true, true, None, State::Ready),
            (true, true, Some(&with[..]), State::Ready),
            (true, true, Some(&microg[..]), State::NeedsNewStorage),
            (true, true, Some(&b"{}"[..]), State::NeedsNewStorage),
        ] {
            assert_eq!(state(droidloom, added, settings), expected);
        }
    }
}
