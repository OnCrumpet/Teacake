//! What is remembered between runs: the engine choices (configuration) and
//! which engine has which app (state). Both are small JSON files.

use std::{
    collections::{BTreeMap, BTreeSet},
    env,
    fs::{self, File},
    path::{Path, PathBuf},
    time::UNIX_EPOCH,
};

use serde::{Deserialize, Serialize, de::DeserializeOwned};
use tempfile::TempDir;

use crate::app::AppFile;
use crate::brand;
use crate::engine::EngineId;
use crate::error::{Code, Error, Result};

/// What the user chose.
#[derive(Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct Config {
    /// The engine for every app without a choice of its own.
    pub engine: Option<EngineId>,
    pub apps: BTreeMap<String, EngineId>,
    /// Whether updates come by themselves; none when nobody chose, which is yes.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub automatic_updates: Option<bool>,
}

/// The app file last installed for a package.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct Record {
    pub engine: EngineId,
    version_code: u64,
    size: u64,
    modified_ns: u128,
    /// Whether the engine had Teacake's fixes, which keep apps apart. The app
    /// then never starts in one without them.
    #[serde(default)]
    pub fixes: bool,
}

impl Record {
    pub fn new(engine: EngineId, fixes: Option<bool>, file: &AppFile) -> Result<Self> {
        let metadata = fs::metadata(&file.source).map_err(Error::with(
            Code::BadFile,
            format!("cannot open {}", file.source.display()),
        ))?;
        let modified = metadata
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok());
        Ok(Self {
            engine,
            version_code: file.app.version_code,
            size: metadata.len(),
            modified_ns: modified.map_or(0, |t| t.as_nanos()),
            fixes: fixes == Some(true),
        })
    }
}

pub type Records = BTreeMap<String, Record>;
/// The signers of apps that were removed while their data was kept.
pub type Kept = BTreeMap<String, BTreeSet<String>>;

pub struct Store {
    config: PathBuf,
    state: PathBuf,
    kept: PathBuf,
    /// The list of updates that was fetched last (`updates.rs`).
    pub list: PathBuf,
    /// Its time is when to look for updates again.
    pub next_update: PathBuf,
    /// There once the person was told that updates come by themselves.
    told: PathBuf,
    /// The engine that was installed from here.
    engine: PathBuf,
    /// Where bundles are unpacked.
    pub scratch: PathBuf,
}

impl Config {
    pub fn updates(&self) -> bool {
        self.automatic_updates.unwrap_or(true)
    }
}

impl Store {
    pub fn from_env() -> Result<Self> {
        let folder = |variable: &str, fallback: &str| {
            let absolute = |name| {
                env::var_os(name)
                    .map(PathBuf::from)
                    .filter(|p| p.is_absolute())
            };
            absolute(variable)
                .or_else(|| absolute("HOME").map(|home| home.join(fallback)))
                .map(|folder| folder.join(brand::COMMAND))
                .ok_or_else(|| Error::new(Code::General, "HOME is not set"))
        };
        Ok(Self {
            config: folder("XDG_CONFIG_HOME", ".config")?.join("config.json"),
            state: folder("XDG_STATE_HOME", ".local/state")?.join("apps.json"),
            kept: folder("XDG_STATE_HOME", ".local/state")?.join("kept-data.json"),
            list: folder("XDG_STATE_HOME", ".local/state")?.join("list.signed"),
            next_update: folder("XDG_STATE_HOME", ".local/state")?.join("next-update"),
            told: folder("XDG_STATE_HOME", ".local/state")?.join("told-about-updates"),
            engine: folder("XDG_STATE_HOME", ".local/state")?.join("engine.json"),
            scratch: folder("XDG_CACHE_HOME", ".cache")?,
        })
    }

    pub fn config(&self) -> Result<Config> {
        load(&self.config)
    }

    pub fn save_config(&self, config: &Config) -> Result<()> {
        save(&self.config, config)
    }

