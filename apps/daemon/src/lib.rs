//! Daemon: arranca, lee ajustes, mantiene la biblioteca, pone los fondos y responde por IPC.

pub mod autostart;
pub mod awake;
pub mod copies;
pub mod display;
pub mod hours;
pub mod import;
pub mod look;
pub mod open;
pub mod playlists;
pub mod power;
pub mod session;
pub mod stats;
pub mod thumbs;
pub mod tray;
pub mod welcome;

use autostart::Autostart;
use chrono::Utc;
use display::{Display, SurfaceFactory};
use import::{Importer, Known, Shelf};
use miraishin_core::copies::VideoSaver;
use miraishin_core::fit::FitMode;
use miraishin_core::pause::PauseSettings;
use miraishin_core::playback::{self, PlaybackSettings};
use miraishin_core::rules::{self, AppRule};
use miraishin_ipc::{
    codes, events, methods, serve, AppItem, AppRuleItem, AppsList, AutostartSetParams, BindError,
    CancelParams, Endpoint, Event, ExampleParams, FolderParams, FolderSetParams, Handler,
    HandlerFuture, HelloParams, HelloResult, ImportList, ImportParams, LibraryItem, LibraryList,
    Listener, LookParams, LookResult, MarkParams, PauseInfo, PauseSetParams, PlaybackInfo,
    PlaybackParams, PlaybackSetParams, PlaylistIdParams, PlaylistNextParams, PlaylistPlayParams,
    PlaylistStopParams, RescanResult, RpcError, SettingsInfo, SettingsSetParams, ShutdownParams,
    StatusResult, SystemLook, ThumbnailResult, TrayReportResult, WallpaperClearParams,
    WallpaperModeParams, WallpaperSetParams, Watching, WindowsInfo, PROTOCOL_VERSION,
};
use miraishin_license::LicenseProvider;
use miraishin_store::library::{StoreError, WallpaperRow, MISSING_MANIFEST};
use miraishin_store::settings::{Language, LogLevel};
use miraishin_store::{paths::redact, Library, Paths, Settings, Welcome, ALL_OUTPUTS};
use playlists::Playlists;
use power::PowerState;
use serde_json::{json, Value};
use session::{LockState, SessionEvent};
use stats::Stats;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Instant;
use thumbs::{Media, Thumbs};
use tokio::sync::{broadcast, Notify};
use tray::Tray;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Métodos que entiende esta versión (se anuncian en `hello`).
pub const METHODS: &[&str] = &[
    methods::HELLO,
    methods::PING,
    methods::STATUS,
    methods::LIBRARY_LIST,
    methods::LIBRARY_RESCAN,
    methods::LIBRARY_IMPORT,
    methods::LIBRARY_LOOK,
    methods::LIBRARY_IMPORTS,
    methods::LIBRARY_CANCEL,
    methods::LIBRARY_MARK,
    methods::LIBRARY_REMOVE,
    methods::LIBRARY_THUMBNAIL,
    methods::SHUTDOWN,
    methods::OUTPUTS_LIST,
    methods::WALLPAPER_SET,
    methods::WALLPAPER_CLEAR,
    methods::WALLPAPER_MODE,
    methods::WALLPAPER_RESTORE,
    methods::PLAYBACK_PAUSE,
    methods::PLAYBACK_RESUME,
    methods::PLAYBACK_SET,
    methods::PAUSE_SET,
    methods::APPS_LIST,
    methods::SETTINGS_SET,
    methods::FOLDER_SET,
    methods::AUTOSTART_SET,
    methods::LOGS_OPEN,
    methods::SYSTEM_LOOK,
    methods::LIBRARY_EXAMPLE,
    methods::PLAYLISTS_LIST,
    methods::PLAYLISTS_CREATE,
    methods::PLAYLISTS_UPDATE,
    methods::PLAYLISTS_ADD,
    methods::PLAYLISTS_DELETE,
    methods::PLAYLISTS_PLAY,
    methods::PLAYLISTS_STOP,
    methods::PLAYLISTS_NEXT,
    methods::TRAY_REPORT,
    methods::STATS_WATCH,
];

pub struct RunConfig {
    pub paths: Paths,
    pub endpoint: Endpoint,
    /// En pruebas el registro global ya puede estar instalado: no se toca.
    pub init_logging: bool,
    pub console_logs: bool,
    /// Cómo se pone el fondo. `None` = la de este escritorio (`display::auto_surface`).
    pub surface: Option<SurfaceFactory>,
    /// Cuánto se espera al escritorio si todavía se está abriendo (al arrancar con la sesión).
    pub desktop_patience: std::time::Duration,
    /// Para pruebas: GPU, `ffmpeg` y tiempos de las copias de video. `None` = los de este
    /// equipo (`copies::no_real_gpu`, `copies::find_ffmpeg`).
    pub video_env: Option<VideoEnv>,
    /// De dónde se sabe si el equipo está con batería. `None` = la de este equipo
    /// (`power::system`, UPower en Linux).
    pub power: Option<power::PowerFactory>,
    /// De dónde se sabe si la sesión está bloqueada o el equipo se suspende. `None` = la de
    /// este equipo (`session::system`, logind en Linux).
    pub session: Option<session::SessionFactory>,
    /// El programa que saca los cuadros de los videos (`thumbs::STILL_ARG`): el daemon mismo.
    /// En las pruebas no es el proceso que corre.
    pub program: PathBuf,
    /// Dónde se anota el autoarranque (`autostart::system`; en las pruebas, una carpeta suya).
    pub autostart: autostart::Place,
    /// De dónde sale el consumo. `None` = de este equipo (`stats::system`).
    pub stats: Option<stats::ProbeFactory>,
    /// El programa del icono de la bandeja (`tray::own_program`).
    pub tray: PathBuf,
    /// La carpeta con el fondo de ejemplo (`welcome::example_dir`).
    pub example: PathBuf,
}

/// La carpeta de fondos que vale ahora: se puede cambiar con el daemon andando (fase 4.6).
#[derive(Clone)]
pub struct Folder(Arc<Mutex<PathBuf>>);

impl Folder {
    pub fn new(dir: PathBuf) -> Self {
        Self(Arc::new(Mutex::new(dir)))
    }

    pub fn get(&self) -> PathBuf {
        self.0.lock().unwrap_or_else(|p| p.into_inner()).clone()
    }

    fn set(&self, dir: PathBuf) {
        *self.0.lock().unwrap_or_else(|p| p.into_inner()) = dir;
    }
}

/// Lo que en un equipo real se detecta solo (ver `RunConfig::video_env`).
#[derive(Debug, Clone)]
pub struct VideoEnv {
    pub no_real_gpu: bool,
    pub ffmpeg: Option<std::path::PathBuf>,
    pub check_delays: Vec<std::time::Duration>,
    /// Ver `display::VideoOptions::light_grace`.
    pub light_grace: std::time::Duration,
}

