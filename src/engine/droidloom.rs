//! Droidloom: <https://github.com/denialwm/droidloom>.
//!
//! `droidloomctl` installs single APKs only. Apps in several parts, game data
//! and removal go through the ADB connection Droidloom keeps for its user.

use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    thread,
    time::{Duration, Instant},
};

use serde_json::Value;

use super::{Engine, Installed, Services, State, abis, output, program, said};
use crate::app::{AppFile, valid_package};
use crate::desktop;
use crate::error::{Code, Error, Result};
use crate::res;

/// The name `adb devices -l` shows, which outlives address changes.
const DEVICE: &str = "device:droidloom";

/// Where Droidloom's packages put what apps use of Google's services.
const SERVICES: [(Services, &str); 2] = [
    (Services::GooglePlay, "/usr/lib/droidloom/addons/gapps"),
    (Services::Microg, "/usr/lib/droidloom/addons/microg"),
];
/// Droidloom's settings. Only its first start writes them.
const SETTINGS: &str = "/etc/droidloom/cell.json";

/// What Android uses. It takes that in at its first start and keeps it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum InUse {
    /// Android never started, and will take in what is installed.
    Undecided,
    Nothing,
    Has(Services),
}

impl InUse {
    /// Whether Android must start over before it can have these services.
    pub fn blocks(self, wanted: Services) -> bool {
        ![InUse::Undecided, InUse::Has(wanted)].contains(&self)
    }
}

/// The services that are installed for Android; only one can be.
pub fn added() -> Option<Services> {
    let here = SERVICES
        .iter()
        .find(|(_, folder)| Path::new(folder).is_dir());
    here.map(|(services, _)| *services)
}

pub fn in_use() -> InUse {
    fs::read(SETTINGS).map_or(InUse::Undecided, |settings| used_by(&settings))
}

fn used_by(settings: &[u8]) -> InUse {
    let settings: Value = serde_json::from_slice(settings).unwrap_or_default();
    let used = SERVICES
        .iter()
        .find(|(_, folder)| settings["gapps_dir"] == *folder);
    used.map_or(InUse::Nothing, |(services, _)| InUse::Has(*services))
}

pub struct Droidloom {
    ctl: PathBuf,
}

pub fn find() -> Option<Droidloom> {
    program("droidloomctl").map(|ctl| Droidloom { ctl })
}

impl Droidloom {
    /// Runs `droidloomctl --json` and returns its answer, or its message as
    /// an error with `code`.
    fn ctl(&self, code: Code, configure: impl FnOnce(&mut Command)) -> Result<Value> {
        let mut command = Command::new(&self.ctl);
        command.arg("--json");
        configure(&mut command);
        let output = output(&mut command, code)?;
        let answer = answer(&output.stdout);
        match answer {
            Some(answer) if output.status.success() && answer["ok"] == true => Ok(answer),
            Some(answer) if answer["message"].is_string() => Err(Error::new(
                code,
                answer["message"].as_str().unwrap_or_default(),
            )),
            _ => Err(Error::new(code, said(&output))),
        }
    }

    /// Starts Android unless it runs. Droidloom starts itself for `install`
    /// and `launch`, but not for ADB.
    fn start(&self) -> Result<()> {
        self.ctl(Code::EngineStart, |c| {
            c.arg("start");
        })
        .map(drop)
    }

    /// Whether Android runs; asking does not start it.
    pub fn running(&self) -> bool {
        self.ctl(Code::General, |c| {
            c.arg("status");
        })
        .is_ok_and(|answer| answer["state"] == "running")
    }

    /// Watches an app that has just opened until it shows something. False also
    /// when that cannot be seen.
    pub fn stays_blank(&self, package: &str) -> bool {
        let Ok(adb) = self.adb() else { return false };
        let deadline = Instant::now() + Duration::from_secs(25);
        loop {
            // It takes Android a few seconds, and fails while the app draws.
            let screen = adb.run(Code::General, |c| {
                c.args(["exec-out", "uiautomator", "dump", "/dev/tty"]);
            });
            let shows = screen.ok().and_then(|screen| shows(&screen, package));
            if shows == Some(true) || Instant::now() >= deadline {
                return shows == Some(false);
            }
            thread::sleep(Duration::from_secs(1));
        }
    }

