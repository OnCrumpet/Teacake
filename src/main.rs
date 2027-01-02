#![forbid(unsafe_code)]

mod app;
mod brand;
mod bundle;
mod desktop;
mod engine;
mod error;
mod open;
mod res;
mod signature;
mod store;

use std::{
    cell::RefCell,
    ffi::OsString,
    path::{Path, PathBuf},
    process::ExitCode,
};

use clap::{Parser, Subcommand};
use serde_json::{Value, json};

use crate::app::{App, valid_package};
use crate::desktop::Progress;
use crate::engine::{EngineId, Installed, Services, State, google_play};
use crate::error::{Code, Error, Result};
use crate::store::Store;

/// Open Android apps with a double-click.
#[derive(Parser)]
#[command(name = brand::COMMAND, version, arg_required_else_help = true)]
struct Cli {
    /// Print one JSON object, for other programs. docs/INTERFACE.md describes it.
    #[arg(long, global = true)]
    json: bool,
    /// Show progress and errors on the desktop instead of in a terminal.
    #[arg(long, global = true, conflicts_with = "json")]
    gui: bool,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Install the app in a file if needed, then start it.
    Open {
        /// An .apk, .apks, .xapk or .apkm file.
        file: PathBuf,
        /// Use this engine, for this time.
        #[arg(long)]
        engine: Option<EngineId>,
        /// Only install.
        #[arg(long)]
        no_launch: bool,
    },
    /// Start an installed app.
    Launch {
        /// The app's package name, as org.videolan.vlc.
        package: String,
        /// A link to open in it.
        link: Option<String>,
        #[arg(long)]
        engine: Option<EngineId>,
    },
    /// List the installed apps of every engine.
    List {
        /// Don't start Droidloom for it, and list what it had last.
        #[arg(long)]
        no_start: bool,
    },
    /// Remove an app and its data.
    Uninstall {
        package: String,
        /// Keep what the app saved, for when it is installed again.
        #[arg(long)]
        keep_data: bool,
        #[arg(long)]
        engine: Option<EngineId>,
    },
    /// Show what is in an app file, without installing it.
    Info { file: PathBuf },
    /// Show the engines, and which ones this computer has.
    Engines,
    /// Install an engine.
    Setup {
        #[arg(default_value = "apk-starter")]
        engine: EngineId,
        /// The engine as its makers publish it. For APK Starter that is one
        /// without Teacake's fixes, which does not keep apps apart as well.
        #[arg(long)]
        official: bool,
        /// Add this for apps that use Google's services. Droidloom takes it in
        /// only before Android's first start; APK Starter can have microG.
        #[arg(long)]
        with: Option<Services>,
        /// The person has agreed to install Droidloom or Google Play: ask nothing
        /// but Droidloom's password, in the desktop's own window.
        #[arg(long)]
        agreed: bool,
        /// Let Droidloom's Android start over empty if it cannot take --with in
        /// otherwise. A copy of its old data is kept.
        #[arg(long)]
        start_over: bool,
    },
    /// Show whether Google Play can be used, or open an app's page in it.
    GooglePlay {
        /// The app's package name.
        package: Option<String>,
        /// The Google Play in this engine. Without it: where it is set up.
        #[arg(long)]
        engine: Option<EngineId>,
    },
    /// Make a double-click on an app file open it with this program.
    Register,
    /// Choose the engine for one app, or for all apps without --app.
    Use {
        /// An engine, or "auto" for no choice.
        #[arg(value_parser = parse_choice)]
        engine: Choice,
        /// The package name.
        #[arg(long)]
        app: Option<String>,
    },
}

#[derive(Clone, Copy)]
struct Choice(Option<EngineId>);

fn parse_choice(text: &str) -> std::result::Result<Choice, String> {
    if text == "auto" {
        return Ok(Choice(None));
    }
    <EngineId as clap::ValueEnum>::from_str(text, false).map(|id| Choice(Some(id)))
}

fn main() -> ExitCode {
    let cli = Cli::parse_from(with_open(std::env::args_os().collect()));
    match run(&cli) {
        Ok((data, text)) => {
            if cli.json {
                println!("{}", json!({"ok": true, "data": data}));
            } else if !cli.gui && !text.is_empty() {
                println!("{text}");
            }
            ExitCode::SUCCESS
        }
        Err(error) => {
            if cli.json {
                let error = json!({"code": error.code.name(), "message": error.message});
                println!("{}", json!({"ok": false, "error": error}));
            } else if cli.gui {
                desktop::error(&error.message);
            } else {
                eprintln!("{}: {error}", brand::COMMAND);
            }
            ExitCode::from(error.code.exit())
        }
    }
}

