//! Installs Droidloom with its own installer, which adds its signed package
//! repository and needs an administrator. In a terminal it asks first. Another
//! program asks the person itself and says so with `agreed`; the desktop then
//! asks for the password.

use std::{
    env,
    io::{self, BufRead, IsTerminal, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

use super::{
    Services,
    droidloom::{added, in_use},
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

/// What the person calls it.
fn what(with: Option<Services>) -> &'static str {
    match with {
        Some(Services::GooglePlay) => "Google Play",
        Some(Services::Microg) => "microG",
        None => "Droidloom",
    }
}

pub fn setup(with: Option<Services>, agreed: bool, start_over: bool) -> Result<()> {
    // Android's storage is the person's, so making room in it is too.
    let blocked = with.is_some_and(|services| in_use().blocks(services));
    if blocked && !start_over {
        return Err(Error::new(
            Code::NeedsNewStorage,
            format!(
                "Android is already set up on this computer without {0}, and can only get it by \
                 starting over: your Android apps and their data would no longer be there. A copy \
                 of the old data is kept. To do that, add --start-over",
                what(with)
            ),
        ));
    }
    if agreed {
        return with_password_window(with, blocked, true);
    }
    if !io::stdin().is_terminal() {
        return Err(fail(format!(
            "this asks questions first. Run it in a terminal: {} setup droidloom{}{}",
            brand::COMMAND,
            match with {
                Some(Services::GooglePlay) => " --with google-play",
                Some(Services::Microg) => " --with microg",
                None => "",
            },
            if start_over { " --start-over" } else { "" }
        )));
    }
    if !agrees(with, blocked)? {
        return Err(Error::new(
            Code::Cancelled,
            format!("{} was not installed", what(with)),
        ));
    }
    with_password_window(with, blocked, false)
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
fn with_password_window(with: Option<Services>, start_over: bool, quiet: bool) -> Result<()> {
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
        ("start_over", if start_over { "yes" } else { "" }),
        ("replaced", replaced(with)),
        ("docker_fix", DOCKER_FIX),
        ("docker_file", docker_file),
        ("data", &text(folder("XDG_DATA_HOME", ".local/share")?)),
        ("state", &text(folder("XDG_STATE_HOME", ".local/state")?)),
    ]);
    let what = what(with);
    let shown = || {
        if quiet {
            Stdio::piped()
        } else {
            Stdio::inherit()
        }
    };
    // The password window shows the command, so the last word says what it is.
    let mut child = Command::new(pkexec)
        .args(["/bin/sh", "-s", &format!("Install {what}")])
        .stdin(Stdio::piped())
        .stdout(shown())
        .stderr(shown())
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
        Some(126) => Err(Error::new(
            Code::Cancelled,
            format!("{what} was not installed, because the password was not given"),
        )),
        _ => Err(fail(format!(
            "{what} could not be installed. Its installer said: {}",
            said(&output)
        ))),
    }
}

/// The package that has to make room first: only one of the two can be there,
/// and some package managers refuse instead of asking.
fn replaced(with: Option<Services>) -> &'static str {
    match added().filter(|there| with.is_some_and(|with| with != *there)) {
        Some(Services::GooglePlay) => "droidloom-gapps",
        Some(Services::Microg) => "droidloom-microg",
        None => "",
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

/// Says what comes, and asks.
fn agrees(with: Option<Services>, start_over: bool) -> Result<bool> {
    println!(
        "This installs Droidloom, which runs real Android on this computer. It downloads more \
         than 1 GB."
    );
    match with {
        Some(Services::GooglePlay) => println!(
            "\nGoogle Play comes with it. You sign in with your Google account, and get apps as on \
             a phone. It is Google's own software under Google's terms, not open source, and it \
             connects to Google also before you sign in."
        ),
        Some(Services::Microg) => println!(
            "\nmicroG comes with it. It is a free, open-source replacement for Google's services, \
             which many apps need. It has no app store, and does not connect to Google until you \
             set it up."
        ),
        None => {}
    }
    if start_over {
        println!(
            "\nAndroid starts over: the Android apps in Droidloom and their data will no longer be \
             there. A copy of the old data is kept in /var/lib/droidloom, and takes up space until \
             you delete it."
        );
    }
    if program("pacman").is_some() {
        println!("\nYour system's own updates are installed with it, as Arch Linux needs that.");
    }
    println!("\nYou will be asked for your password. Droidloom's own installer: {INSTALLER}");
    print!("Install it now? [y/N] ");
    let mut answer = String::new();
    io::stdout()
        .flush()
        .and_then(|()| io::stdin().lock().read_line(&mut answer))
        .map_err(Error::with(Code::General, "cannot read your answer"))?;
    Ok(matches!(answer.trim(), "y" | "Y" | "yes"))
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
