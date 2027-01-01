//! What reaches people between the versions of Teacake: newer builds of the
//! engine, and settings for single apps. Both are in one signed list, which
//! is the same for everybody and always fetched whole, so nobody learns which
//! apps somebody has. `docs/UPDATES.md` says how a list is made.

use std::{
    collections::BTreeMap,
    env,
    fs::{self, File},
    os::unix::process::CommandExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, SystemTime},
};

use clap::ValueEnum;
use serde::Deserialize;

use crate::brand;
use crate::desktop;
use crate::engine::{self, EngineId, Renewed};
use crate::error::{Code, Error, Result};
use crate::signature;
use crate::store::Store;

const URL: &str = "https://raw.githubusercontent.com/OnCrumpet/Teacake/updates/list.signed";
/// Who may sign a list: public keys in PEM, made as `docs/UPDATES.md` says.
/// Once a list of a later key was taken, those of the earlier ones are refused,
/// so the last key replaces one that was stolen. Without any, no list is taken.
#[cfg(not(debug_assertions))]
const KEYS: &[&str] = &[];
/// The tests have the private halves. No release is built this way.
#[cfg(debug_assertions)]
const KEYS: &[&str] = &[
    include_str!("../tests/fixtures/updates-1.pub.pem"),
    include_str!("../tests/fixtures/updates-2.pub.pem"),
];

const MAX_LIST: u64 = 4 << 20;
const HOUR: Duration = Duration::from_secs(60 * 60);
const DAY: Duration = Duration::from_secs(24 * 60 * 60);

#[derive(Debug, Default, Deserialize)]
pub struct List {
    /// Which of `KEYS` signed it.
    #[serde(skip)]
    key: usize,
    /// Goes up with every list, so that nobody can bring back an old one.
    serial: u64,
    /// The engine for each version of Teacake, by that version.
    #[serde(default)]
    engines: BTreeMap<String, Release>,
    /// By package name.
    #[serde(default)]
    apps: BTreeMap<String, AppSettings>,
}

/// A release with engines, by the processor they are for.
#[derive(Debug, Deserialize)]
struct Release {
    tag: String,
    builds: BTreeMap<String, Build>,
}

/// One build of the engine.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq)]
pub struct Build {
    #[serde(skip)]
    pub url: String,
    /// By which Flatpak knows it once it is installed.
    pub commit: String,
    /// Of the file.
    pub sha256: String,
}

/// Settings for one app. A later version may know more of them, and values
/// that this one does not: these count as not set. Nothing here may loosen
/// what keeps apps apart.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct AppSettings {
    engine: Option<String>,
    window: Option<String>,
}

impl AppSettings {
    /// The engine to try first.
    pub fn engine(&self) -> Option<EngineId> {
        EngineId::from_str(self.engine.as_deref()?, false).ok()
    }

    /// Width and height of the app's first window.
    pub fn window(&self) -> Option<(u32, u32)> {
        let (width, height) = self.window.as_deref()?.split_once('x')?;
        let side = |text: &str| text.parse().ok().filter(|n| (200..=4000).contains(n));
        Some((side(width)?, side(height)?))
    }
}

impl List {
    /// The list that was fetched last. It is checked again each time, so a
    /// damaged or changed one counts as none.
    pub fn saved(store: &Store) -> Self {
        fs::read(&store.list)
            .ok()
            .and_then(|data| Self::read(&data).ok())
            .unwrap_or_default()
    }

    /// The signature in hexadecimal, a line break, and the list that it signs.
    fn read(data: &[u8]) -> std::result::Result<Self, &'static str> {
        let end = data.iter().position(|byte| *byte == b'\n');
        let (signature, text) = data.split_at(end.ok_or("it has no signature")?);
        let text = &text[1..];
        let signature = bytes(signature).ok_or("it has no signature")?;
        let key = KEYS
            .iter()
            .position(|key| signature::signed_by(key, text, &signature))
            .ok_or("its signature is wrong")?;
        let list: Self = serde_json::from_slice(text).map_err(|_| "it cannot be read")?;
        Ok(Self { key, ..list })
    }

    pub fn app(&self, package: &str) -> AppSettings {
        self.apps.get(package).cloned().unwrap_or_default()
    }

    /// The engine that it has for this version of Teacake and this processor.
    pub fn engine(&self) -> Option<Build> {
        let release = self.engines.get(env!("CARGO_PKG_VERSION"))?;
        let build = release.builds.get(env::consts::ARCH)?;
        // Nothing is ever installed without a checksum.
        if build.sha256.len() != 64 {
            return None;
        }
        Some(Build {
            url: engine::bundle_url(&release.tag),
            ..build.clone()
        })
    }
}

