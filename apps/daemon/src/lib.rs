//! Daemon: arranca, lee ajustes, mantiene la biblioteca, pone los fondos y responde por IPC.

pub mod copies;
pub mod display;
pub mod import;
pub mod playlists;
pub mod power;
pub mod session;
pub mod thumbs;

use chrono::Utc;
use display::{Display, SurfaceFactory};
use import::Importer;
use miraishin_core::fit::FitMode;
use miraishin_core::pause::PauseSettings;
use miraishin_core::playback::{self, PlaybackSettings};
use miraishin_ipc::{
    codes, events, methods, serve, BindError, Endpoint, Event, FolderParams, Handler,
    HandlerFuture, HelloParams, HelloResult, ImportParams, LibraryItem, LibraryList, Listener,
    PauseInfo, PauseSetParams, PlaybackInfo, PlaybackParams, PlaybackSetParams, PlaylistIdParams,
    PlaylistPlayParams, PlaylistStopParams, RescanResult, RpcError, StatusResult, ThumbnailResult,
    WallpaperClearParams, WallpaperModeParams, WallpaperSetParams, PROTOCOL_VERSION,
};
use miraishin_license::LicenseProvider;
use miraishin_store::library::{StoreError, MISSING_MANIFEST};
use miraishin_store::{paths::redact, Library, Paths, Settings, ALL_OUTPUTS};
use playlists::Playlists;
use power::PowerState;
use serde_json::{json, Value};
use session::{LockState, SessionEvent};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Instant;
use thumbs::{Media, Thumbs};
use tokio::sync::{broadcast, Notify};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Métodos que entiende esta versión (se anuncian en `hello`).
pub const METHODS: &[&str] = &[
    methods::HELLO,
    methods::PING,
    methods::STATUS,
    methods::LIBRARY_LIST,
    methods::LIBRARY_RESCAN,
    methods::LIBRARY_IMPORT,
    methods::LIBRARY_REMOVE,
    methods::LIBRARY_THUMBNAIL,
    methods::SHUTDOWN,
    methods::OUTPUTS_LIST,
    methods::WALLPAPER_SET,
    methods::WALLPAPER_CLEAR,
    methods::WALLPAPER_MODE,
    methods::PLAYBACK_PAUSE,
    methods::PLAYBACK_RESUME,
    methods::PLAYBACK_SET,
    methods::PAUSE_SET,
    methods::PLAYLISTS_LIST,
    methods::PLAYLISTS_CREATE,
    methods::PLAYLISTS_UPDATE,
    methods::PLAYLISTS_ADD,
    methods::PLAYLISTS_DELETE,
    methods::PLAYLISTS_PLAY,
    methods::PLAYLISTS_STOP,
];

pub struct RunConfig {
    pub paths: Paths,
    pub endpoint: Endpoint,
    /// En pruebas el registro global ya puede estar instalado: no se toca.
    pub init_logging: bool,
    pub console_logs: bool,
    /// Cómo se pone el fondo. `None` = la de este escritorio (`display::auto_surface`).
    pub surface: Option<SurfaceFactory>,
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
}