#[derive(Debug)]
pub enum RunError {
    AlreadyRunning,
    Other(anyhow::Error),
}

impl From<anyhow::Error> for RunError {
    fn from(e: anyhow::Error) -> Self {
        Self::Other(e)
    }
}

pub async fn run(config: RunConfig) -> Result<(), RunError> {
    let (settings, warnings) = Settings::load(&config.paths.settings_file());
    let (_log_guard, log_level) = if config.init_logging {
        let (guard, level) = miraishin_logging::init(
            &config.paths.logs_dir(),
            "daemon",
            settings.log_level.as_str(),
            config.console_logs,
        )?;
        (Some(guard), level)
    } else {
        (None, miraishin_logging::Level::none())
    };
    tracing::info!(
        version = VERSION,
        protocol = PROTOCOL_VERSION,
        "daemon starting"
    );
    for w in &warnings {
        tracing::warn!(warning = ?w, "settings: using the default for an invalid value");
    }

    let listener = match Listener::bind(&config.endpoint).await {
        Ok(l) => l,
        Err(BindError::AlreadyRunning) => {
            tracing::error!("another daemon is already running for this user");
            return Err(RunError::AlreadyRunning);
        }
        Err(BindError::Io(e)) => return Err(anyhow::Error::from(e).context("ipc bind").into()),
    };

    let wallpapers_dir = match &settings.wallpapers_dir {
        Some(dir) => dir.clone(),
        None => {
            // Solo se crea la carpeta por defecto; una elegida por la persona no se inventa.
            let dir = config.paths.default_wallpapers_dir();
            std::fs::create_dir_all(&dir).map_err(anyhow::Error::from)?;
            dir
        }
    };

    // Sin base, es la primera vez. Se anota antes de crearla: si se corta entre las dos cosas, la
    // bienvenida sale igual la próxima.
    let first_time = !config.paths.library_db().exists();
    let settings_file = Arc::new(Mutex::new(config.paths.settings_file()));
    if first_time {
        save_settings(&settings_file, |s| s.welcome = Some(Welcome::Pending));
    }

    let (library, report) = Library::open(
        &config.paths.library_db(),
        &config.paths.backups_dir(),
        Utc::now(),
    )
    .map_err(anyhow::Error::from)?;
    if let Some(moved) = &report.damaged_moved_to {
        tracing::warn!(moved_to = %redact(moved), "library database was damaged; set aside and rebuilt");
    }
    if let Some(backup) = &report.backup {
        tracing::info!(backup = %redact(backup), "library backed up before migrating");
    }
    if report.version_before != report.version_after {
        tracing::info!(
            from = report.version_before,
            to = report.version_after,
            "library migrated"
        );
    }
    if report.newer_db {
        tracing::warn!(
            version = report.version_before,
            "library was created by a newer version"
        );
    }

    let env = config.video_env.unwrap_or_else(|| VideoEnv {
        no_real_gpu: copies::no_real_gpu(),
        ffmpeg: copies::find_ffmpeg(),
        check_delays: display::VideoOptions::DEFAULT_CHECKS.to_vec(),
        light_grace: display::VideoOptions::LIGHT_GRACE,
    });
    let seen = Seen {
        no_real_gpu: env.no_real_gpu,
        ffmpeg: env.ffmpeg.clone(),
    };
    let program = config.program.clone();
    let (events_tx, _) = broadcast::channel(64);
    let shutdown = Arc::new(Notify::new());
    let mut library = library;
    playlists::catch_up(&mut library);
    let library = Arc::new(Mutex::new(library));
    let surface = config
        .surface
        .unwrap_or_else(|| display::auto_surface(config.paths.data_dir.clone()));
    let screen = Display::start(
        (surface, config.desktop_patience),
        library.clone(),
        wallpapers_dir.clone(),
        events_tx.clone(),
        display::VideoOptions {
            copies_dir: config.paths.video_copies_dir(),
            saver: settings.video_saver,
            no_real_gpu: env.no_real_gpu,
            ffmpeg: env.ffmpeg,
            check_delays: env.check_delays,
            light_grace: env.light_grace,
        },
        (settings.pause, settings.app_rules.clone()),
        settings.playback,
    );
    let power = Arc::new(Mutex::new(PowerState::Unavailable));
    {
        let state = power.clone();
        let display = screen.clone();
        let sink: power::PowerSink = Arc::new(move |new: PowerState| {
            let mut now = state.lock().unwrap_or_else(|p| p.into_inner());
            if *now == new {
                return;
            }
            *now = new;
            tracing::info!(power = new.as_str(), "power source");
            display.set_on_battery(new == PowerState::Battery);
        });
        config.power.unwrap_or_else(power::system)(sink);
    }
    let playlists = Playlists::new(library.clone(), screen.clone(), events_tx.clone());
    let lock = Arc::new(Mutex::new(LockState::Unavailable));
    {
        let state = lock.clone();
        let display = screen.clone();
        let playlists = playlists.clone();
        let sink: session::SessionSink = Arc::new(move |event| match event {
            SessionEvent::Lock(new) => {
                let mut now = state.lock().unwrap_or_else(|p| p.into_inner());
                if *now == new {
                    return;
                }
                *now = new;
                tracing::info!(lock = new.as_str(), "session lock");
                display.set_locked(new == LockState::Locked);
            }
            SessionEvent::Sleep(asleep) => {
                tracing::info!(asleep, "system sleep");
                display.set_asleep(asleep);
                if !asleep {
                    playlists.awake();
                }
            }
        });
        config.session.unwrap_or_else(session::system)(sink);
    }
    let thumbs = Arc::new(Thumbs::start(
        config.paths.thumbnails_dir(),
        config.program.clone(),
        events_tx.clone(),
    ));
    let wallpapers_dir = Folder::new(wallpapers_dir);
    let scanner = Scanner {
        library: library.clone(),
        wallpapers_dir: wallpapers_dir.clone(),
        events: events_tx.clone(),
        display: screen.clone(),
        thumbs: thumbs.clone(),
        playlists: playlists.clone(),
    };
    let events = events_tx.clone();
    let importer = Importer::start(
        wallpapers_dir.clone(),
        config.program,
        events_tx.clone(),
        scanner.clone(),
    );
    let stats = Stats::start(
        config.stats.unwrap_or_else(|| {
            let display = screen.clone();
            stats::system(move || display.surface().0 == "plasma")
        }),
        stats::Pace::default(),
        events_tx.clone(),
    );
    let tray = Tray::new(config.tray, events_tx.clone());
    let clear_on_exit = Arc::new(AtomicBool::new(false));
    let daemon = Arc::new(Daemon {
        tray: tray.clone(),
        clear_on_exit: clear_on_exit.clone(),
        stats,
        library,
        scanner,
        importer,
        thumbs,
        video_copies_dir: config.paths.video_copies_dir(),
        display: screen.clone(),
        playlists: playlists.clone(),
        power,
        lock,
        playback: Mutex::new(settings.playback),
        pause: Mutex::new(settings.pause),
        rules: Mutex::new(settings.app_rules),
        settings_file,
        general: Mutex::new(General {
            language: settings.language,
            video_saver: settings.video_saver,
            log_level: settings.log_level,
            default_folder: settings.wallpapers_dir.is_none(),
            welcome: first_time || settings.welcome == Some(Welcome::Pending),
        }),
        video_env: seen,
        example: config.example,
        program,
        system: OnceLock::new(),
        log_level,
        autostart: Autostart::new(config.autostart, desktop_name(), settings.autostart),
        paths: config.paths,
        events,
        wallpapers_dir,
        started: Instant::now(),
        license: Box::new(miraishin_license::NotRequired),
        shutdown: shutdown.clone(),
    });
    match daemon.rescan().await {
        Ok(r) => tracing::info!(valid = r.valid, invalid = r.invalid, "library scanned"),
        Err(e) => tracing::warn!(code = %e.code, "initial scan skipped"),
    }
    // Después de leer la carpeta: ya se sabe qué fondos se pueden mostrar.
    let turns = tokio::spawn(playlists.run());

    tray.set(settings.tray);

    let stop = shutdown.clone();
    let goodbye = events_tx.clone();
    let icon = tray.clone();
    serve(listener, daemon, events_tx, async move {
        tokio::select! {
            _ = stop.notified() => tracing::info!("shutdown requested over ipc"),
            _ = termination() => tracing::info!("shutdown by signal"),
        }
        icon.stop();
        let _ = goodbye.send(Event::new(events::STOPPING, json!({})));
    })
    .await;
    // Deja salir la respuesta a `shutdown` antes de cerrar.
    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    // Espera a que el hilo del fondo suelte la superficie (bloquea: fuera del runtime).
    turns.abort();
    let clear = clear_on_exit.load(Ordering::Relaxed);
    let _ = tokio::task::spawn_blocking(move || screen.stop(clear)).await;
    tracing::info!("daemon stopped");
    Ok(())
}