fn bytes(hex: &[u8]) -> Option<Vec<u8>> {
    let digits = str::from_utf8(hex).ok()?;
    (!digits.is_empty() && digits.len() % 2 == 0 && digits.bytes().all(|b| b.is_ascii_hexdigit()))
        .then(|| {
            (0..digits.len())
                .step_by(2)
                .filter_map(|at| u8::from_str_radix(&digits[at..at + 2], 16).ok())
                .collect()
        })
}

/// Fetches the newest list, unless nobody can sign one yet.
pub fn fetch(store: &Store) -> Result<()> {
    if KEYS.is_empty() {
        return Ok(());
    }
    let bad = |reason: &str| {
        Error::new(
            Code::General,
            format!("the list of updates is not used: {reason}"),
        )
    };
    let folder = store.scratch_folder("list-")?;
    let file = folder.path().join("list");
    download(URL, &file).map_err(|reason| {
        Error::new(
            Code::General,
            format!("the list of updates could not be downloaded: {reason}"),
        )
    })?;
    if fs::metadata(&file).map_or(0, |file| file.len()) > MAX_LIST {
        return Err(bad("it is too large"));
    }
    let data = fs::read(&file).map_err(Error::with(Code::General, "cannot read the list"))?;
    let (new, old) = (List::read(&data).map_err(bad)?, List::saved(store));
    if (new.key, new.serial) < (old.key, old.serial) {
        return Err(bad("it is older than the one that is here"));
    }
    store.save_list(&data)
}

/// Gets a file with the system's own tools, which know its proxies.
pub fn download(url: &str, path: &Path) -> std::result::Result<(), String> {
    let mut command = if engine::program("curl").is_some() {
        let mut curl = Command::new("curl");
        curl.args(["-fsSL", "--proto", "=https", "--retry", "3"])
            .args(["--connect-timeout", "30"])
            // It gives up on a connection that stands still.
            .args(["--speed-limit", "100", "--speed-time", "60", "-o"]);
        curl
    } else {
        let mut wget = Command::new("wget");
        wget.args(["-q", "--timeout=60", "-O"]);
        wget
    };
    let output =
        engine::output(command.arg(path).arg(url), Code::General).map_err(|error| error.message)?;
    if output.status.success() {
        Ok(())
    } else {
        Err(engine::said(&output))
    }
}

/// Looks for a newer list and a newer engine now.
pub fn now(store: &Store) -> Result<Renewed> {
    let turn = Turn::wait(store)?;
    turn.next(HOUR);
    fetch(store)?;
    turn.next(DAY);
    EngineId::ApkStarter.renew()
}

/// The same for the process that `later` started: once a day at most, and only
/// where the connection costs nothing. Nobody reads its errors.
pub fn in_background(store: &Store) -> Result<Renewed> {
    let nothing = Ok(Renewed::Current);
    let config = store.config()?;
    if !config.updates() {
        return nothing;
    }
    let Some(turn) = Turn::try_now(store)? else {
        return nothing; // another one is at it
    };
    if !turn.due() {
        return nothing;
    }
    // Also when this ends early. Offline, it costs one try an hour.
    turn.next(HOUR);
    if config.automatic_updates.is_none() && !store.told() {
        // The person has that hour to turn it off before anything goes online.
        drop(turn);
        tell(store)?;
        return nothing;
    }
    if metered() {
        return nothing;
    }
    let fetched = fetch(store);
    if fetched.is_ok() {
        // Not each hour: an engine that cannot be installed is a big download.
        turn.next(DAY);
    }
    // The engine that belongs to this version does not need the list.
    let renewed = EngineId::ApkStarter.renew();
    fetched.and(renewed)
}

/// Tells people once that updates come by themselves, with a button against it.
/// Where that cannot be shown, nothing goes online until they chose.
fn tell(store: &Store) -> Result<()> {
    let body = format!(
        "{} keeps its Android engine up to date. It asks GitHub once a day at most, when you \
         open an app. GitHub does not learn which apps you have. To turn it off later: {} \
         update --automatic off",
        brand::NAME,
        brand::COMMAND
    );
    let mut told = Ok(());
    let off = desktop::offer("Automatic updates are on", &body, "Turn off", || {
        told = store.save_told();
    });
    if off {
        set(store, false)?;
    }
    told
}

pub fn set(store: &Store, automatic: bool) -> Result<()> {
    let mut config = store.config()?;
    config.automatic_updates = Some(automatic);
    store.save_config(&config)
}