/// Lo que en un equipo real se detecta solo (ver `RunConfig::video_env`).
#[derive(Debug, Clone)]
pub struct VideoEnv {
    pub no_real_gpu: bool,
    pub ffmpeg: Option<std::path::PathBuf>,
    pub check_delays: Vec<std::time::Duration>,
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
    let _log_guard = if config.init_logging {
        Some(miraishin_logging::init(
            &config.paths.logs_dir(),
            "daemon",
            settings.log_level.as_str(),
            config.console_logs,
        )?)
    } else {
        None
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

    let (events_tx, _) = broadcast::channel(64);
    let shutdown = Arc::new(Notify::new());
    let library = Arc::new(Mutex::new(library));
    let screen = Display::start(
        config
            .surface
            .unwrap_or_else(|| display::auto_surface(config.paths.data_dir.clone())),
        library.clone(),
        wallpapers_dir.clone(),
        events_tx.clone(),
        {
            let env = config.video_env.unwrap_or_else(|| VideoEnv {
                no_real_gpu: copies::no_real_gpu(),
                ffmpeg: copies::find_ffmpeg(),
                check_delays: display::VideoOptions::DEFAULT_CHECKS.to_vec(),
            });
            display::VideoOptions {
                copies_dir: config.paths.video_copies_dir(),
                saver: settings.video_saver,
                no_real_gpu: env.no_real_gpu,
                ffmpeg: env.ffmpeg,
                check_delays: env.check_delays,
            }
        },
        settings.pause,
        settings.playback,
    );
    let (surface_name, surface_ok) = screen.surface();
    tracing::info!(
        surface = surface_name,
        available = surface_ok,
        "wallpaper surface"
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
    let lock = Arc::new(Mutex::new(LockState::Unavailable));
    {
        let state = lock.clone();
        let display = screen.clone();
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
            }
        });
        config.session.unwrap_or_else(session::system)(sink);
    }
    let thumbs = Arc::new(Thumbs::start(
        config.paths.thumbnails_dir(),
        config.program.clone(),
        events_tx.clone(),
    ));
    let playlists = Playlists::new(library.clone(), screen.clone(), events_tx.clone());
    let scanner = Scanner {
        library: library.clone(),
        wallpapers_dir: wallpapers_dir.clone(),
        events: events_tx.clone(),
        display: screen.clone(),
        thumbs: thumbs.clone(),
        playlists: playlists.clone(),
    };
    let events = events_tx.clone();
    let importer = {
        let scanner = scanner.clone();
        Importer::start(
            wallpapers_dir.clone(),
            config.program,
            events_tx.clone(),
            move || {
                if let Err(e) = scanner.scan() {
                    tracing::warn!(code = %e.code, "scan after an import failed");
                }
            },
        )
    };
    let daemon = Arc::new(Daemon {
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
        settings_file: Mutex::new(config.paths.settings_file()),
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

    let stop = shutdown.clone();
    serve(listener, daemon, events_tx, async move {
        tokio::select! {
            _ = stop.notified() => tracing::info!("shutdown requested over ipc"),
            _ = termination() => tracing::info!("shutdown by signal"),
        }
    })
    .await;
    // Deja salir la respuesta a `shutdown` antes de cerrar.
    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    // Espera a que el hilo del fondo suelte la superficie (bloquea: fuera del runtime).
    turns.abort();
    let _ = tokio::task::spawn_blocking(move || screen.stop()).await;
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
    wallpapers_dir: PathBuf,
    events: broadcast::Sender<Event>,
    display: Display,
    thumbs: Arc<Thumbs>,
    playlists: Playlists,
}

impl Scanner {
    /// Bloquea: lee el disco.
    fn scan(&self) -> Result<RescanResult, RpcError> {
        let (report, folders) = {
            let mut lib = self.library.lock().unwrap_or_else(|p| p.into_inner());
            let report = match lib.rescan(&self.wallpapers_dir, Utc::now()) {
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

struct Daemon {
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
    /// Con candado: leer, cambiar y guardar el archivo va de a uno.
    settings_file: Mutex<PathBuf>,
    events: broadcast::Sender<Event>,
    wallpapers_dir: PathBuf,
    started: Instant,
    license: Box<dyn LicenseProvider>,
    shutdown: Arc<Notify>,
}

impl Daemon {
    async fn rescan(&self) -> Result<RescanResult, RpcError> {
        let scanner = self.scanner.clone();
        blocking(move || scanner.scan()).await
    }

    async fn import(&self, p: ImportParams) -> Result<Value, RpcError> {
        let path = PathBuf::from(p.path);
        // Relativa a la carpeta del daemon no significa nada para quien la pide.
        if !path.is_absolute() {
            return Err(RpcError::new(codes::INVALID_PARAMS));
        }
        if !self.wallpapers_dir.is_dir() {
            return Err(RpcError::new(codes::WALLPAPERS_DIR_MISSING));
        }
        to_value(self.importer.add(&path).map_err(RpcError::new)?)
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
        let (dir, folder) = (self.wallpapers_dir.clone(), p.folder.clone());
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
        let dir = self.wallpapers_dir.join(&p.folder);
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
        Ok(StatusResult {
            version: VERSION.to_string(),
            protocol: PROTOCOL_VERSION,
            uptime_secs: self.started.elapsed().as_secs(),
            wallpapers_dir: redact(&self.wallpapers_dir),
            wallpapers_dir_exists: self.wallpapers_dir.is_dir(),
            valid: valid as u64,
            invalid: invalid as u64,
            license: self.license.kind().to_string(),
            surface: self.display.surface().0.to_string(),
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
        PauseInfo {
            on_fullscreen: p.on_fullscreen,
            on_maximized: p.on_maximized,
            on_battery: p.on_battery,
            on_lock: p.on_lock,
            on_screen_off: p.on_screen_off,
            not_saved,
        }
    }

    /// Cambia cuándo se pausa el video (lo que venga), lo guarda en los ajustes y lo aplica.
    async fn set_pause(&self, p: PauseSetParams) -> Result<Value, RpcError> {
        let new = {
            let mut now = self.pause.lock().unwrap_or_else(|p| p.into_inner());
            *now = PauseSettings {
                on_fullscreen: p.on_fullscreen.unwrap_or(now.on_fullscreen),
                on_maximized: p.on_maximized.unwrap_or(now.on_maximized),
                on_battery: p.on_battery.unwrap_or(now.on_battery),
                on_lock: p.on_lock.unwrap_or(now.on_lock),
                on_screen_off: p.on_screen_off.unwrap_or(now.on_screen_off),
            };
            *now
        };
        let saved = self.save_settings(|s| s.pause = new);
        self.display.set_pause_rules(new).await;
        self.settings_changed();
        to_value(self.pause_info(!saved))
    }

    /// Para las otras ventanas y para quien lo cambió con `ctl`.
    fn settings_changed(&self) {
        let _ = self
            .events
            .send(Event::new(events::SETTINGS_CHANGED, json!({})));
    }

    /// Guarda en `settings.toml` sin tocar lo demás. Si el archivo está roto no se pisa
    /// (se perdería lo que la persona escribió): vale hasta reiniciar.
    fn save_settings(&self, change: impl FnOnce(&mut Settings)) -> bool {
        let file = self.settings_file.lock().unwrap_or_else(|p| p.into_inner());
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
        self.lock()
            .assign(&output, &p.folder, mode.as_str(), Utc::now())
            .map_err(internal)?;
        self.display.apply().await;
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
        self.playlists.play(p.id, &output, mode.as_str()).await?;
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
            items: rows
                .into_iter()
                .map(|r| LibraryItem {
                    folder: r.folder,
                    id: r.id,
                    kind: r.kind,
                    title: r.title,
                    valid: r.valid,
                    newer_schema: r.newer_schema,
                    issues: r.issues,
                })
                .collect(),
        })
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Library> {
        // Un pánico en otra tarea no debe dejar la biblioteca inservible.
        self.library.lock().unwrap_or_else(|p| p.into_inner())
    }
}

/// Corre algo que lee o escribe el disco fuera de las tareas del IPC.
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
                methods::PLAYBACK_PAUSE => self.playback(params, true).await,
                methods::PLAYBACK_RESUME => self.playback(params, false).await,
                methods::PLAYBACK_SET => self.set_playback(parse(params)?).await,
                methods::PAUSE_SET => self.set_pause(parse(params)?).await,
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
                methods::SHUTDOWN => {
                    self.shutdown.notify_one();
                    Ok(json!({ "stopping": true }))
                }
                _ => Err(RpcError::new(codes::UNKNOWN_METHOD)),
            }
        })
    }
}