async fn termination() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{signal, SignalKind};
        match signal(SignalKind::terminate()) {
            Ok(mut term) => {
                tokio::select! {
                    _ = term.recv() => {},
                    _ = tokio::signal::ctrl_c() => {},
                }
            }
            Err(_) => {
                let _ = tokio::signal::ctrl_c().await;
            }
        }
    }
    #[cfg(not(unix))]
    {
        let _ = tokio::signal::ctrl_c().await;
    }
}

/// Relee la carpeta de fondos y avisa. Lo usan el IPC y el hilo que importa.
#[derive(Clone)]
struct Scanner {
    library: Arc<Mutex<Library>>,
    wallpapers_dir: Folder,
    events: broadcast::Sender<Event>,
    display: Display,
    thumbs: Arc<Thumbs>,
    playlists: Playlists,
}

impl Scanner {
    /// Bloquea: lee el disco. `other_folder`: la carpeta es otra, así que nada de lo que se
    /// sabía de los fondos vale.
    fn scan(&self, other_folder: bool) -> Result<RescanResult, RpcError> {
        let (report, folders) = {
            let mut lib = self.library.lock().unwrap_or_else(|p| p.into_inner());
            if other_folder {
                lib.forget_index().map_err(internal)?;
            }
            let report = match lib.rescan(&self.wallpapers_dir.get(), Utc::now()) {
                Ok(r) => r,
                Err(StoreError::WallpapersDirMissing) => {
                    return Err(RpcError::new(codes::WALLPAPERS_DIR_MISSING))
                }
                Err(e) => return Err(internal(e)),
            };
            (report, lib.list().map_err(internal)?)
        };
        self.thumbs
            .retain(folders.iter().map(|r| r.folder.as_str()));
        let result = RescanResult {
            valid: report.valid as u64,
            invalid: report.invalid as u64,
            removed: report.removed as u64,
        };
        let _ = self
            .events
            .send(Event::new(events::LIBRARY_CHANGED, json!(result)));
        // Un fondo puesto pudo cambiar o desaparecer.
        self.display.apply_nowait();
        self.playlists.changed();
        Ok(result)
    }
}

impl Shelf for Scanner {
    fn known(&self) -> Vec<(Known, PathBuf)> {
        let dir = self.wallpapers_dir.get();
        let lib = self.library.lock().unwrap_or_else(|p| p.into_inner());
        let rows = lib.list().unwrap_or_else(|e| {
            tracing::warn!(error = %e, "could not read the library before an import");
            Vec::new()
        });
        rows.into_iter()
            .filter(|r| r.valid)
            .filter_map(|r| {
                let file = dir.join(&r.folder).join(r.file?);
                let folder = r.folder;
                Some((Known { id: r.id?, folder }, file))
            })
            .collect()
    }

    fn scan(&self) {
        if let Err(e) = Scanner::scan(self, false) {
            tracing::warn!(code = %e.code, "scan after an import failed");
        }
    }

    fn tag(&self, id: &str, tag: &str) {
        let mut lib = self.library.lock().unwrap_or_else(|p| p.into_inner());
        if let Err(e) = lib.add_tag(id, tag) {
            tracing::warn!(error = %e, "could not tag an imported wallpaper");
        }
    }

    fn tagged(&self) {
        let _ = self
            .events
            .send(Event::new(events::MARKS_CHANGED, json!({})));
    }
}

/// Los ajustes sin otro lugar propio (fase 4.6).
struct General {
    language: Language,
    video_saver: VideoSaver,
    log_level: LogLevel,
    default_folder: bool,
    /// Falta mostrar la bienvenida.
    welcome: bool,
}

/// Lo que se averigua una sola vez para la bienvenida. `ffmpeg` se buscó al arrancar y lo demás
/// la primera vez que se pide: lo que se instale después vale al reiniciar el daemon.
#[derive(Clone)]
struct Seen {
    no_real_gpu: bool,
    ffmpeg: Option<PathBuf>,
}

struct Daemon {
    video_env: Seen,
    example: PathBuf,
    program: PathBuf,
    system: OnceLock<SystemLook>,
    tray: Tray,
    /// «Salir»: al apagarse, quitar los fondos.
    clear_on_exit: Arc<AtomicBool>,
    stats: Stats,
    library: Arc<Mutex<Library>>,
    scanner: Scanner,
    importer: Importer,
    thumbs: Arc<Thumbs>,
    video_copies_dir: PathBuf,
    display: Display,
    playlists: Playlists,
    power: Arc<Mutex<PowerState>>,
    lock: Arc<Mutex<LockState>>,
    /// Velocidad, brillo y límite de cuadros que valen ahora (fase 3.5).
    playback: Mutex<PlaybackSettings>,
    /// Cuándo se pausa el video solo (fase 4.3).
    pause: Mutex<PauseSettings>,
    rules: Mutex<Vec<AppRule>>,
    /// Con candado: leer, cambiar y guardar el archivo va de a uno.
    settings_file: Arc<Mutex<PathBuf>>,
    general: Mutex<General>,
    log_level: miraishin_logging::Level,
    autostart: Autostart,
    paths: Paths,
    events: broadcast::Sender<Event>,
    wallpapers_dir: Folder,
    started: Instant,
    license: Box<dyn LicenseProvider>,
    shutdown: Arc<Notify>,
}

