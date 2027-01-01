//! Installs Droidloom with its own installer, which adds its signed package
//! repository and needs an administrator. In a terminal it asks first. Another
//! program asks the person itself and says so with `agreed`; the desktop then
//! asks for the password.

use std::{
    env, fs,
    io::{self, BufRead, IsTerminal, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

use super::{
    Services,
    droidloom::{InUse, in_use},
    output, program, said,
};
use crate::brand;
use crate::error::{Code, Error, Result};

const INSTALLER: &str = "https://denialwm.github.io/droidloom/install.sh";

/// Settings for Droidloom's system service that keep Android online next to
/// Docker. Teacake's packages bring the file; `setup` adds it for the others.
/// The same name in both places, so systemd reads only one of them.
const DOCKER_FIX: &str = include_str!("../../data/droidloom-docker.conf");
const DOCKER_FIX_PACKAGED: &str =
    "/usr/lib/systemd/system/droidloomd.service.d/10-teacake-docker.conf";
const DOCKER_FIX_ADDED: &str = "/etc/systemd/system/droidloomd.service.d/10-teacake-docker.conf";

const AS_ROOT: &str = include_str!("../../data/droidloom-setup.sh");

pub fn setup(with: Option<Services>, agreed: bool) -> Result<()> {
    // Android's storage is the person's, so making room in it is too.
    if let Some(services) = with
        && ![InUse::Undecided, InUse::Has(services)].contains(&in_use())
    {
        return Err(Error::new(
            Code::NeedsNewStorage,
            "Android has already started without that, and cannot take it in any more. \
             \"droidloomctl reset-data\" makes room: Android then starts empty, and its apps \
             and their data stay in a renamed folder beside it",
        ));
    }
    if agreed {
        return with_password_window(with);
    }
    if !io::stdin().is_terminal() {
        return Err(fail(format!(
            "installing Droidloom needs an administrator. Run this in a terminal: {} setup droidloom{}",
            brand::COMMAND,
            match with {
                Some(Services::GooglePlay) => " --with google-play",
                Some(Services::Microg) => " --with microg",
                None => "",
            }
        )));
    }
    in_terminal(with)
}

fn fail(message: String) -> Error {
    Error::new(Code::NoEngine, message)
}

/// What Droidloom's installer calls it.
fn option(with: Option<Services>) -> Option<&'static str> {
    with.map(|services| match services {
        Services::GooglePlay => "--gapps",
        Services::Microg => "--microg",
    })
}

fn installer() -> Result<String> {
    let mut download = Command::new("curl");
    download.args(["-fsSL", "--proto", "=https", INSTALLER]);
    let output = output(&mut download, Code::NoEngine)?;
    if output.status.success() {
        String::from_utf8(output.stdout)
            .map_err(Error::with(Code::NoEngine, "the installer is not text"))
    } else {
        Err(fail(format!(
            "cannot download {INSTALLER}: {}",
            said(&output)
        )))
    }
}

/// The installer goes to the administrator's shell directly, never through a
/// file that another program of this user could change in between.
fn with_password_window(with: Option<Services>) -> Result<()> {
    let pkexec = program("pkexec").ok_or_else(|| {
        fail("this needs pkexec, which asks for the password (package polkit)".to_owned())
    })?;
    let docker_file = if Path::new(DOCKER_FIX_PACKAGED).exists() {
        ""
    } else {
        DOCKER_FIX_ADDED
    };
    let text = |path: PathBuf| path.to_string_lossy().into_owned();
    let script = script(&[
        ("installer", &installer()?),
        ("option", option(with).unwrap_or_default()),
        ("answer", answer_to_all()),
        ("docker_fix", DOCKER_FIX),
        ("docker_file", docker_file),
        ("data", &text(folder("XDG_DATA_HOME", ".local/share")?)),
        ("state", &text(folder("XDG_STATE_HOME", ".local/state")?)),
    ]);
    let what = match with {
        Some(Services::GooglePlay) => "Droidloom and Google Play",
        Some(Services::Microg) => "Droidloom and microG",
        None => "Droidloom",
    };
    // The password window shows the command, so the last word says what it is.
    let mut child = Command::new(pkexec)
        .args(["/bin/sh", "-s", &format!("Install {what}")])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(Error::with(Code::NoEngine, "cannot run pkexec"))?;
    // Without the password nobody reads it, and the exit status tells that.
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(script.as_bytes());
    }
    let output = child
        .wait_with_output()
        .map_err(Error::with(Code::NoEngine, "cannot run the installer"))?;
    match output.status.code() {
        Some(0) => Ok(()),
        Some(126) => Err(Error::new(Code::Cancelled, "Droidloom was not installed")),
        _ => Err(fail(format!(
            "Droidloom's installer failed: {}",
            said(&output)
        ))),
    }
}