/// `teacake app.apk` means `teacake open app.apk`.
fn with_open(mut arguments: Vec<OsString>) -> Vec<OsString> {
    let is_app = |argument: &OsString| {
        let path = Path::new(argument);
        let extension = path.extension().map(|e| e.to_ascii_lowercase());
        extension.is_some_and(|e| ["apk", "apks", "xapk", "apkm"].iter().any(|app| e == *app))
            && path.is_file()
    };
    if arguments.get(1).is_some_and(is_app) {
        arguments.insert(1, "open".into());
    }
    arguments
}

/// Runs a command; its result as JSON and as text.
fn run(cli: &Cli) -> Result<(Value, String)> {
    let store = Store::from_env()?;
    match &cli.command {
        Command::Open {
            file,
            engine,
            no_launch,
        } => open(cli, &store, file, *engine, !no_launch),
        Command::Launch {
            package,
            link,
            engine,
        } => {
            check_package(package)?;
            if link
                .as_ref()
                .is_some_and(|l| l.starts_with('-') || !l.contains(':'))
            {
                return Err(Error::new(
                    Code::General,
                    "a link looks like https://example.org",
                ));
            }
            let records = store.records()?;
            let id = with_app(&store, package, *engine, |id, engine| {
                open::check_fixes(id, engine, package, &records)?;
                engine.launch(package, link.as_deref())
            })?;
            Ok((json!({"package": package, "engine": id}), String::new()))
        }
        Command::List { no_start } => {
            let mut apps = Vec::new();
            for id in EngineId::ALL {
                let Some(engine) = id.find() else { continue };
                let installed = if *no_start {
                    engine.known()?
                } else {
                    engine.installed()?
                };
                let games = games(&store, id, engine.as_ref(), &installed);
                for (app, game) in installed.into_iter().zip(games) {
                    apps.push((id, app, game));
                }
            }
            let text: Vec<String> = apps
                .iter()
                .map(|(id, app, _)| format!("{}\t{}\t{}", app.package, app.label, id.label()))
                .collect();
            let data: Vec<Value> = apps
                .iter()
                .map(|(id, app, game)| {
                    let mut data = json!(app);
                    data["engine"] = json!(id);
                    data["game"] = json!(game);
                    data
                })
                .collect();
            Ok((json!(data), text.join("\n")))
        }
        Command::Uninstall {
            package,
            keep_data,
            engine,
        } => {
            check_package(package)?;
            let _lock = store.lock()?;
            let id = with_app(&store, package, *engine, |_, engine| {
                if !keep_data {
                    return engine.uninstall(package, false);
                }
                // Without the app, only this tells whose data it is.
                if let Some(file) = engine.installed_file(package) {
                    let signers = open::signers(&file);
                    store.update_kept(|kept| {
                        kept.insert(package.clone(), signers);
                    })?;
                }
                engine.uninstall(package, true)
            })?;
            if !keep_data {
                store.update_kept(|kept| {
                    kept.remove(package);
                })?;
            }
            desktop::remove_entry(package);
            store.update(|records| {
                if records
                    .get(package)
                    .is_some_and(|record| record.engine == id)
                {
                    records.remove(package);
                }
            })?;
            Ok((
                json!({"package": package, "engine": id}),
                format!("Removed {package}"),
            ))
        }
        Command::Info { file } => {
            let file = open::read(file, &store)?;
            let runs = engine::check_abis(&file);
            let mut data = json!(file.app);
            data["compatible"] = json!(runs.is_ok());
            let mut text = describe(&file.app);
            data["signature"] = match file.signature() {
                Ok(signature) => {
                    let signers: Vec<&str> = signature.signers.iter().map(String::as_str).collect();
                    text.push_str(&format!("\nSigned by: {}", signers.join(", ")));
                    json!({"valid": true, "scheme": signature.scheme, "signers": signature.signers})
                }
                Err(error) => {
                    text.push_str(&format!("\n{error}"));
                    json!({"valid": false, "reason": error.message})
                }
            };
            if let Err(error) = runs {
                text.push_str(&format!("\n{error}"));
            }
            Ok((data, text))
        }
        Command::Engines => {
            let config = store.config()?;
            let engines = EngineId::ALL.map(|id| (id, id.find().map(|engine| engine.state())));
            let text: Vec<String> = engines
                .iter()
                .map(|(id, state)| {
                    let about = state
                        .as_ref()
                        .map_or_else(|| "not installed".to_owned(), |state| about(*id, state));
                    let chosen = if config.engine == Some(*id) {
                        ", chosen for all apps"
                    } else {
                        ""
                    };
                    format!("{}: {about}{chosen}", id.label())
                })
                .collect();
            let data = engines.map(|(id, state)| {
                let installed = state.is_some();
                let mut data = json!(state.unwrap_or_default());
                data["id"] = json!(id);
                data["label"] = json!(id.label());
                data["installed"] = json!(installed);
                data["chosen"] = json!(config.engine == Some(id));
                data
            });
            Ok((json!(data), text.join("\n")))
        }
        Command::GooglePlay { package, engine } => {
            // For a person the light engine, where adding it needs no administrator,
            // no certain desktop and no fresh Android. Programs made for 0.1.4 know
            // only Droidloom, and set it up there.
            let otherwise = if cli.json {
                EngineId::Droidloom
            } else {
                EngineId::ApkStarter
            };
            let status = google_play::status(*engine, otherwise);
            let Some(package) = package else {
                let text = match (status.problem, status.state) {
                    (Some(problem), _) => problem.reason().to_owned(),
                    (None, google_play::State::Ready) => status.state.advice().to_owned(),
                    (None, _) => format!("{}. {}", status.state.advice(), status.how()),
                };
                return Ok((json!(status), text));
            };
            check_package(package)?;
            let id = google_play::open(package, &status)?;
            Ok((json!({"package": package, "engine": id}), String::new()))
        }
        Command::Setup {
            engine,
            official,
            with,
            agreed,
            start_over,
        } => {
            engine.setup(*official, *with, *agreed, *start_over)?;
            let restart = engine.needs_restart();
            let then = if restart {
                ". Restart the computer to use it"
            } else {
                ""
            };
            let what = match with {
                Some(Services::GooglePlay) => "Google Play",
                _ => engine.label(),
            };
            Ok((
                json!({"engine": engine, "restart": restart}),
                format!("{what} is installed{then}"),
            ))
        }
        Command::Register => {
            desktop::register()?;
            Ok((
                Value::Null,
                format!("App files now open with {}", brand::NAME),
            ))
        }
        Command::Use {
            engine: Choice(choice),
            app,
        } => {
            let mut config = store.config()?;
            match app {
                None => config.engine = *choice,
                Some(package) => {
                    check_package(package)?;
                    match choice {
                        Some(id) => config.apps.insert(package.clone(), *id),
                        None => config.apps.remove(package),
                    };
                }
            }
            store.save_config(&config)?;
            Ok((json!({"engine": choice, "package": app}), String::new()))
        }
    }
}