impl Daemon {
    async fn rescan(&self) -> Result<RescanResult, RpcError> {
        let scanner = self.scanner.clone();
        blocking(move || scanner.scan(false)).await
    }

    async fn import(&self, p: ImportParams) -> Result<Value, RpcError> {
        let mut files = whole_paths(p.path.into_iter().chain(p.paths))?;
        let wallpapers = self.wallpapers_dir.get();
        if !wallpapers.is_dir() {
            return Err(RpcError::new(codes::WALLPAPERS_DIR_MISSING));
        }
        for folder in whole_paths(p.folder)? {
            let found = self.look_folder(folder, p.subfolders).await?;
            let (here, below) = (found.info.here, found.info.below);
            if here.too_many || p.subfolders && below.too_many {
                return Err(RpcError::new(codes::IMPORT_TOO_MANY));
            }
            if found
                .info
                .free
                .is_some_and(|f| f < here.bytes + below.bytes)
            {
                return Err(RpcError::new(codes::NO_SPACE));
            }
            files.extend(found.here);
            files.extend(found.below);
        }
        to_value(self.importer.add(files, p.tag).map_err(RpcError::new)?)
    }

    async fn look_folder(&self, dir: PathBuf, deep: bool) -> Result<look::Look, RpcError> {
        let (scanner, wallpapers) = (self.scanner.clone(), self.wallpapers_dir.get());
        blocking(move || {
            let mut index = import::Index::default();
            for (known, file) in scanner.known() {
                if let Ok(meta) = std::fs::metadata(&file) {
                    index.add(file, meta.len(), Some(known));
                }
            }
            look::look(&dir, &wallpapers, &mut index, deep).map_err(RpcError::new)
        })
        .await
    }

    async fn look(&self, p: LookParams) -> Result<Value, RpcError> {
        let (folders, files): (Vec<_>, Vec<_>) =
            whole_paths(p.paths)?.into_iter().partition(|f| f.is_dir());
        let first = match folders.first() {
            Some(dir) => Some(self.look_folder(dir.clone(), true).await?.info),
            None => None,
        };
        let text = |list: Vec<PathBuf>| {
            let list = list.into_iter();
            list.map(|f| f.to_string_lossy().into_owned()).collect()
        };
        to_value(LookResult {
            files: text(files),
            folders: text(folders),
            first,
        })
    }

    /// Cambia si es favorito, o sus etiquetas.
    fn mark(&self, p: MarkParams) -> Result<Value, RpcError> {
        let mut lib = self.lock();
        let row = lib
            .get(&p.folder)
            .map_err(internal)?
            .ok_or_else(|| RpcError::new(codes::WALLPAPER_NOT_FOUND))?;
        let Some(id) = row.id.filter(|_| row.valid) else {
            return Err(RpcError::new(codes::WALLPAPER_INVALID));
        };
        if let Some(tags) = p.tags {
            if !lib.set_tags(&id, &tags).map_err(internal)? {
                return Err(RpcError::new(codes::OUT_OF_RANGE));
            }
        }
        if let Some(on) = p.favorite {
            lib.set_favorite(&id, on).map_err(internal)?;
        }
        let row = lib.get(&p.folder).map_err(internal)?;
        drop(lib);
        self.scanner.tagged();
        to_value(row.map(item_of))
    }

    /// Quita un fondo: suelta los monitores que lo tenían, borra su carpeta y lo que se había
    /// preparado para él. Si no se pudo borrar, todo queda como estaba.
    async fn remove(&self, p: FolderParams) -> Result<Value, RpcError> {
        // Solo carpetas que están en la biblioteca: así `folder` nunca es una ruta.
        let row = self
            .lock()
            .get(&p.folder)
            .map_err(internal)?
            .ok_or_else(|| RpcError::new(codes::WALLPAPER_NOT_FOUND))?;
        if row.issues.iter().any(|i| i == MISSING_MANIFEST) {
            return Err(RpcError::new(codes::REMOVE_NOT_A_WALLPAPER));
        }
        let before = self
            .lock()
            .unassign_folder(&p.folder, Utc::now())
            .map_err(internal)?;
        let was_used = before.iter().any(|a| a.folder.as_ref() == Some(&p.folder));
        if was_used {
            self.display.apply().await;
        }
        let (dir, folder) = (self.wallpapers_dir.get(), p.folder.clone());
        let removed = blocking(move || Ok(import::remove_folder(&dir, &folder))).await?;
        if let Err(e) = removed {
            tracing::warn!(error = %e, "could not remove a wallpaper");
            if was_used {
                self.lock()
                    .restore_assignments(&before, Utc::now())
                    .map_err(internal)?;
                self.display.apply().await;
            }
            return Err(RpcError::new(codes::REMOVE_FAILED));
        }
        let copies = copies::folder_dir(&self.video_copies_dir, &p.folder);
        let _ = std::fs::remove_dir_all(copies);
        if let Some(id) = &row.id {
            self.lock().forget_marks(id, &p.folder).map_err(internal)?;
        }
        // Donde se usaba una lista con ese fondo, pasa al siguiente.
        self.playlists.forget(&p.folder);
        tracing::info!(folder = %p.folder, "wallpaper removed");
        to_value(self.rescan().await?)
    }

    async fn thumbnail(&self, p: FolderParams) -> Result<Value, RpcError> {
        let row = self
            .lock()
            .get(&p.folder)
            .map_err(internal)?
            .ok_or_else(|| RpcError::new(codes::WALLPAPER_NOT_FOUND))?;
        let dir = self.wallpapers_dir.get().join(&p.folder);
        let bytes = row
            .file
            .as_ref()
            .and_then(|f| std::fs::metadata(dir.join(f)).ok())
            .map(|m| m.len());
        let Some(file) = row.file.filter(|_| row.valid) else {
            return to_value(ThumbnailResult {
                state: "failed".into(),
                problem: Some(codes::WALLPAPER_INVALID.into()),
                bytes,
                ..Default::default()
            });
        };
        let media = Media {
            file: dir.join(file),
            is_video: row.kind.as_deref() == Some("video"),
            preview: row.preview.map(|f| dir.join(f)),
        };
        let thumbs = self.thumbs.clone();
        let found = blocking(move || Ok(thumbs.get(&p.folder, media))).await?;
        to_value(ThumbnailResult { bytes, ..found })
    }