/// As a function, so that the shell has read all of it before it starts.
fn script(variables: &[(&str, &str)]) -> String {
    let set: String = variables
        .iter()
        .map(|(name, value)| format!("{name}='{}'\n", value.replace('\'', r"'\''")))
        .collect();
    format!("run() {{\n{set}{AS_ROOT}}}\nrun </dev/null\n")
}

/// An empty line takes what the package manager suggests, which is to go on
/// and to remove nothing. Only DNF suggests to stop.
fn answer_to_all() -> &'static str {
    let suggests_going_on = ["pacman", "apt-get", "zypper"];
    if suggests_going_on.iter().any(|name| program(name).is_some()) {
        ""
    } else {
        "y"
    }
}

fn folder(variable: &str, default: &str) -> Result<PathBuf> {
    env::var_os(variable)
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .or_else(|| Some(env::home_dir()?.join(default)))
        .ok_or_else(|| Error::new(Code::General, "there is no home folder"))
}

fn in_terminal(with: Option<Services>) -> Result<()> {
    let folder = tempfile::tempdir().map_err(Error::with(
        Code::General,
        "cannot create a temporary folder",
    ))?;
    let script = folder.path().join("install.sh");
    fs::write(&script, installer()?)
        .map_err(Error::with(Code::General, "cannot write the installer"))?;
    println!(
        "Droidloom installs real Android: about 1 GB to download.\n\
         Its installer adds Droidloom's package repository and asks for your password.\n\
         Teacake adds a small file so that Android stays online next to Docker.\n\
         To read it first: less {}",
        script.display()
    );
    match with {
        Some(Services::GooglePlay) => println!(
            "Google Play comes with it from Droidloom's repository. It is Google's own software \
             under Google's terms, not open source, and it connects to Google also before you \
             sign in."
        ),
        Some(Services::Microg) => println!(
            "microG comes with it, an open-source stand-in for Google's services. \
             It has no app store, and connects to Google only once you have set it up and an \
             app uses it."
        ),
        None => {}
    }
    print!("Run it now? [y/N] ");
    let mut answer = String::new();
    io::stdout()
        .flush()
        .and_then(|()| io::stdin().lock().read_line(&mut answer))
        .map_err(Error::with(Code::General, "cannot read your answer"))?;
    if !matches!(answer.trim(), "y" | "Y" | "yes") {
        return Err(Error::new(Code::Cancelled, "Droidloom was not installed"));
    }
    let status = Command::new("sh")
        .arg(&script)
        .args(option(with))
        .status()
        .map_err(Error::with(Code::NoEngine, "cannot run the installer"))?;
    if !status.success() {
        return Err(fail(format!("Droidloom's installer failed ({status})")));
    }
    // Droidloom works without it, so this is no reason to fail.
    if !Path::new(DOCKER_FIX_PACKAGED).exists()
        && let Err(error) = add_docker_fix(folder.path())
    {
        eprintln!("Android may be offline while Docker runs: {error}");
    }
    Ok(())
}

fn add_docker_fix(folder: &Path) -> io::Result<()> {
    let file = folder.join("docker.conf");
    fs::write(&file, DOCKER_FIX)?;
    // As Droidloom's installer does it: sudo, unless this is root already.
    let status = Command::new("sh")
        .args([
            "-c",
            "[ \"$(id -u)\" -eq 0 ] || sudo=sudo\n\
             $sudo install -D -m 644 \"$1\" \"$2\" && $sudo systemctl daemon-reload",
            "sh",
        ])
        .arg(&file)
        .arg(DOCKER_FIX_ADDED)
        .status()?;
    if status.success() {
        Ok(())
    } else {
        Err(io::Error::other(format!("cannot add {DOCKER_FIX_ADDED}")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A rule that stop does not remove would add up with every start.
    #[test]
    fn removes_every_firewall_rule_it_adds() {
        let rules = |operation: &str| -> Vec<&str> {
            DOCKER_FIX
                .split('"')
                .filter_map(|part| part.strip_prefix(operation))
                .collect()
        };
        assert_eq!(rules("-A ").len(), 2);
        assert_eq!(rules("-A "), rules("-D "));
    }
}