    pub fn close(&self, package: &str) {
        if let Ok(adb) = self.adb() {
            // If this fails, the app stays as it is.
            let _ = adb.run(Code::General, |c| {
                c.args(["shell", "am", "force-stop", package]);
            });
        }
    }

    /// Whether Android surely does not have this app.
    fn lacks(&self, package: &str) -> bool {
        self.installed()
            .is_ok_and(|apps| apps.iter().all(|app| app.package != package))
    }

    fn adb(&self) -> Result<Adb> {
        let adb = program("adb").map(Adb).ok_or_else(|| {
            Error::new(
                Code::Install,
                "this needs adb (package android-tools or adb)",
            )
        })?;
        self.start()?;
        // ADB connects a moment after Android is ready.
        let deadline = Instant::now() + Duration::from_secs(15);
        loop {
            let state = adb.run(Code::EngineStart, |c| {
                c.arg("get-state");
            });
            match state {
                Ok(_) => return Ok(adb),
                Err(error) if Instant::now() >= deadline => return Err(error),
                Err(_) => thread::sleep(Duration::from_millis(250)),
            }
        }
    }
}

/// Whether there is a word or a described picture on the screen; none when this
/// app is not in front.
fn shows(screen: &str, package: &str) -> Option<bool> {
    let any = |attribute: &str| {
        screen
            .split(attribute)
            .skip(1)
            .any(|value| !value.starts_with('"'))
    };
    screen
        .contains(&format!("package=\"{package}\""))
        .then(|| any(" text=\"") || any(" content-desc=\""))
}

fn not_installed(package: &str) -> Error {
    Error::new(
        Code::NotInstalled,
        format!("{package} is not installed in Droidloom"),
    )
}

struct Adb(PathBuf);

impl Adb {
    fn run(&self, code: Code, configure: impl FnOnce(&mut Command)) -> Result<String> {
        let mut command = Command::new(&self.0);
        command.args(["-s", DEVICE]);
        configure(&mut command);
        let output = output(&mut command, code)?;
        let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
        // `pm` failures can come with exit status 0.
        if output.status.success() && !stdout.contains("Failure [") {
            Ok(stdout)
        } else {
            Err(Error::new(code, said(&output)))
        }
    }
}

/// At its very first start, lines of Droidloom's setup come before the answer.
fn answer(stdout: &[u8]) -> Option<Value> {
    let text = String::from_utf8_lossy(stdout);
    let start = if text.starts_with('{') {
        0
    } else {
        text.find("\n{")? + 1
    };
    serde_json::from_str(&text[start..]).ok()
}

/// Android's own reasons, as `INSTALL_FAILED_NO_MATCHING_ABIS`.
fn sort_install_error(error: Error) -> Error {
    if error.message.contains("UPDATE_INCOMPATIBLE") {
        return Error {
            code: Code::OtherSigner,
            ..error
        };
    }
    let incompatible = [
        "NO_MATCHING_ABIS",
        "OLDER_SDK",
        "MISSING_SPLIT",
        "MISSING_SHARED_LIBRARY",
    ];
    if incompatible
        .iter()
        .any(|reason| error.message.contains(reason))
    {
        Error {
            code: Code::Incompatible,
            ..error
        }
    } else {
        error
    }
}

/// Droidloom reports a failure when the app's first screen closes itself at
/// once, as splash screens that hand over to another screen do.
fn first_screen_closed(error: &Error) -> bool {
    ["Task publication failed", "no attached application task"]
        .iter()
        .any(|reason| error.message.contains(reason))
}