/// Starts looking for updates, if that is due, in a process of its own: the app
/// that was just opened comes first.
pub fn later(store: &Store) {
    if store.config().map_or(true, |config| !config.updates())
        || !Turn::try_now(store).is_ok_and(|turn| turn.is_some_and(|turn| turn.due()))
    {
        return;
    }
    let Ok(program) = env::current_exe() else {
        return;
    };
    let _ = Command::new("nice")
        .args(["-n", "19"])
        .arg(program)
        .args(["update", "--after", "30"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .process_group(0)
        .spawn();
}

/// A file that is locked while somebody looks for updates or installs an engine.
/// Its time is when to look again.
pub struct Turn(File);

impl Turn {
    fn open(store: &Store) -> Result<(File, PathBuf)> {
        let path = store.next_update.clone();
        let new = !path.exists();
        let file = store.open_state(&path)?;
        if new {
            let _ = file.set_modified(SystemTime::UNIX_EPOCH);
        }
        Ok((file, path))
    }

    pub fn wait(store: &Store) -> Result<Self> {
        let (file, path) = Self::open(store)?;
        file.lock().map_err(Error::with(
            Code::General,
            format!("cannot lock {}", path.display()),
        ))?;
        Ok(Self(file))
    }

    fn try_now(store: &Store) -> Result<Option<Self>> {
        let (file, _) = Self::open(store)?;
        Ok(file.try_lock().is_ok().then_some(Self(file)))
    }

    fn due(&self) -> bool {
        let time = self.0.metadata().and_then(|file| file.modified());
        let now = SystemTime::now();
        // Further away than it is ever set: the clock was wrong.
        time.map_or(true, |time| time <= now || time > now + DAY + HOUR)
    }

    fn next(&self, wait: Duration) {
        let _ = self.0.set_modified(SystemTime::now() + wait);
    }
}

/// Whether the connection is paid by use, as on a phone's: NetworkManager knows
/// or guesses it.
fn metered() -> bool {
    let name = "org.freedesktop.NetworkManager";
    let answer = Command::new("gdbus")
        .args(["call", "--system", "--timeout", "5", "--dest", name])
        .args(["--object-path", "/org/freedesktop/NetworkManager"])
        .args(["--method", "org.freedesktop.DBus.Properties.Get"])
        .args([name, "Metered"])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output();
    answer.is_ok_and(|answer| {
        let text = String::from_utf8_lossy(&answer.stdout).into_owned();
        // "(<uint32 1>,)": yes; 3: probably
        ["uint32 1>", "uint32 3>"]
            .iter()
            .any(|yes| text.contains(yes))
    })
}

/// What turning updates on or off says to people.
pub fn about(automatic: bool) -> String {
    if !automatic {
        format!(
            "Automatic updates are off. {name} goes online only when you run \"{command} setup\" or \
             \"{command} update\", and for a missing NVIDIA driver part",
            name = brand::NAME,
            command = brand::COMMAND
        )
    } else {
        format!(
            "Automatic updates are on. After you open an app, {} looks on GitHub for a newer \
             engine and newer app settings, once a day at most. To turn that off, run: {} \
             update --automatic off",
            brand::NAME,
            brand::COMMAND
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unknown_app_settings_count_as_not_set() {
        let read = |text: &str| serde_json::from_str::<AppSettings>(text).unwrap();
        let known = read(r#"{"engine": "droidloom", "window": "420x900", "new": [1]}"#);
        assert_eq!(known.engine(), Some(EngineId::Droidloom));
        assert_eq!(known.window(), Some((420, 900)));
        for window in ["", "x", "420", "420x", "1x900", "420x99999", "420x900x1"] {
            let unknown = read(&format!(r#"{{"engine": "later", "window": "{window}"}}"#));
            assert_eq!(unknown.engine(), None);
            assert_eq!(unknown.window(), None, "{window}");
        }
    }

    /// A mistake there would count as not set, without a word.
    #[test]
    fn the_settings_to_be_published_are_understood() {
        let text = include_str!("../updates/apps.json");
        let apps: BTreeMap<String, BTreeMap<String, String>> = serde_json::from_str(text).unwrap();
        for (package, settings) in apps {
            assert!(crate::app::valid_package(&package), "{package}");
            let read = AppSettings {
                engine: settings.get("engine").cloned(),
                window: settings.get("window").cloned(),
            };
            let understood =
                usize::from(read.engine().is_some()) + usize::from(read.window().is_some());
            assert_eq!(understood, settings.len(), "{package}");
        }
    }

    #[test]
    fn a_list_without_a_good_signature_is_refused() {
        for data in ["", "{}", "\n{}", "zz\n{}", "abc\n{}", "abcd\n{}"] {
            assert!(List::read(data.as_bytes()).is_err(), "{data}");
        }
    }
}