    fn status(&self) -> Result<StatusResult, RpcError> {
        let (valid, invalid) = self.lock().counts().map_err(internal)?;
        let wallpapers_dir = self.wallpapers_dir.get();
        Ok(StatusResult {
            version: VERSION.to_string(),
            protocol: PROTOCOL_VERSION,
            uptime_secs: self.started.elapsed().as_secs(),
            wallpapers_dir: redact(&wallpapers_dir),
            wallpapers_dir_exists: wallpapers_dir.is_dir(),
            valid: valid as u64,
            invalid: invalid as u64,
            license: self.license.kind().to_string(),
            surface: self.display.surface().0,
            surface_available: self.display.surface().1,
            desktop: desktop_name(),
            session: env_text("XDG_SESSION_TYPE"),
            power: self
                .power
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .as_str()
                .to_string(),
            lock: self
                .lock
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .as_str()
                .to_string(),
            playback: Some(self.playback_info(false)),
            pause: Some(self.pause_info(false)),
            settings: Some(self.settings_info(false)),
        })
    }

    fn playback_info(&self, not_saved: bool) -> PlaybackInfo {
        let p = *self.playback.lock().unwrap_or_else(|p| p.into_inner());
        let (supported, fps_by_copy) = self.display.playback_support();
        PlaybackInfo {
            speed: p.speed,
            brightness: p.brightness,
            fps_limit: p.fps_limit,
            fps_by_copy,
            supported,
            not_saved,
        }
    }

    /// Cambia velocidad, brillo o límite de cuadros (lo que venga), lo guarda en los ajustes
    /// y lo aplica. Un valor fuera de rango no cambia nada.
    async fn set_playback(&self, p: PlaybackSetParams) -> Result<Value, RpcError> {
        let range = || RpcError::new(codes::OUT_OF_RANGE);
        let mut new = *self.playback.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(v) = p.speed {
            new.speed = playback::check_speed(v).ok_or_else(range)?;
        }
        if let Some(v) = p.brightness {
            new.brightness = playback::check_brightness(v).ok_or_else(range)?;
        }
        if let Some(v) = p.fps_limit {
            new.fps_limit = playback::check_fps_limit(v).ok_or_else(range)?;
        }
        *self.playback.lock().unwrap_or_else(|p| p.into_inner()) = new;
        let saved = self.save_settings(|s| s.playback = new);
        self.display.set_playback(new).await;
        self.settings_changed();
        to_value(self.playback_info(!saved))
    }

    fn pause_info(&self, not_saved: bool) -> PauseInfo {
        let p = *self.pause.lock().unwrap_or_else(|p| p.into_inner());
        let rules = self.rules.lock().unwrap_or_else(|p| p.into_inner());
        let (windows, light) = self.display.window_support();
        PauseInfo {
            on_fullscreen: p.on_fullscreen,
            on_maximized: p.on_maximized,
            on_battery: p.on_battery,
            on_lock: p.on_lock,
            on_screen_off: p.on_screen_off,
            on_covering: p.on_covering,
            on_active_window: p.on_active_window,
            rules: rules.iter().map(rule_item).collect(),
            windows: Some(WindowsInfo {
                rules_problem: windows.rules.map(str::to_string),
                active: windows.active,
                covering: windows.covering,
                hidden_counts: windows.hidden_counts,
                light: light.map(str::to_string),
            }),
            not_saved,
        }
    }

    async fn open_apps(&self) -> Result<Value, RpcError> {
        let apps = self.display.open_apps().await.map_err(RpcError::new)?;
        to_value(AppsList {
            items: apps
                .into_iter()
                .map(|(app, name)| AppItem { app, name })
                .collect(),
        })
    }

    /// Cambia cuándo se pausa el video (lo que venga), lo guarda en los ajustes y lo aplica.
    async fn set_pause(&self, p: PauseSetParams) -> Result<Value, RpcError> {
        let rules = p.rules.map(good_rules).transpose()?;
        let new = {
            let mut now = self.pause.lock().unwrap_or_else(|p| p.into_inner());
            *now = PauseSettings {
                on_fullscreen: p.on_fullscreen.unwrap_or(now.on_fullscreen),
                on_maximized: p.on_maximized.unwrap_or(now.on_maximized),
                on_battery: p.on_battery.unwrap_or(now.on_battery),
                on_lock: p.on_lock.unwrap_or(now.on_lock),
                on_screen_off: p.on_screen_off.unwrap_or(now.on_screen_off),
                on_covering: p.on_covering.unwrap_or(now.on_covering),
                on_active_window: p.on_active_window.unwrap_or(now.on_active_window),
            };
            *now
        };
        let saved = self.save_settings(|s| {
            s.pause = new;
            if let Some(r) = &rules {
                s.app_rules = r.clone();
            }
        });
        if let Some(r) = rules {
            *self.rules.lock().unwrap_or_else(|p| p.into_inner()) = r.clone();
            self.display.set_app_rules(r).await;
        }
        self.display.set_pause_rules(new).await;
        self.settings_changed();
        to_value(self.pause_info(!saved))
    }