impl Engine for Droidloom {
    fn install(&self, file: &AppFile, _launch: bool) -> Result<()> {
        let files = file.files_for(abis());
        let installed = if let [single] = files[..] {
            self.ctl(Code::Install, |c| {
                c.arg("install").arg("--").arg(single);
            })
            .map(drop)
        } else {
            self.adb()?
                .run(Code::Install, |c| {
                    c.args(["install-multiple", "-r"]).args(&files);
                })
                .map(drop)
        };
        match installed.map_err(sort_install_error) {
            // A newer version is there, from an app store or a newer file.
            Err(error) if error.message.contains("VERSION_DOWNGRADE") => {}
            other => other?,
        }
        if !file.game_data.is_empty() {
            let adb = self.adb()?;
            let folder = format!("/sdcard/Android/obb/{}", file.app.package);
            adb.run(Code::Install, |c| {
                c.args(["shell", "mkdir", "-p", &folder]);
            })?;
            for (name, path) in &file.game_data {
                adb.run(Code::Install, |c| {
                    c.arg("push").arg(path).arg(format!("{folder}/{name}"));
                })?;
            }
        }
        wait_for_menu_entry(&file.app.package);
        Ok(())
    }

    fn launch(&self, package: &str, link: Option<&str>) -> Result<()> {
        let launch = || {
            self.ctl(Code::Launch, |c| {
                c.args(["launch", "--", package]).args(link);
            })
            .map(drop)
        };
        match launch() {
            // Launching again brings the app's second screen to the front, as
            // a tap on its icon does; it fails again if the app has closed.
            Err(error) if first_screen_closed(&error) => {
                thread::sleep(Duration::from_secs(1));
                launch().map_err(|error| {
                    if first_screen_closed(&error) {
                        Error::new(Code::Launch, "the app closed right after its start")
                    } else {
                        error
                    }
                })
            }
            // It may have been removed in Android's settings or in Google Play.
            Err(_) if self.lacks(package) => Err(not_installed(package)),
            other => other,
        }
    }

    fn uninstall(&self, package: &str, keep_data: bool) -> Result<()> {
        let removed = self.adb()?.run(Code::General, |c| {
            c.arg("uninstall")
                .args(keep_data.then_some("-k"))
                .arg(package);
        });
        match removed {
            // Android calls an app that is not there an internal error.
            Err(error) if error.message.contains("DELETE_FAILED_INTERNAL_ERROR") => {
                Err(if self.lacks(package) {
                    not_installed(package)
                } else {
                    error
                })
            }
            other => other.map(drop),
        }
    }

    fn installed(&self) -> Result<Vec<Installed>> {
        self.start()?;
        let answer = self.ctl(Code::General, |c| {
            c.arg("applications");
        })?;
        let mut apps = applications(&answer);
        let known = self.known()?;
        for app in &mut apps {
            let entry = known.iter().find(|entry| entry.package == app.package);
            app.icon = entry.and_then(|entry| entry.icon.clone());
        }
        Ok(apps)
    }

    /// Droidloom keeps a menu entry for each app, and follows installations and
    /// removals with them while Android runs.
    fn known(&self) -> Result<Vec<Installed>> {
        let mut apps: Vec<Installed> = desktop::entry_texts()
            .filter_map(|text| of_entry(&text))
            .collect();
        apps.sort_by(|a, b| a.package.cmp(&b.package));
        apps.dedup_by(|a, b| a.package == b.package);
        Ok(apps)
    }

    fn is_game(&self, package: &str) -> Option<bool> {
        if !valid_package(package) || !self.running() {
            return None;
        }
        let adb = Adb(program("adb")?);
        let files = adb
            .run(Code::General, |c| {
                c.args(["shell", "pm", "path", package]);
            })
            .ok()?;
        // The base comes first, before the app's other parts.
        let base = files
            .lines()
            .find_map(|line| line.strip_prefix("package:"))
            .filter(|path| !path.contains([' ', '\'', '"', '$', ';']))?;
        // Only the manifest, as the whole app can have gigabytes.
        let mut command = Command::new(&adb.0);
        command.args([
            "-s",
            DEVICE,
            "exec-out",
            "unzip",
            "-p",
            base,
            "AndroidManifest.xml",
        ]);
        let manifest = output(&mut command, Code::General).ok()?;
        Some(res::manifest(&manifest.stdout)?.game)
    }

