//! Engines run the apps. Each is a separate program; this drives it through
//! its command line.

mod apk_starter;
mod droidloom;
mod droidloom_setup;
pub mod google_play;

use std::{
    env,
    io::{self, BufRead, Write},
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
};

use clap::ValueEnum;
use serde::{Deserialize, Serialize};

use crate::app::AppFile;
use crate::brand;
use crate::error::{Code, Error, Result};

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize, ValueEnum)]
#[serde(rename_all = "kebab-case")]
pub enum EngineId {
    /// Real Android in Linux namespaces. Runs the most apps.
    Droidloom,
    /// Android Translation Layer, without an Android system. Light, and needs
    /// no administrator.
    ApkStarter,
}

/// An app as an engine lists it.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct Installed {
    pub package: String,
    pub label: String,
    /// A PNG on this computer, where there is one.
    pub icon: Option<PathBuf>,
}

/// What an engine has for apps that use Google's services.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize, ValueEnum)]
#[serde(rename_all = "snake_case")]
pub enum Services {
    /// Google's own, with the Play Store.
    GooglePlay,
    /// An open-source stand-in for them, without a store.
    Microg,
}

/// Which engine it is, for programs that have to know what they get.
#[derive(Debug, Default, Serialize)]
pub struct State {
    pub version: Option<String>,
    /// The exact build, for a Flatpak: its commit.
    pub build: Option<String>,
    /// Whether it has Teacake's fixes. None for engines that need none.
    pub fixes: Option<bool>,
    /// Whether it is the build that belongs to this version of Teacake; if not,
    /// `setup` installs that. None when no build belongs to it.
    pub matches: Option<bool>,
    /// What it has for apps that use Google's services, where that is known.
    pub services: Option<Services>,
}

/// What the desktop's menu needs to know about an installed app.
pub struct MenuEntry {
    pub icon: Option<PathBuf>,
    /// How the desktop recognises the app's windows.
    pub window_class: String,
}

pub trait Engine {
    /// Installs or updates the app.
    fn install(&self, file: &AppFile, launch: bool) -> Result<()>;
    /// Starts an installed app and returns once the engine has taken it.
    fn launch(&self, package: &str, link: Option<&str>) -> Result<()>;
    fn uninstall(&self, package: &str, keep_data: bool) -> Result<()>;
    fn installed(&self) -> Result<Vec<Installed>>;
    /// The same without starting anything, as far as that can be known.
    fn known(&self) -> Result<Vec<Installed>> {
        self.installed()
    }
    /// Whether the installed app calls itself a game, where that can be told
    /// now without starting anything.
    fn is_game(&self, package: &str) -> Option<bool>;
    /// The installed app's own file, for an engine that leaves it to this
    /// program to compare the signers of an update.
    fn installed_file(&self, _package: &str) -> Option<PathBuf> {
        None
    }
    /// Whether it has Teacake's fixes. None for engines that need none.
    fn fixes(&self) -> Option<bool> {
        None
    }
    fn state(&self) -> State;
    /// The menu entry to make for an installed app; none when the engine
    /// makes it.
    fn menu_entry(&self, _package: &str) -> Option<MenuEntry> {
        None
    }
}

impl EngineId {
    /// In the order they are tried.
    pub const ALL: [EngineId; 2] = [EngineId::Droidloom, EngineId::ApkStarter];

    pub fn label(self) -> &'static str {
        match self {
            EngineId::Droidloom => "Droidloom",
            EngineId::ApkStarter => "APK Starter",
        }
    }

    /// As people type it.
    pub fn name(self) -> String {
        self.to_possible_value()
            .map_or_else(String::new, |name| name.get_name().to_owned())
    }

    /// The engine, when this computer has it.
    pub fn find(self) -> Option<Box<dyn Engine>> {
        match self {
            EngineId::Droidloom => droidloom::find().map(|e| Box::new(e) as Box<dyn Engine>),
            EngineId::ApkStarter => apk_starter::find().map(|e| Box::new(e) as Box<dyn Engine>),
        }
    }

    /// Whether the computer has to restart before the engine just installed is
    /// there: image-based systems add packages to the next start.
    pub fn needs_restart(self) -> bool {
        self == EngineId::Droidloom && Path::new("/run/ostree-booted").exists()
    }

    /// `official` takes the engine as its makers publish it; `agreed` says that
    /// the person has agreed to install Droidloom or Google Play already; `start_over` lets
    /// Droidloom's Android start empty where it must.
    pub fn setup(
        self,
        official: bool,
        with: Option<Services>,
        agreed: bool,
        start_over: bool,
    ) -> Result<()> {
        match self {
            EngineId::Droidloom => droidloom_setup::setup(with, agreed, start_over),
            EngineId::ApkStarter => {
                let play = with == Some(Services::GooglePlay);
                if play && official {
                    return Err(Error::new(
                        Code::General,
                        format!(
                            "Google Play needs the engine with {}'s fixes, not the official one",
                            brand::NAME
                        ),
                    ));
                }
                if play && !agreed {
                    google_play::agrees()?;
                }
                apk_starter::setup(official, with)
            }
        }
    }
}

/// The processors whose code runs here, best first. On x86 both engines bring
/// a translator for 64-bit ARM; neither runs 32-bit code.
pub fn abis() -> &'static [&'static str] {
    match env::consts::ARCH {
        "x86_64" => &["x86_64", "arm64-v8a"],
        "aarch64" => &["arm64-v8a"],
        _ => &[],
    }
}

/// Refuses an app that has native code but none for this computer.
pub fn check_abis(file: &AppFile) -> Result<()> {
    let app = &file.app;
    if app.abis.is_empty() || abis().iter().any(|abi| app.abis.contains(*abi)) {
        return Ok(());
    }
    let has: Vec<&str> = app.abis.iter().map(String::as_str).collect();
    let only_32_bit = has
        .iter()
        .all(|abi| ["armeabi", "armeabi-v7a", "x86", "mips"].contains(abi));
    let reason = if only_32_bit {
        "it only has code for 32-bit processors".to_owned()
    } else {
        format!("it only has code for {}", has.join(", "))
    };
    Err(Error::new(
        Code::Incompatible,
        format!("{} cannot run on this computer: {reason}", app.label),
    ))
}

/// Asks in the terminal.
fn yes(question: &str) -> Result<bool> {
    print!("{question} [y/N] ");
    let mut answer = String::new();
    io::stdout()
        .flush()
        .and_then(|()| io::stdin().lock().read_line(&mut answer))
        .map_err(Error::with(Code::General, "cannot read your answer"))?;
    Ok(matches!(answer.trim(), "y" | "Y" | "yes"))
}

/// A program on `PATH`.
fn program(name: &str) -> Option<PathBuf> {
    env::split_paths(&env::var_os("PATH")?)
        .map(|dir| dir.join(name))
        .find(|path| path.is_file())
}

fn output(command: &mut Command, code: Code) -> Result<Output> {
    let name = Path::new(command.get_program()).display().to_string();
    command
        .stdin(Stdio::null())
        .output()
        .map_err(Error::with(code, format!("cannot run {name}")))
}

/// What a failed command said, shortened to its last lines.
fn said(output: &Output) -> String {
    let text = [&output.stderr[..], &output.stdout[..]]
        .map(|bytes| String::from_utf8_lossy(bytes).trim().to_owned())
        .into_iter()
        .find(|text| !text.is_empty())
        .unwrap_or_else(|| output.status.to_string());
    let lines: Vec<&str> = text.lines().collect();
    lines[lines.len().saturating_sub(4)..].join("\n")
}