    fn general(&self) -> std::sync::MutexGuard<'_, General> {
        self.general.lock().unwrap_or_else(|p| p.into_inner())
    }

    fn settings_info(&self, not_saved: bool) -> SettingsInfo {
        let g = self.general();
        SettingsInfo {
            language: g.language.as_str().into(),
            video_saver: g.video_saver.as_str().into(),
            log_level: g.log_level.as_str().into(),
            log_level_forced: miraishin_logging::Level::forced(),
            logs_dir: redact(&self.paths.logs_dir()),
            default_folder: g.default_folder,
            autostart: self.autostart.info(),
            tray: Some(self.tray.info()),
            welcome: g.welcome,
            not_saved,
        }
    }

    /// Cambia el idioma, la copia de ahorro, el nivel del registro, el icono de la bandeja o si falta
    /// la bienvenida (lo que venga), lo guarda y lo aplica. Si algo no vale, no cambia nada.
    async fn set_settings(&self, p: SettingsSetParams) -> Result<Value, RpcError> {
        fn read<T>(v: Option<String>, parse: fn(&str) -> Option<T>) -> Result<Option<T>, RpcError> {
            v.map(|v| parse(&v).ok_or_else(|| RpcError::new(codes::OUT_OF_RANGE)))
                .transpose()
        }
        let language = read(p.language, Language::parse)?;
        let saver = read(p.video_saver, VideoSaver::parse)?;
        let level = read(p.log_level, LogLevel::parse)?;
        let (new_saver, now) = {
            let mut g = self.general();
            let before = g.video_saver;
            g.language = language.unwrap_or(g.language);
            g.video_saver = saver.unwrap_or(g.video_saver);
            g.log_level = level.unwrap_or(g.log_level);
            g.welcome = p.welcome.unwrap_or(g.welcome);
            (
                (g.video_saver != before).then_some(g.video_saver),
                (g.language, g.video_saver, g.log_level),
            )
        };
        let tray = p.tray.unwrap_or(self.tray.info().on);
        self.tray.set(tray);
        let saved = self.save_settings(|s| {
            (s.language, s.video_saver, s.log_level) = now;
            s.tray = tray;
            if let Some(pending) = p.welcome {
                s.welcome = Some(if pending {
                    Welcome::Pending
                } else {
                    Welcome::Done
                });
            }
        });
        if let Some(level) = level {
            self.log_level.set(level.as_str());
        }
        if let Some(saver) = new_saver {
            self.display.set_saver(saver).await;
        }
        self.settings_changed();
        to_value(self.settings_info(!saved))
    }

    /// Usa otra carpeta de fondos, o la de siempre. No mueve ni borra nada, y lo elegido por
    /// monitor y las listas quedan: al volver a la carpeta de antes, vuelve todo.
    async fn set_folder(&self, p: FolderSetParams) -> Result<Value, RpcError> {
        let chosen = p.path.map(PathBuf::from);
        let dir = match &chosen {
            Some(dir) => dir.clone(),
            None => {
                let dir = self.paths.default_wallpapers_dir();
                std::fs::create_dir_all(&dir).map_err(internal)?;
                dir
            }
        };
        if !dir.is_absolute() {
            return Err(RpcError::new(codes::INVALID_PARAMS));
        }
        // Un archivo de ajustes solo guarda texto: con otra ruta, al reiniciar sería otra.
        if !dir.is_dir() || dir.to_str().is_none() {
            return Err(RpcError::new(codes::FOLDER_NOT_FOUND));
        }
        if std::fs::read_dir(&dir).is_err() {
            return Err(RpcError::new(codes::FOLDER_UNREADABLE));
        }
        if self.importer.busy() {
            return Err(RpcError::new(codes::FOLDER_BUSY));
        }
        let changed = self.wallpapers_dir.get() != dir;
        self.general().default_folder = chosen.is_none();
        let saved = self.save_settings(|s| s.wallpapers_dir = chosen);
        if changed {
            tracing::info!(folder = %redact(&dir), "wallpapers folder changed");
            self.wallpapers_dir.set(dir.clone());
            self.display.set_folder(dir).await;
            let scanner = self.scanner.clone();
            blocking(move || scanner.scan(true)).await?;
        }
        self.settings_changed();
        to_value(self.settings_info(!saved))
    }

    fn set_autostart(&self, p: AutostartSetParams) -> Result<Value, RpcError> {
        let (file, events) = (self.settings_file.clone(), self.events.clone());
        self.autostart
            .set(
                p.on,
                Box::new(move |answer| {
                    if let Some(on) = answer {
                        save_settings(&file, |s| s.autostart = Some(on));
                    }
                    let _ = events.send(Event::new(events::SETTINGS_CHANGED, json!({})));
                }),
            )
            .map_err(RpcError::new)?;
        self.settings_changed();
        to_value(self.settings_info(false))
    }

    /// Qué tiene el equipo. Se averigua la primera vez que se pide.
    async fn look_system(&self) -> Result<Value, RpcError> {
        if let Some(found) = self.system.get() {
            return to_value(found);
        }
        let (seen, program, example) = (
            self.video_env.clone(),
            self.program.clone(),
            self.example.clone(),
        );
        let found = blocking(move || {
            Ok(SystemLook {
                no_real_gpu: seen.no_real_gpu,
                flatpak: std::path::Path::new("/.flatpak-info").exists(),
                mpv: welcome::has_mpv(&program),
                ffmpeg: seen.ffmpeg.is_some(),
                hevc: seen.ffmpeg.as_deref().and_then(welcome::reads_hevc),
                distro: welcome::distro().into(),
                example: welcome::has_example(&example),
            })
        })
        .await?;
        to_value(self.system.get_or_init(|| found))
    }

    /// El fondo de ejemplo, en la biblioteca. Si ya estaba, ese mismo.
    async fn add_example(&self, p: ExampleParams) -> Result<Value, RpcError> {
        let title = p.title.trim().to_string();
        if title.is_empty() || title.chars().count() > 60 || title.chars().any(char::is_control) {
            return Err(RpcError::new(codes::INVALID_PARAMS));
        }
        let (scanner, library) = (self.scanner.clone(), self.library.clone());
        let (from, wallpapers) = (self.example.clone(), self.wallpapers_dir.get());
        let item = blocking(move || {
            // De a uno: dos clics seguidos no dejan dos copias.
            static TURN: Mutex<()> = Mutex::new(());
            let _turn = TURN.lock().unwrap_or_else(|p| p.into_inner());
            let find = || -> Result<Option<WallpaperRow>, RpcError> {
                let lib = library.lock().unwrap_or_else(|p| p.into_inner());
                let rows = lib.list().map_err(internal)?;
                Ok(rows.into_iter().find(|r| {
                    let id = r.id.as_deref().unwrap_or_default();
                    r.valid && id.starts_with(welcome::EXAMPLE_ID)
                }))
            };
            if let Some(row) = find()? {
                return Ok(row);
            }
            welcome::add_example(&from, &wallpapers, &title)
                .map_err(|code| RpcError::new(&code))?;
            scanner.scan(false)?;
            find()?.ok_or_else(|| RpcError::new(codes::WALLPAPER_NOT_FOUND))
        })
        .await?;
        to_value(item_of(item))
    }

    async fn open_logs(&self) -> Result<Value, RpcError> {
        let dir = self.paths.logs_dir();
        blocking(move || {
            open::folder(&dir).map_err(|e| {
                tracing::warn!(error = %e, "could not open the logs folder");
                RpcError::new(codes::OPEN_FAILED)
            })
        })
        .await?;
        Ok(json!({}))
    }

    /// Para las otras ventanas y para quien lo cambió con `ctl`.
    fn settings_changed(&self) {
        let _ = self
            .events
            .send(Event::new(events::SETTINGS_CHANGED, json!({})));
    }

    fn save_settings(&self, change: impl FnOnce(&mut Settings)) -> bool {
        save_settings(&self.settings_file, change)
    }

    async fn set_wallpaper(&self, p: WallpaperSetParams) -> Result<Value, RpcError> {
        let mode = good_mode(p.mode.as_deref())?;
        let row = self
            .lock()
            .get(&p.folder)
            .map_err(internal)?
            .ok_or_else(|| RpcError::new(codes::WALLPAPER_NOT_FOUND))?;
        if !row.valid {
            return Err(RpcError::new(codes::WALLPAPER_INVALID));
        }
        if !matches!(row.kind.as_deref(), Some("image" | "video")) {
            return Err(RpcError::new(codes::WALLPAPER_KIND_UNSUPPORTED));
        }
        let output = self.checked_output(p.output).await?;
        self.display.look().await;
        self.lock()
            .assign(&output, &p.folder, mode.as_str(), Utc::now())
            .map_err(internal)?;
        self.display.apply().await;
        self.display.claim(&output).await;
        self.playlists.changed();
        to_value(self.display.outputs().await)
    }

    async fn clear_wallpaper(&self, p: WallpaperClearParams) -> Result<Value, RpcError> {
        let output = self.checked_output(p.output).await?;
        self.lock()
            .unassign(&output, Utc::now())
            .map_err(internal)?;
        self.display.apply().await;
        self.playlists.changed();
        to_value(self.display.outputs().await)
    }

    /// Donde pusieron otro fondo desde el escritorio, vuelve a lo que había.
    async fn restore_wallpaper(&self, p: WallpaperClearParams) -> Result<Value, RpcError> {
        let output = self.checked_output(p.output).await?;
        self.display.look().await;
        let mut found = false;
        {
            let mut lib = self.lock();
            for r in lib.released().map_err(internal)? {
                if output == ALL_OUTPUTS || r.output == output {
                    found |= lib.take_back(&r.output, Utc::now()).map_err(internal)?;
                }
            }
        }
        if !found {
            return Err(RpcError::new(codes::WALLPAPER_NOT_FOUND));
        }
        self.display.apply().await;
        self.playlists.changed();
        to_value(self.display.outputs().await)
    }

    async fn set_mode(&self, p: WallpaperModeParams) -> Result<Value, RpcError> {
        let mode = good_mode(Some(&p.mode))?;
        let output = self.checked_output(p.output).await?;
        let found = self
            .lock()
            .set_mode(&output, mode.as_str(), Utc::now())
            .map_err(internal)?;
        if !found {
            return Err(RpcError::new(codes::WALLPAPER_NOT_FOUND));
        }
        self.display.apply().await;
        to_value(self.display.outputs().await)
    }

    async fn play_playlist(&self, p: PlaylistPlayParams) -> Result<Value, RpcError> {
        let mode = good_mode(p.mode.as_deref())?;
        let output = self.checked_output(p.output).await?;
        self.display.look().await;
        self.playlists.play(p.id, &output, mode.as_str()).await?;
        self.display.claim(&output).await;
        to_value(self.display.outputs().await)
    }

    /// El fondo siguiente donde haya una lista en uso.
    async fn next_in_playlists(&self, mut p: PlaylistNextParams) -> Result<Value, RpcError> {
        if p.output.is_some() {
            p.output = Some(self.checked_output(p.output).await?);
        }
        self.display.look().await;
        self.playlists.next(p).await?;
        to_value(self.display.outputs().await)
    }

    async fn stop_playlist(&self, p: PlaylistStopParams) -> Result<Value, RpcError> {
        let output = self.checked_output(p.output).await?;
        self.playlists.stop(&output, p.id)?;
        to_value(self.display.outputs().await)
    }

    /// Pausa a mano o la quita (fase 3). Responde con los monitores, como `set`.
    async fn playback(&self, params: Value, paused: bool) -> Result<Value, RpcError> {
        let p: PlaybackParams = if params.is_null() {
            PlaybackParams::default()
        } else {
            parse(params)?
        };
        let output = match self.checked_output(p.output).await? {
            o if o == ALL_OUTPUTS => None,
            o => Some(o),
        };
        self.display.pause(output, paused).await;
        to_value(self.display.outputs().await)
    }

    /// Monitor pedido, o «todos». Si hay superficie, el monitor tiene que estar conectado;
    /// si no la hay (todavía), se guarda igual para cuando la haya.
    async fn checked_output(&self, output: Option<String>) -> Result<String, RpcError> {
        let Some(name) = output.filter(|o| o != ALL_OUTPUTS) else {
            return Ok(ALL_OUTPUTS.to_string());
        };
        if name.is_empty() || name.len() > 128 || name.chars().any(char::is_control) {
            return Err(RpcError::new(codes::INVALID_PARAMS));
        }
        if self.display.surface().1 {
            let known = self.display.outputs().await;
            if !known.items.iter().any(|o| o.name == name) {
                return Err(RpcError::new(codes::UNKNOWN_OUTPUT));
            }
        }
        Ok(name)
    }

    fn list(&self) -> Result<LibraryList, RpcError> {
        let rows = self.lock().list().map_err(internal)?;
        Ok(LibraryList {
            items: rows.into_iter().map(item_of).collect(),
        })
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Library> {
        // Un pánico en otra tarea no debe dejar la biblioteca inservible.
        self.library.lock().unwrap_or_else(|p| p.into_inner())
    }
}