    pub fn records(&self) -> Result<Records> {
        load(&self.state)
    }

    /// Held while an app is installed or removed, so that two double-clicks
    /// do not install twice or lose each other's record.
    pub fn lock(&self) -> Result<File> {
        let path = self.state.with_extension("lock");
        let file = self.open_state(&path)?;
        file.lock().map_err(Error::with(
            Code::General,
            format!("cannot lock {}", path.display()),
        ))?;
        Ok(file)
    }

    /// Opens a file that has no content, only a lock and a time.
    pub fn open_state(&self, path: &Path) -> Result<File> {
        create_folder(path)?;
        File::options()
            .create(true)
            .append(true)
            .open(path)
            .map_err(Error::with(
                Code::General,
                format!("cannot open {}", path.display()),
            ))
    }

    /// A folder for big files, on the disk, that goes away with its value.
    pub fn scratch_folder(&self, prefix: &str) -> Result<TempDir> {
        let failed = || {
            Error::with(
                Code::General,
                format!("cannot use {}", self.scratch.display()),
            )
        };
        fs::create_dir_all(&self.scratch).map_err(failed())?;
        tempfile::Builder::new()
            .prefix(prefix)
            .tempdir_in(&self.scratch)
            .map_err(failed())
    }

    pub fn save_list(&self, list: &[u8]) -> Result<()> {
        write(&self.list, list)
    }

    /// Whether the person knows that updates come by themselves.
    pub fn told(&self) -> bool {
        self.told.exists()
    }

    pub fn save_told(&self) -> Result<()> {
        write(&self.told, b"")
    }

    /// The commit of the engine that `setup` or an update installed. One that
    /// somebody built and installed without Teacake is not theirs to replace.
    pub fn engine(&self) -> Option<String> {
        load(&self.engine).ok().flatten()
    }

    pub fn save_engine(&self, commit: Option<&str>) -> Result<()> {
        save(&self.engine, &commit)
    }

    /// Changes the records; call it with the lock held.
    pub fn update(&self, change: impl FnOnce(&mut Records)) -> Result<()> {
        let mut records = self.records()?;
        change(&mut records);
        save(&self.state, &records)
    }

    pub fn kept(&self) -> Result<Kept> {
        load(&self.kept)
    }

    /// Changes whose data is kept; call it with the lock held.
    pub fn update_kept(&self, change: impl FnOnce(&mut Kept)) -> Result<()> {
        let mut kept = self.kept()?;
        let before = kept.clone();
        change(&mut kept);
        if kept == before {
            return Ok(());
        }
        save(&self.kept, &kept)
    }
}

fn load<T: Default + DeserializeOwned>(path: &Path) -> Result<T> {
    match fs::read(path) {
        Ok(data) => serde_json::from_slice(&data).map_err(Error::with(
            Code::General,
            format!("{} is damaged; fix or remove it", path.display()),
        )),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(T::default()),
        Err(error) => Err(Error::new(
            Code::General,
            format!("cannot read {}: {error}", path.display()),
        )),
    }
}

fn save(path: &Path, value: &impl Serialize) -> Result<()> {
    let data =
        serde_json::to_vec_pretty(value).map_err(Error::with(Code::General, "cannot save"))?;
    write(path, &data)
}

fn write(path: &Path, data: &[u8]) -> Result<()> {
    create_folder(path)?;
    let temporary = path.with_extension(format!("{}.tmp", std::process::id()));
    fs::write(&temporary, data)
        .and_then(|()| fs::rename(&temporary, path))
        .map_err(Error::with(
            Code::General,
            format!("cannot save {}", path.display()),
        ))
}

fn create_folder(file: &Path) -> Result<()> {
    let folder = file.parent().unwrap_or(file);
    fs::create_dir_all(folder).map_err(Error::with(
        Code::General,
        format!("cannot create {}", folder.display()),
    ))
}