/// Whether each of these apps is a game, where that is known.
fn games(
    store: &Store,
    id: EngineId,
    engine: &dyn engine::Engine,
    apps: &[Installed],
) -> Vec<Option<bool>> {
    if id != EngineId::Droidloom {
        return apps
            .iter()
            .map(|app| engine.is_game(&app.package))
            .collect();
    }
    let before = store.games();
    let games: Vec<Option<bool>> = apps
        .iter()
        .map(|app| {
            let known = before.get(&app.package).copied();
            known.or_else(|| engine.is_game(&app.package))
        })
        .collect();
    // Only what is there now: the next app of that name can be another one.
    let now = apps
        .iter()
        .zip(&games)
        .filter_map(|(app, game)| Some((app.package.clone(), (*game)?)))
        .collect();
    if now != before {
        store.save_games(&now);
    }
    games
}

/// An installed engine, for people.
fn about(id: EngineId, state: &State) -> String {
    let mut text = "installed".to_owned();
    if let Some(version) = &state.version {
        text.push_str(&format!(", version {version}"));
    }
    match state.fixes {
        Some(true) => text.push_str(&format!(" with {}'s fixes", brand::NAME)),
        Some(false) => text.push_str(&format!(" without {}'s fixes", brand::NAME)),
        None => {}
    }
    match state.services {
        Some(Services::GooglePlay) => text.push_str(", with Google Play"),
        Some(Services::Microg) => text.push_str(", with microG"),
        None => {}
    }
    if state.matches == Some(false) {
        text.push_str(&format!(
            ", not the build for this version. To get it, run: {} setup {}",
            brand::COMMAND,
            id.name()
        ));
    }
    text
}