/// Guarda en `settings.toml` sin tocar lo demás. Si el archivo está roto no se pisa
/// (se perdería lo que la persona escribió): vale hasta reiniciar.
fn save_settings(file: &Mutex<PathBuf>, change: impl FnOnce(&mut Settings)) -> bool {
    let file = file.lock().unwrap_or_else(|p| p.into_inner());
    let (mut settings, warnings) = Settings::load(&file);
    if warnings.contains(&miraishin_store::SettingsWarning::UnreadableFile) {
        tracing::warn!("settings file is unreadable; the change was not saved");
        return false;
    }
    change(&mut settings);
    match settings.save(&file) {
        Ok(()) => true,
        Err(e) => {
            tracing::warn!(error = %e, "could not save the settings");
            false
        }
    }
}

fn rule_item(r: &AppRule) -> AppRuleItem {
    AppRuleItem {
        app: r.app.clone(),
        name: r.name.clone(),
        when: r.when.as_str().into(),
        action: r.action.as_str().into(),
        place: r.place.as_str().into(),
        on: r.on,
    }
}

/// Las reglas que mandan, revisadas. Con una sola que no sirva no se cambia ninguna.
fn good_rules(items: Vec<AppRuleItem>) -> Result<Vec<AppRule>, RpcError> {
    let bad = || RpcError::new(codes::INVALID_PARAMS);
    if items.len() > rules::MAX_RULES {
        return Err(bad());
    }
    items
        .into_iter()
        .map(|i| {
            AppRule {
                app: i.app,
                name: i.name,
                when: rules::When::parse(&i.when)?,
                action: rules::Action::parse(&i.action)?,
                place: rules::Place::parse(&i.place)?,
                on: i.on,
            }
            .checked()
        })
        .collect::<Option<_>>()
        .ok_or_else(bad)
}

/// Corre algo que lee o escribe el disco fuera de las tareas del IPC.
fn item_of(r: WallpaperRow) -> LibraryItem {
    LibraryItem {
        folder: r.folder,
        id: r.id,
        kind: r.kind,
        title: r.title,
        valid: r.valid,
        newer_schema: r.newer_schema,
        issues: r.issues,
        favorite: r.favorite,
        tags: r.tags,
    }
}

/// Una ruta relativa a la carpeta del daemon no significa nada para quien la pide.
fn whole_paths(list: impl IntoIterator<Item = String>) -> Result<Vec<PathBuf>, RpcError> {
    let paths: Vec<PathBuf> = list.into_iter().map(PathBuf::from).collect();
    if paths.iter().all(|p| p.is_absolute()) {
        Ok(paths)
    } else {
        Err(RpcError::new(codes::INVALID_PARAMS))
    }
}

async fn blocking<T: Send + 'static>(
    f: impl FnOnce() -> Result<T, RpcError> + Send + 'static,
) -> Result<T, RpcError> {
    tokio::task::spawn_blocking(f).await.map_err(internal)?
}