    /// Droidloom updates itself with the system's packages.
    fn state(&self) -> State {
        let answer = output(Command::new(&self.ctl).arg("--version"), Code::General).ok();
        State {
            // "droidloomctl 0.3.1"
            version: answer
                .filter(|answer| answer.status.success())
                .and_then(|answer| {
                    let text = String::from_utf8_lossy(&answer.stdout).into_owned();
                    text.split_whitespace().nth(1).map(str::to_owned)
                }),
            services: match in_use() {
                InUse::Has(services) => Some(services),
                InUse::Undecided => added(),
                InUse::Nothing => None,
            },
            ..State::default()
        }
    }
}

/// Droidloom writes the app's menu entry a moment after the installation. A
/// window that opens before gets another app's name and icon in GNOME, since
/// all windows come from one program, so give it that moment.
fn wait_for_menu_entry(package: &str) {
    let deadline = Instant::now() + Duration::from_secs(3);
    while !desktop::has_entry_for_window(package) && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(50));
    }
}

/// The app of a menu entry that Droidloom wrote.
fn of_entry(text: &str) -> Option<Installed> {
    let value = |key: &str| text.lines().find_map(|line| line.strip_prefix(key));
    Some(Installed {
        package: value("X-Droidloom-Package=")?.to_owned(),
        label: value("Name=")?.replace("\\\\", "\\"),
        icon: value("Icon=")
            .filter(|name| name.starts_with("droidloom-") && !name.contains('/'))
            .and_then(desktop::icon),
    })
}

/// One entry for each package; an app can have several launcher activities.
fn applications(answer: &Value) -> Vec<Installed> {
    let mut apps: Vec<Installed> = answer["applications"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|app| {
            Some(Installed {
                package: app["package"].as_str()?.to_owned(),
                label: app["name"].as_str()?.to_owned(),
                icon: None,
            })
        })
        .collect();
    apps.sort_by(|a, b| a.package.cmp(&b.package));
    apps.dedup_by(|a, b| a.package == b.package);
    apps
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_answer_after_the_first_setup() {
        let stdout = b"Droidloom is configured for Ubuntu.\n{\n  \"ok\": true\n}\n";
        assert_eq!(answer(stdout).unwrap()["ok"], true);
        assert_eq!(answer(&stdout[36..]).unwrap()["ok"], true);
        assert!(answer(b"droidloomctl 0.1.0").is_none());
    }

    #[test]
    fn reads_which_services_android_uses() {
        for (settings, expected) in [
            (
                r#"{"gapps_dir": "/usr/lib/droidloom/addons/gapps"}"#,
                InUse::Has(Services::GooglePlay),
            ),
            (
                r#"{"gapps_dir": "/usr/lib/droidloom/addons/microg"}"#,
                InUse::Has(Services::Microg),
            ),
            ("{}", InUse::Nothing),
        ] {
            assert_eq!(used_by(settings.as_bytes()), expected);
        }
    }

    #[test]
    fn tells_a_blank_window() {
        let screen = |text: &str| {
            format!(
                r#"<hierarchy rotation="0"><node index="0" text="" package="a.a" content-desc=""><node index="0" text="{text}" package="a.a" content-desc="" /></node></hierarchy>"#
            )
        };
        assert_eq!(shows(&screen(""), "a.a"), Some(false));
        assert_eq!(shows(&screen("Sign in"), "a.a"), Some(true));
        assert_eq!(shows(&screen(""), "b.b"), None);
        assert_eq!(shows("ERROR: null root node", "a.a"), None);
    }

    #[test]
    fn lists_each_package_once() {
        let answer = serde_json::json!({"applications": [
            {"name": "B", "package": "b.b", "component": "b.b/.Two"},
            {"name": "A", "package": "a.a", "component": "a.a/.Main"},
            {"name": "B", "package": "b.b", "component": "b.b/.One"},
        ]});
        let packages: Vec<_> = applications(&answer)
            .into_iter()
            .map(|a| a.package)
            .collect();
        assert_eq!(packages, ["a.a", "b.b"]);
    }
}