fn open(
    cli: &Cli,
    store: &Store,
    path: &std::path::Path,
    asked: Option<EngineId>,
    launch: bool,
) -> Result<(Value, String)> {
    let file = open::read(path, store)?;
    let launch = launch && file.app.has_window;
    let progress = RefCell::new(None);
    let installing = |app: &App| {
        if cli.gui {
            let body = "The first start takes a little longer.";
            *progress.borrow_mut() = Some(Progress::show(&format!("Opening {}", app.label), body));
        } else if !cli.json {
            eprintln!("Installing {}...", app.label);
        }
    };
    let go = || open::open(&file, asked, launch, store, EngineId::find, installing);
    let mut opened = go();
    // A first double-click on a computer without any engine: offer the one
    // that needs no administrator, then go on.
    if cli.gui
        && asked.is_none()
        && opened
            .as_ref()
            .is_err_and(|error| error.code == Code::NoEngine)
        && EngineId::ALL.into_iter().all(|id| id.find().is_none())
    {
        let id = EngineId::ApkStarter;
        let question = format!(
            "To open Android apps, {} first needs to download one more part: {}. It is free, \
             and needs no password.\n\nInstall it now?",
            brand::NAME,
            id.label()
        );
        if !desktop::ask(&question) {
            return Err(Error::new(
                Code::NoEngine,
                "Nothing was installed, so the app cannot open. Open it again to be asked again.",
            ));
        }
        let setup = Progress::show(
            &format!("Installing {}", id.label()),
            "This can take a few minutes.",
        );
        id.setup(false, None, false, false)?;
        setup.done(&format!("{} is installed", id.label()));
        opened = go();
    }
    if let Some(progress) = progress.take() {
        match &opened {
            Ok(_) if launch => progress.close(),
            Ok(opened) => progress.done(&format!(
                "{} is installed{}",
                opened.app.label,
                add_on(&opened.app)
            )),
            Err(_) => progress.done(&format!("{} did not open", file.app.label)),
        }
    }
    let opened = opened?;
    let action = match (opened.installed, launch) {
        (true, true) => "Installed and started",
        (true, false) => "Installed",
        (false, _) => "Started",
    };
    let text = format!(
        "{action} {} with {}{}",
        opened.app.label,
        opened.engine.label(),
        add_on(&opened.app)
    );
    Ok((json!(opened), text))
}

/// Runs `action` on the engine that has the app, and names that engine.
fn with_app(
    store: &Store,
    package: &str,
    asked: Option<EngineId>,
    action: impl FnOnce(EngineId, &dyn engine::Engine) -> Result<()>,
) -> Result<EngineId> {
    let records = store.records()?;
    // Where the app is counts here; a choice decides only where a file opens.
    let there = records.get(package).map(|record| record.engine);
    let asked = asked.or(there.filter(|id| id.find().is_some()));
    let mut engines = open::candidates(package, asked, &store.config()?, &records, EngineId::find)?;
    // Several are left only when the app was not installed through here.
    let at = if engines.len() == 1 {
        0
    } else {
        let mut found = None;
        for (i, (_, engine)) in engines.iter().enumerate() {
            if engine.installed()?.iter().any(|app| app.package == package) {
                found = Some(i);
                break;
            }
        }
        found
            .ok_or_else(|| Error::new(Code::NotInstalled, format!("{package} is not installed")))?
    };
    let (id, engine) = engines.swap_remove(at);
    action(id, engine.as_ref())?;
    Ok(id)
}

fn add_on(app: &App) -> &'static str {
    if app.has_window {
        ""
    } else {
        ". It adds to other apps and has no window of its own"
    }
}

fn check_package(package: &str) -> Result<()> {
    if valid_package(package) {
        Ok(())
    } else {
        Err(Error::new(
            Code::General,
            format!("{package} is not a package name"),
        ))
    }
}

fn describe(app: &App) -> String {
    let abis: Vec<&str> = app.abis.iter().map(String::as_str).collect();
    format!(
        "{} {}\n{}\nProcessors: {}",
        app.label,
        app.version_name.as_deref().unwrap_or_default(),
        app.package,
        if abis.is_empty() {
            "any".to_owned()
        } else {
            abis.join(", ")
        }
    )
}