/// Cómo encuadrar el fondo; sin decirlo, «rellenar».
fn good_mode(mode: Option<&str>) -> Result<FitMode, RpcError> {
    let Some(m) = mode else {
        return Ok(FitMode::default());
    };
    FitMode::parse(m).ok_or_else(|| RpcError::new(codes::INVALID_MODE))
}

/// Error interno: al log con detalle, al cliente solo el código.
fn internal(e: impl std::fmt::Display) -> RpcError {
    tracing::error!(error = %e, "internal error");
    RpcError::new(codes::INTERNAL)
}

/// Escritorio para `status`: en Linux sale de `XDG_CURRENT_DESKTOP`; en Windows no hay
/// variable, y la forma del escritorio va en el nombre de la superficie.
fn desktop_name() -> String {
    if cfg!(windows) {
        return "Windows".into();
    }
    env_text("XDG_CURRENT_DESKTOP")
}

/// Variable de entorno para mostrar: corta y sin caracteres de control.
fn env_text(key: &str) -> String {
    std::env::var(key)
        .unwrap_or_default()
        .chars()
        .filter(|c| !c.is_control())
        .take(64)
        .collect()
}

fn parse<T: serde::de::DeserializeOwned>(params: Value) -> Result<T, RpcError> {
    serde_json::from_value(params).map_err(|_| RpcError::new(codes::INVALID_PARAMS))
}

fn to_value(v: impl serde::Serialize) -> Result<Value, RpcError> {
    serde_json::to_value(v).map_err(internal)
}

impl Handler for Daemon {
    fn watch_stats(&self) -> Option<Watching> {
        Some(Box::new(self.stats.watch()))
    }

    fn handle(&self, method: String, params: Value) -> HandlerFuture<'_> {
        Box::pin(async move {
            match method.as_str() {
                methods::HELLO => {
                    let p: HelloParams = if params.is_null() {
                        HelloParams::default()
                    } else {
                        serde_json::from_value(params)
                            .map_err(|_| RpcError::new(codes::INVALID_PARAMS))?
                    };
                    tracing::debug!(client = %p.client, protocol = p.protocol, "hello");
                    to_value(HelloResult {
                        protocol: PROTOCOL_VERSION,
                        daemon_version: VERSION.to_string(),
                        methods: METHODS.iter().map(|m| m.to_string()).collect(),
                    })
                }
                methods::PING => Ok(json!("pong")),
                methods::STATUS => to_value(self.status()?),
                methods::LIBRARY_LIST => to_value(self.list()?),
                methods::LIBRARY_RESCAN => to_value(self.rescan().await?),
                methods::LIBRARY_IMPORT => self.import(parse(params)?).await,
                methods::LIBRARY_LOOK => self.look(parse(params)?).await,
                methods::LIBRARY_IMPORTS => to_value(ImportList {
                    items: self.importer.list(),
                }),
                methods::LIBRARY_CANCEL => {
                    let p: CancelParams = if params.is_null() {
                        CancelParams::default()
                    } else {
                        parse(params)?
                    };
                    self.importer.cancel(p.job);
                    Ok(json!({}))
                }
                methods::LIBRARY_MARK => self.mark(parse(params)?),
                methods::LIBRARY_REMOVE => self.remove(parse(params)?).await,
                methods::LIBRARY_THUMBNAIL => self.thumbnail(parse(params)?).await,
                methods::OUTPUTS_LIST => to_value(self.display.outputs().await),
                methods::WALLPAPER_SET => self.set_wallpaper(parse(params)?).await,
                methods::WALLPAPER_CLEAR => {
                    let p = if params.is_null() {
                        WallpaperClearParams::default()
                    } else {
                        parse(params)?
                    };
                    self.clear_wallpaper(p).await
                }
                methods::WALLPAPER_MODE => self.set_mode(parse(params)?).await,
                methods::WALLPAPER_RESTORE => {
                    let p = if params.is_null() {
                        WallpaperClearParams::default()
                    } else {
                        parse(params)?
                    };
                    self.restore_wallpaper(p).await
                }
                methods::PLAYBACK_PAUSE => self.playback(params, true).await,
                methods::PLAYBACK_RESUME => self.playback(params, false).await,
                methods::PLAYBACK_SET => self.set_playback(parse(params)?).await,
                methods::PAUSE_SET => self.set_pause(parse(params)?).await,
                methods::APPS_LIST => self.open_apps().await,
                methods::SETTINGS_SET => self.set_settings(parse(params)?).await,
                methods::FOLDER_SET => self.set_folder(parse(params)?).await,
                methods::AUTOSTART_SET => self.set_autostart(parse(params)?),
                methods::LOGS_OPEN => self.open_logs().await,
                methods::SYSTEM_LOOK => self.look_system().await,
                methods::LIBRARY_EXAMPLE => self.add_example(parse(params)?).await,
                methods::PLAYLISTS_LIST => to_value(self.playlists.list()?),
                methods::PLAYLISTS_CREATE => to_value(self.playlists.create(parse(params)?)?),
                methods::PLAYLISTS_UPDATE => to_value(self.playlists.update(parse(params)?)?),
                methods::PLAYLISTS_ADD => to_value(self.playlists.add(parse(params)?)?),
                methods::PLAYLISTS_DELETE => {
                    let p: PlaylistIdParams = parse(params)?;
                    self.playlists.delete(p.id)?;
                    to_value(self.playlists.list()?)
                }
                methods::PLAYLISTS_PLAY => self.play_playlist(parse(params)?).await,
                methods::PLAYLISTS_STOP => {
                    let p = if params.is_null() {
                        PlaylistStopParams::default()
                    } else {
                        parse(params)?
                    };
                    self.stop_playlist(p).await
                }
                methods::PLAYLISTS_NEXT => {
                    let p = if params.is_null() {
                        PlaylistNextParams::default()
                    } else {
                        parse(params)?
                    };
                    self.next_in_playlists(p).await
                }
                methods::TRAY_REPORT => to_value(TrayReportResult {
                    stay: self.tray.report(&parse(params)?),
                }),
                methods::SHUTDOWN => {
                    let p: ShutdownParams = if params.is_null() {
                        ShutdownParams::default()
                    } else {
                        parse(params)?
                    };
                    self.clear_on_exit.store(p.clear, Ordering::Relaxed);
                    self.shutdown.notify_one();
                    Ok(json!({ "stopping": true }))
                }
                _ => Err(RpcError::new(codes::UNKNOWN_METHOD)),
            }
        })
    }
}

/// Cuántos programas se abrieron: así `stats` sabe cuándo buscarlos en Windows.
pub(crate) static OPENED: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// Un programa de consola que corre por detrás. En Windows el daemon no tiene consola, y sin
/// esto cada uno abriría la suya a la vista.
pub(crate) fn quiet_command(program: &std::path::Path) -> std::process::Command {
    OPENED.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    #[allow(unused_mut)]
    let mut command = std::process::Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    command
}
