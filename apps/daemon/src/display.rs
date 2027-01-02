//! Fondos en pantalla (fase 1.5): lo elegido en la biblioteca → un cuadro por monitor.
//! Los videos (fase 2) no pasan por aquí cuadro a cuadro: se le entrega el archivo a la
//! superficie, que lo reproduce.
//!
//! Corre en su propio hilo, porque decodificar y escalar una imagen tarda (hasta ~1 s con
//! una foto grande) y no debe frenar las respuestas del IPC. Habla con el resto por canales.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use chrono::Utc;
use miraishin_core::copies::{fixable_by_copy, CopyLevel, CopyTarget, VideoInfo, VideoSaver};
use miraishin_core::fit::FitMode;
use miraishin_core::pause::{self, OutputSignals, PauseReason, PauseSettings, SystemSignals};
use miraishin_core::pause_log::PauseLog;
use miraishin_core::playback::{self, PlaybackSettings};
use miraishin_core::rules::{self, AppRule, AppWindow, Hit};
use miraishin_core::surface::Size;
use miraishin_core::surface::{
    EventSink, Frame, OutputInfo, Surface, SurfaceError, SurfaceEvent, WindowSupport,
};
use miraishin_ipc::{
    events, Event, OutputItem, OutputPauses, OutputPlace, OutputsList, PauseTotal, PausesInfo,
    ReleasedInfo,
};
use miraishin_render_image as render;
use miraishin_store::{Assignment, Library, PlaylistUse, ALL_OUTPUTS};
use serde_json::json;
use tokio::sync::{broadcast, oneshot, watch};

use crate::{awake, copies};

/// Crea la superficie. Devuelve el nombre de la forma usada (`layer_shell`, …) o el código
/// de por qué no hay. Se vuelve a llamar si el escritorio todavía no estaba listo.
pub type SurfaceFactory =
    Box<dyn FnMut(EventSink) -> Result<(Box<dyn Surface>, &'static str), String> + Send>;

/// Color de respaldo cuando lo elegido no se puede mostrar (grafito del sistema de diseño).
pub const FALLBACK: [u8; 4] = [0x1c, 0x1d, 0x21, 0xff];

/// Lo que se le puede pedir al hilo.
enum Msg {
    /// Volver a leer lo elegido y ponerlo (después de `set`, `clear` o `rescan`).
    Apply(Option<oneshot::Sender<()>>),
    Surface(SurfaceEvent),
    Outputs(oneshot::Sender<OutputsList>),
    /// Comprobar si pusieron otro fondo desde el escritorio.
    Look(oneshot::Sender<()>),
    /// La persona eligió algo para ese monitor, o para todos.
    Claim(String, oneshot::Sender<()>),
    /// Avance de una copia compatible (fase 2.9).
    CopyProgress(PathBuf, u8),
    /// Terminó una copia: `Err` con el código si falló.
    CopyDone(PathBuf, Result<(), &'static str>),
    /// Pausa a mano (`true`) o la quita, de un monitor o de todos (fase 3).
    Pause(Option<String>, bool, oneshot::Sender<()>),
    /// El equipo pasó a batería (`true`) o al cargador (fase 3.2).
    OnBattery(bool),
    /// La sesión se bloqueó (`true`) o se desbloqueó (fase 3.4).
    Locked(bool),
    /// El equipo se va a suspender (`true`) o ya despertó (fase 3.4).
    Asleep(bool),
    /// Velocidad, brillo y límite de cuadros nuevos (fase 3.5).
    Playback(PlaybackSettings, oneshot::Sender<()>),
    /// Cuándo se pausa el video solo (fase 4.3).
    PauseRules(PauseSettings, oneshot::Sender<()>),
    /// Las reglas por app (fase 4.11).
    AppRules(Vec<AppRule>, oneshot::Sender<()>),
    /// Alguien quiere ver las apps abiertas (`true`), o ya las vio.
    PickApps(bool, Option<oneshot::Sender<Result<(), &'static str>>>),
    /// Cuándo se usa la copia de ahorro (fase 4.6).
    Saver(VideoSaver, oneshot::Sender<()>),
    /// Otra carpeta de fondos (fase 4.6). Lo que se ve cambia con el próximo `Apply`.
    Folder(PathBuf, oneshot::Sender<()>),
    /// El escritorio ya está listo, o se dejó de esperar (código).
    Desktop(Result<(Box<dyn Surface>, &'static str), String>),
    /// `true`: antes de cerrar, quita los fondos (fase 4.10).
    Stop(bool),
}

/// Cómo se manejan los videos que este equipo no reproduce bien (fase 2.9).
#[derive(Debug, Clone)]
pub struct VideoOptions {
    /// `<datos>/video-copies`.
    pub copies_dir: PathBuf,
    pub saver: VideoSaver,
    /// Tarjeta gráfica virtual o ninguna (`copies::no_real_gpu`).
    pub no_real_gpu: bool,
    /// El programa `ffmpeg` (`None` = no se pueden crear copias).
    pub ffmpeg: Option<PathBuf>,
    /// Cuándo se le pregunta a la superficie si un video se ve, después de ponerlo. Lo de
    /// 22 s alcanza para `video_too_slow` (primer cuadro + dos ventanas de 5 s en KDE).
    pub check_delays: Vec<Duration>,
    /// Cuánto se espera, al dejar de valer una regla, para volver al original (fase 4.11): cada
    /// cambio vuelve a empezar el video.
    pub light_grace: Duration,
}

impl VideoOptions {
    pub const LIGHT_GRACE: Duration = Duration::from_secs(10);
    pub const DEFAULT_CHECKS: [Duration; 3] = [
        Duration::from_secs(3),
        Duration::from_secs(10),
        Duration::from_secs(22),
    ];
}

/// Manija para el resto del daemon.
#[derive(Clone)]
pub struct Display {
    tx: mpsc::Sender<Msg>,
    state: Arc<Mutex<State>>,
    /// Avisa cuando el hilo terminó y soltó la superficie (ver `stop`).
    finished: Arc<Mutex<mpsc::Receiver<()>>>,
    watched: watch::Receiver<Vec<String>>,
    /// Las ventanas abiertas, mientras alguien las necesita.
    windows: watch::Receiver<Option<Vec<AppWindow>>>,
}

/// Lo que se sabe de la superficie.
#[derive(Debug, Clone, Default)]
struct State {
    /// La forma usada, o el código de por qué no hay.
    surface: String,
    available: bool,
    /// Sabe cambiar velocidad y brillo (fase 3.5).
    playback_supported: bool,
    /// El límite de cuadros lo hace el daemon con una copia del video (KDE).
    fps_by_copy: bool,
    /// Qué sabe de las ventanas (fase 4.11).
    windows: WindowSupport,
    /// La copia liviana de las reglas (ver `WindowsInfo::light`).
    light: Option<&'static str>,
}

/// Cuánto se espera la primera lista de apps abiertas.
const APPS_TIMEOUT: Duration = Duration::from_secs(3);

/// Si al arrancar no se pudo con las reglas por algo que puede arreglarse solo (el daemon
/// anterior todavía no soltó su nombre en D-Bus), se prueba otra vez.
const RULES_RETRY: Duration = Duration::from_secs(5);

/// Cuánto se guardan las copias que ya no se quieren: el video de antes sigue en pantalla
/// hasta que el nuevo tiene su primer cuadro.
const FORGET_AFTER: Duration = Duration::from_secs(3);

/// Mientras se espera a que el escritorio termine de abrir.
const WAITING: &str = "desktop_waiting";

/// Cuánto espera `stop` a que el hilo suelte la superficie.
const STOP_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(3);

impl Display {
    /// `patience`: cuánto se espera al escritorio si todavía se está abriendo.
    pub fn start(
        (mut factory, patience): (SurfaceFactory, Duration),
        library: Arc<Mutex<Library>>,
        wallpapers_dir: PathBuf,
        events: broadcast::Sender<Event>,
        video: VideoOptions,
        (pause, rules): (PauseSettings, Vec<AppRule>),
        playback: PlaybackSettings,
    ) -> Self {
        let (tx, rx) = mpsc::channel();
        let desktop = match factory(sink(&tx)) {
            // Se espera aparte: mientras tanto, el daemon ya contesta.
            Err(code) if worth_waiting(&code) && !patience.is_zero() => {
                tracing::info!(code = %code, "waiting for the desktop");
                let tx = tx.clone();
                std::thread::spawn(move || {
                    let found = insist(patience, Duration::from_secs(1), || factory(sink(&tx)));
                    let _ = tx.send(Msg::Desktop(found));
                });
                Err(WAITING.to_string())
            }
            other => other,
        };
        tracing::info!(
            saver = video.saver.as_str(),
            no_real_gpu = video.no_real_gpu,
            ffmpeg = video.ffmpeg.is_some(),
            "video copies"
        );
        let (watched_tx, watched) = watch::channel(Vec::new());
        let (windows_tx, windows) = watch::channel(None);
        let state = Arc::new(Mutex::new(State::default()));
        let mut worker = Worker {
            watched: watched_tx,
            tx: tx.clone(),
            video,
            levels: HashMap::new(),
            unplayable: HashSet::new(),
            fits_saver: HashMap::new(),
            jobs: HashMap::new(),
            playing: HashMap::new(),
            unneeded: HashSet::new(),
            forget_at: None,
            failed: HashMap::new(),
            copying: HashMap::new(),
            copy_label: HashMap::new(),
            copy_skipped: HashMap::new(),
            checks: Vec::new(),
            problems: HashMap::new(),
            surface: None,
            state: state.clone(),
            library,
            wallpapers_dir,
            events,
            shown: HashMap::new(),
            placed: HashSet::new(),
            videos: HashSet::new(),
            known: Vec::new(),
            first: true,
            pause_settings: pause,
            system: SystemSignals::default(),
            manual: HashSet::new(),
            signals: HashMap::new(),
            paused: HashMap::new(),
            pause_unsupported: HashSet::new(),
            over: HashMap::new(),
            away: HashSet::new(),
            log: PauseLog::default(),
            started: awake::now_ms(),
            playback,
            infos: HashMap::new(),
            fps_copy: HashMap::new(),
            rules,
            windows: windows_tx,
            pickers: 0,
            hits: HashMap::new(),
            light: HashMap::new(),
            light_until: HashMap::new(),
            light_waiting: HashSet::new(),
            light_busy: true,
            rule_jobs: HashMap::new(),
            rules_retry: None,
        };
        worker.use_desktop(desktop);
        let (finished_tx, finished) = mpsc::channel();
        let started = std::thread::Builder::new()
            .name("display".into())
            .spawn(move || {
                worker.run(rx);
                let _ = finished_tx.send(());
            });
        if started.is_err() {
            tracing::error!("could not start the display thread");
            lock(&state).available = false;
        }
        let display = Self {
            tx,
            state,
            finished: Arc::new(Mutex::new(finished)),
            watched,
            windows,
        };
        display.apply_nowait();
        display
    }

    pub fn surface(&self) -> (String, bool) {
        let s = lock(&self.state);
        (s.surface.clone(), s.available)
    }

    /// Los monitores que alguien puede estar mirando: conectados y encendidos, con la sesión
    /// sin bloquear y el equipo despierto. Una ventana encima no cuenta.
    pub fn watched(&self) -> watch::Receiver<Vec<String>> {
        self.watched.clone()
    }

    /// Pone lo elegido y espera a que termine (para responder con el estado real).
    pub async fn apply(&self) {
        let (tx, rx) = oneshot::channel();
        if self.tx.send(Msg::Apply(Some(tx))).is_ok() {
            let _ = rx.await;
        }
    }

    /// Suelta los monitores donde pusieron otro fondo desde el escritorio. Va antes de guardar algo
    /// que se eligió: después no se sabría cuál de los dos fue el último.
    pub async fn look(&self) {
        let (tx, rx) = oneshot::channel();
        if self.tx.send(Msg::Look(tx)).is_ok() {
            let _ = rx.await;
        }
    }

    /// Lo recién elegido para `output` (o para todos) queda también en lo que se ve ahora.
    pub async fn claim(&self, output: &str) {
        let (tx, rx) = oneshot::channel();
        if self.tx.send(Msg::Claim(output.to_string(), tx)).is_ok() {
            let _ = rx.await;
        }
    }

    pub fn apply_nowait(&self) {
        let _ = self.tx.send(Msg::Apply(None));
    }

    pub async fn outputs(&self) -> OutputsList {
        let (tx, rx) = oneshot::channel();
        if self.tx.send(Msg::Outputs(tx)).is_err() {
            return OutputsList::default();
        }
        rx.await.unwrap_or_default()
    }

    /// Pausa a mano o la quita (`ctl pause` / `ctl resume`), y espera a que se aplique.
    pub async fn pause(&self, output: Option<String>, paused: bool) {
        let (tx, rx) = oneshot::channel();
        if self.tx.send(Msg::Pause(output, paused, tx)).is_ok() {
            let _ = rx.await;
        }
    }

    /// (sabe cambiar velocidad y brillo, el límite de cuadros va con copia)
    pub fn playback_support(&self) -> (bool, bool) {
        let s = lock(&self.state);
        (s.playback_supported, s.fps_by_copy)
    }

    /// Velocidad, brillo y límite nuevos; espera a que se apliquen (en KDE, si cambió el
    /// límite, los videos se vuelven a poner y puede empezar una copia).
    pub async fn set_playback(&self, playback: PlaybackSettings) {
        let (tx, rx) = oneshot::channel();
        if self.tx.send(Msg::Playback(playback, tx)).is_ok() {
            let _ = rx.await;
        }
    }

    /// Cuándo se pausa el video solo; espera a que se aplique.
    pub async fn set_pause_rules(&self, rules: PauseSettings) {
        let (tx, rx) = oneshot::channel();
        if self.tx.send(Msg::PauseRules(rules, tx)).is_ok() {
            let _ = rx.await;
        }
    }

    /// Las reglas por app; espera a que se apliquen.
    pub async fn set_app_rules(&self, rules: Vec<AppRule>) {
        let (tx, rx) = oneshot::channel();
        if self.tx.send(Msg::AppRules(rules, tx)).is_ok() {
            let _ = rx.await;
        }
    }

    /// Qué sabe este escritorio de las ventanas, y cómo va la copia liviana de las reglas.
    pub fn window_support(&self) -> (WindowSupport, Option<&'static str>) {
        let s = lock(&self.state);
        (s.windows, s.light)
    }

    /// Las apps abiertas ahora: `(identificador, nombre)`. No se guardan.
    pub async fn open_apps(&self) -> Result<Vec<(String, String)>, &'static str> {
        /// Deja de mirar aunque quien preguntó se haya ido a la mitad.
        struct Picking(mpsc::Sender<Msg>);
        impl Drop for Picking {
            fn drop(&mut self) {
                let _ = self.0.send(Msg::PickApps(false, None));
            }
        }
        const GONE: &str = "rules_no_window_list";
        let (tx, rx) = oneshot::channel();
        self.tx
            .send(Msg::PickApps(true, Some(tx)))
            .map_err(|_| GONE)?;
        let _picking = Picking(self.tx.clone());
        rx.await.unwrap_or(Err(GONE))?;
        let mut windows = self.windows.clone();
        let found = tokio::time::timeout(APPS_TIMEOUT, windows.wait_for(|w| w.is_some())).await;
        match found {
            Ok(Ok(w)) => Ok(rules::open_apps(w.as_deref().unwrap_or_default())),
            _ => Err("apps_no_answer"),
        }
    }

    /// Cuándo se usa la copia de ahorro; espera a que se aplique.
    pub async fn set_saver(&self, saver: VideoSaver) {
        let (tx, rx) = oneshot::channel();
        if self.tx.send(Msg::Saver(saver, tx)).is_ok() {
            let _ = rx.await;
        }
    }

    /// Los fondos ahora están en otra carpeta. Falta releerla y llamar a `apply`.
    pub async fn set_folder(&self, dir: PathBuf) {
        let (tx, rx) = oneshot::channel();
        if self.tx.send(Msg::Folder(dir, tx)).is_ok() {
            let _ = rx.await;
        }
    }

    /// Con batería o con cargador (lo avisa `power`). No espera.
    pub fn set_on_battery(&self, on_battery: bool) {
        let _ = self.tx.send(Msg::OnBattery(on_battery));
    }

    /// Sesión bloqueada o no (lo avisa `session`). No espera.
    pub fn set_locked(&self, locked: bool) {
        let _ = self.tx.send(Msg::Locked(locked));
    }

    /// El equipo se va a suspender o despertó (lo avisa `session`). No espera.
    pub fn set_asleep(&self, asleep: bool) {
        let _ = self.tx.send(Msg::Asleep(asleep));
    }

    /// Para el hilo y espera (hasta `STOP_TIMEOUT`) a que suelte la superficie. Si el proceso
    /// sale antes, las bibliotecas de video se descargan mientras el hilo de Wayland todavía
    /// dibuja, y el daemon se cae al cerrar (visto en Sway con un video puesto).
    ///
    /// `clear`: antes quita los fondos. Hace falta en KDE, donde los dibuja Plasma.
    pub fn stop(&self, clear: bool) {
        let _ = self.tx.send(Msg::Stop(clear));
        let finished = self.finished.lock().unwrap_or_else(|p| p.into_inner());
        if let Err(mpsc::RecvTimeoutError::Timeout) = finished.recv_timeout(STOP_TIMEOUT) {
            tracing::warn!("the display thread did not stop in time");
        }
    }
}

/// Qué muestra un monitor ahora. Si nada de esto cambia, no se vuelve a dibujar.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Shown {
    folder: String,
    mode: FitMode,
    /// `updated_at` del fondo: si el archivo cambió (rescan), se dibuja de nuevo.
    version: String,
    pixels: (u32, u32),
    /// La copia liviana de una regla por app.
    light: bool,
    problem: Option<String>,
}

struct Worker {
    /// Para que los hilos de las copias avisen.
    tx: mpsc::Sender<Msg>,
    video: VideoOptions,
    /// Nivel al que subió cada video (carpeta, versión) por no verse bien.
    levels: HashMap<(String, String), CopyLevel>,
    /// Videos (carpeta, versión) cuyo original no se ve en este equipo.
    unplayable: HashSet<(String, String)>,
    /// Videos (carpeta, versión) que ya son como la copia de ahorro: se leen una vez.
    fits_saver: HashMap<(String, String), bool>,
    /// Copias en curso y cuánto van.
    jobs: HashMap<PathBuf, u8>,
    /// Lo último que se le dio a reproducir a cada monitor. Sigue ahí mientras se hace una copia.
    playing: HashMap<String, PathBuf>,
    /// Copias de ahorro hechas porque se eligió «siempre». Ya no se quiere usarlas, y que
    /// existan no significa que hagan falta: se borran un poco después (`forget_copies`).
    unneeded: HashSet<PathBuf>,
    forget_at: Option<Instant>,
    /// Copias que fallaron, con su código (se reintentan con el próximo `set`).
    failed: HashMap<PathBuf, &'static str>,
    /// Monitores esperando una copia (sigue el fondo anterior) y su tamaño.
    copying: HashMap<String, (PathBuf, String)>,
    /// Monitores que muestran una copia, y su tamaño (`1280x720`).
    copy_label: HashMap<String, String>,
    /// Monitores que muestran el original porque no se pudo hacer la copia, y por qué.
    copy_skipped: HashMap<String, &'static str>,
    /// Cuándo preguntar si el video de un monitor se ve.
    checks: Vec<(Instant, String)>,
    /// El problema que tenía cada video la última vez que se preguntó: si cambia, se avisa.
    problems: HashMap<String, String>,
    surface: Option<Box<dyn Surface>>,
    state: Arc<Mutex<State>>,
    library: Arc<Mutex<Library>>,
    wallpapers_dir: PathBuf,
    events: broadcast::Sender<Event>,
    shown: HashMap<String, Shown>,
    /// Donde pusimos un fondo y no se quitó, aunque ahora el monitor esté desconectado: al volver,
    /// Plasma puede mostrar otro ahí.
    placed: HashSet<String>,
    /// Monitores con un video puesto: en `outputs` se le pregunta a la superficie si de
    /// verdad se ve (en KDE lo sabe Plasma, después de `show_video`).
    videos: HashSet<String>,
    /// Los monitores como estaban la última vez.
    known: Vec<OutputInfo>,
    /// En la primera pasada se quita el fondo de los monitores sin nada elegido: en KDE el
    /// de una sesión anterior sigue puesto aunque el daemon se haya reiniciado.
    first: bool,
    /// Ver `Display::watched`.
    watched: watch::Sender<Vec<String>>,
    // ---- Pausa (fase 3)
    pause_settings: PauseSettings,
    system: SystemSignals,
    /// Monitores pausados a mano uno por uno (lo de todos va en `system.manual_all`). Solo
    /// en memoria: al reiniciar el daemon, los videos vuelven a reproducirse.
    manual: HashSet<String>,
    /// Señales de cada monitor (pantalla completa, pantalla apagada…).
    signals: HashMap<String, OutputSignals>,
    /// Lo que ya se le pidió a la superficie en cada monitor con video: `Some(motivo)` en
    /// pausa, `None` reproduciendo. Sin entrada = no se sabe (video recién puesto): se pide.
    paused: HashMap<String, Option<PauseReason>>,
    /// Monitores donde se quiso pausar y la superficie no sabe.
    pause_unsupported: HashSet<String>,
    /// Lo que la superficie avisó de sus propias pausas por ventana (KDE).
    over: HashMap<String, Option<PauseReason>>,
    /// Monitores donde ahora no hay quien dibuje el video (KDE): esas pausas no ahorran nada.
    away: HashSet<String>,
    /// Cuánto duró cada pausa (fase 4.14), y cuándo se empezó a contar.
    log: PauseLog,
    started: u64,
    // ---- Velocidad, brillo y límite de cuadros (fase 3.5)
    playback: PlaybackSettings,
    /// Cabecera de cada video (carpeta, versión), leída una vez con `ffmpeg`.
    infos: HashMap<(String, String), Option<VideoInfo>>,
    /// Monitores cuya copia (hecha o en curso) es por el límite, y a cuántos cuadros.
    fps_copy: HashMap<String, u32>,
    // ---- Reglas por app (fase 4.11)
    rules: Vec<AppRule>,
    /// Las ventanas abiertas. `None` si nadie las necesita: entonces no se miran.
    windows: watch::Sender<Option<Vec<AppWindow>>>,
    /// Cuántos están eligiendo una app ahora.
    pickers: usize,
    /// Lo que piden las reglas en cada monitor.
    hits: HashMap<String, Hit>,
    /// Monitores que tienen que mostrar la copia liviana, y su archivo.
    light: HashMap<String, PathBuf>,
    /// Lo último que dijo `light_app_open`.
    light_busy: bool,
    /// Ninguna regla la pide ya, pero se espera antes de volver al original.
    light_until: HashMap<String, Instant>,
    /// Una regla la pide y todavía no está: mientras tanto, pausa.
    light_waiting: HashSet<String>,
    /// La copia de una regla que se está haciendo, y con qué se la deja a medias.
    rule_jobs: HashMap<PathBuf, Arc<AtomicBool>>,
    rules_retry: Option<Instant>,
}

impl Worker {
    /// La superficie, o por qué no hay.
    fn use_desktop(&mut self, desktop: Result<(Box<dyn Surface>, &'static str), String>) {
        let now = match desktop {
            Ok((mut surface, name)) => {
                let playback_supported = !matches!(
                    surface.set_playback(&self.playback),
                    Err(SurfaceError::PlaybackUnsupported)
                );
                surface.set_window_rules(&self.pause_settings);
                let now = State {
                    surface: name.to_string(),
                    available: true,
                    playback_supported,
                    fps_by_copy: surface.fps_limit_by_copy(),
                    windows: surface.window_support(),
                    light: None,
                };
                if let Some(code) = now.windows.rules {
                    tracing::info!(code, "app rules are not available");
                    self.rules_retry = Some(Instant::now() + RULES_RETRY);
                }
                self.surface = Some(surface);
                // Copias de fondos que ya no existen y copias a medias de otra sesión.
                copies::cleanup(&self.video.copies_dir, |folder| {
                    let lib = self.library.lock().unwrap_or_else(|p| p.into_inner());
                    lib.get(folder).ok().flatten().is_some()
                });
                now
            }
            Err(code) => {
                if code != WAITING {
                    tracing::warn!(code = %code, "no wallpaper surface on this desktop");
                }
                State {
                    surface: code,
                    ..State::default()
                }
            }
        };
        tracing::info!(surface = %now.surface, available = now.available, "wallpaper surface");
        *lock(&self.state) = now;
        let _ = self.watch_apps();
        self.mark_rule_copies();
    }

    fn run(mut self, rx: mpsc::Receiver<Msg>) {
        loop {
            let next = self
                .checks
                .iter()
                .map(|c| c.0)
                .chain(self.forget_at)
                .chain(self.light_until.values().copied())
                .chain(self.rules_retry)
                .min();
            let msg = match next {
                Some(due) => match rx.recv_timeout(due.saturating_duration_since(Instant::now())) {
                    Ok(m) => m,
                    Err(mpsc::RecvTimeoutError::Timeout) => {
                        self.run_checks();
                        if self.forget_at.is_some_and(|at| at <= Instant::now()) {
                            self.forget_copies();
                        }
                        let now = Instant::now();
                        if self.rules_retry.is_some_and(|at| at <= now) {
                            self.rules_retry = None;
                            let _ = self.watch_apps();
                        }
                        if self.light_until.values().any(|at| *at <= now) {
                            self.apply();
                        }
                        continue;
                    }
                    Err(mpsc::RecvTimeoutError::Disconnected) => break,
                },
                None => match rx.recv() {
                    Ok(m) => m,
                    Err(_) => break,
                },
            };
            match msg {
                Msg::Apply(done) => {
                    if done.is_some() {
                        // Un `set`/`rescan` explícito vuelve a intentar lo que no se pudo mostrar.
                        self.failed.clear();
                        let (problems, skipped) = (&self.problems, &self.copy_skipped);
                        self.shown.retain(|o, s| {
                            s.problem.is_none()
                                && !problems.contains_key(o)
                                && !skipped.contains_key(o)
                        });
                    }
                    self.apply();
                    if let Some(d) = done {
                        let _ = d.send(());
                    }
                }
                Msg::Surface(SurfaceEvent::Covered { output, cover }) => {
                    let s = self.signals.entry(output.clone()).or_default();
                    if s.cover != cover {
                        s.cover = cover;
                        tracing::debug!(output = %output, ?cover, "windows over the wallpaper");
                        if self.update_pause() {
                            self.send_outputs();
                        }
                    }
                }
                Msg::Surface(SurfaceEvent::Windows(windows)) => {
                    // Puede llegar una última lista después de dejar de mirar.
                    if self.watching() {
                        self.windows.send_replace(Some(windows));
                        self.follow_rules();
                    }
                }
                Msg::Surface(SurfaceEvent::WindowPause { output, reason }) => {
                    let back = self.away.remove(&output);
                    let before = self.over.insert(output.clone(), reason);
                    self.note_pauses();
                    if (back || before != Some(reason)) && self.videos.contains(&output) {
                        self.send_outputs();
                    }
                }
                Msg::Surface(SurfaceEvent::Away { output, away }) => {
                    tracing::info!(?output, away, "who draws the videos");
                    let those = match output {
                        Some(o) => vec![o],
                        None => self.known.iter().map(|o| o.name.clone()).collect(),
                    };
                    for o in those {
                        if away {
                            self.over.remove(&o);
                            self.away.insert(o);
                        } else {
                            self.away.remove(&o);
                        }
                    }
                    self.note_pauses();
                    self.send_outputs();
                }
                Msg::Surface(SurfaceEvent::Touched) => {
                    if self.look() {
                        self.apply();
                    }
                }
                Msg::Surface(SurfaceEvent::ScreenPower { output, off }) => {
                    let s = self.signals.entry(output.clone()).or_default();
                    if s.screen_off != off {
                        s.screen_off = off;
                        tracing::info!(output = %output, off, "screen power");
                        self.update_watched();
                        if self.update_pause() {
                            self.send_outputs();
                        }
                    }
                }
                Msg::Surface(e) => {
                    if let SurfaceEvent::OutputRemoved { name } = &e {
                        self.shown.remove(name);
                        self.videos.remove(name);
                        self.signals.remove(name);
                        tracing::info!(output = %name, "monitor removed");
                    } else {
                        tracing::info!(event = ?e, "monitor changed");
                    }
                    self.apply();
                }
                Msg::Desktop(desktop) => {
                    self.use_desktop(desktop);
                    self.apply();
                    // También hace que la app vuelva a pedir el estado.
                    self.send_outputs();
                }
                Msg::Outputs(reply) => {
                    if self.look() {
                        self.apply();
                    }
                    let _ = reply.send(self.list());
                }
                Msg::Claim(output, reply) => {
                    if self.claim(&output) {
                        self.apply();
                    }
                    let _ = reply.send(());
                }
                Msg::Look(reply) => {
                    if self.look() {
                        self.apply();
                    }
                    let _ = reply.send(());
                }
                Msg::CopyProgress(path, pct) => {
                    if let Some(p) = self.jobs.get_mut(&path) {
                        // De a 5 %: quien mira ve que avanza, sin un aviso por cada punto.
                        let step = *p / 5 != pct / 5;
                        *p = pct;
                        if step {
                            self.send_outputs();
                        }
                    }
                }
                Msg::CopyDone(path, result) => {
                    self.jobs.remove(&path);
                    self.rule_jobs.remove(&path);
                    match result {
                        Err(copies::CANCELLED) => tracing::info!("video copy left for later"),
                        Ok(()) => {
                            tracing::info!(copy = %miraishin_store::paths::redact(&path), "video copy ready")
                        }
                        Err(code) => {
                            tracing::warn!(code, "video copy could not be made");
                            self.failed.insert(path.clone(), code);
                        }
                    }
                    // Los monitores que la esperaban se vuelven a poner.
                    let waiting: Vec<String> = self
                        .copying
                        .iter()
                        .filter(|(_, (p, _))| *p == path)
                        .map(|(o, _)| o.clone())
                        .collect();
                    for o in waiting {
                        self.copying.remove(&o);
                        self.shown.remove(&o);
                    }
                    self.apply();
                }
                Msg::Pause(output, paused, reply) => {
                    self.set_manual(output, paused);
                    if self.update_pause() {
                        self.send_outputs();
                    }
                    let _ = reply.send(());
                }
                Msg::OnBattery(on) => self.set_system(|s| &mut s.on_battery, on),
                Msg::Locked(on) => self.set_system(|s| &mut s.locked, on),
                Msg::Asleep(on) => self.set_system(|s| &mut s.asleep, on),
                Msg::Playback(p, reply) => {
                    self.set_playback(p);
                    let _ = reply.send(());
                }
                Msg::PauseRules(rules, reply) => {
                    self.pause_settings = rules;
                    tracing::info!(?rules, "pause settings");
                    if let Some(s) = self.surface.as_mut() {
                        s.set_window_rules(&rules);
                    }
                    self.update_pause();
                    // Siempre: en KDE la pausa por ventanas la decide el complemento.
                    self.send_outputs();
                    let _ = reply.send(());
                }
                Msg::AppRules(rules, reply) => {
                    tracing::info!(?rules, "app rules");
                    self.rules = rules;
                    self.failed.retain(|p, _| !copies::is_rule_copy(p));
                    let _ = self.watch_apps();
                    self.mark_rule_copies();
                    self.apply();
                    let _ = reply.send(());
                }
                Msg::PickApps(on, reply) => {
                    self.pickers = if on {
                        self.pickers + 1
                    } else {
                        self.pickers.saturating_sub(1)
                    };
                    let watched = self.watch_apps();
                    if let Some(reply) = reply {
                        let _ = reply.send(watched);
                    }
                }
                Msg::Saver(saver, reply) => {
                    tracing::info!(saver = saver.as_str(), "video copies setting");
                    let starts_small =
                        |s: VideoSaver| s.levels(self.video.no_real_gpu).0 == CopyLevel::Saver;
                    let (before, now) = (starts_small(self.video.saver), starts_small(saver));
                    self.video.saver = saver;
                    if now || before {
                        self.unneeded.retain(|p| copies::is_rule_copy(p));
                    }
                    if !now && before {
                        self.unneeded.extend(
                            copies::saver_copies(&self.video.copies_dir)
                                .into_iter()
                                .chain(self.jobs.keys().filter(|p| copies::is_saver(p)).cloned()),
                        );
                    }
                    self.forget_at =
                        (!self.unneeded.is_empty()).then(|| Instant::now() + FORGET_AFTER);
                    // Se decide de nuevo desde cero, también para lo que ya había subido de nivel.
                    self.levels.clear();
                    self.unplayable.clear();
                    self.failed.clear();
                    self.put_videos_again();
                    let _ = reply.send(());
                }
                Msg::Folder(dir, reply) => {
                    self.wallpapers_dir = dir;
                    // Un fondo de la carpeta nueva puede llamarse igual y ser otro.
                    self.shown.clear();
                    self.failed.clear();
                    self.levels.clear();
                    self.unplayable.clear();
                    self.fits_saver.clear();
                    self.infos.clear();
                    let _ = reply.send(());
                }
                Msg::Stop(clear) => {
                    if clear {
                        self.clear_all();
                    } else if let Some(s) = self.surface.as_mut() {
                        s.release();
                    }
                    break;
                }
            }
        }
        self.forget_copies();
    }

    /// Borra las copias que ya no se quieren, menos las que un monitor muestra (volvieron a hacer
    /// falta) y las que todavía se están haciendo. Lo que no se pudo se intenta más tarde: en
    /// Windows, un archivo abierto no se borra.
    fn forget_copies(&mut self) {
        // Esperando una copia, lo de antes sigue en pantalla pero ya no es lo que se quiere.
        let (wanted, waiting): (Vec<_>, Vec<_>) = self
            .playing
            .iter()
            .partition(|(o, _)| self.videos.contains(*o));
        let has = |list: &[(&String, &PathBuf)], p: &PathBuf| list.iter().any(|(_, f)| *f == p);
        let (jobs, rule_jobs) = (&self.jobs, &self.rule_jobs);
        self.unneeded.retain(|p| {
            if has(&wanted, p) {
                return false;
            }
            has(&waiting, p)
                || jobs.contains_key(p)
                || rule_jobs.contains_key(p)
                || std::fs::remove_file(p).is_err_and(|e| e.kind() != std::io::ErrorKind::NotFound)
        });
        self.forget_at = (!self.unneeded.is_empty()).then(|| Instant::now() + FORGET_AFTER);
    }

    /// Quita los fondos sin tocar lo elegido: la próxima vez vuelven.
    fn clear_all(&mut self) {
        self.look();
        let released = self.released();
        let Some(surface) = self.surface.as_mut() else {
            return;
        };
        for o in surface.outputs() {
            if released.contains(&o.name) {
                continue;
            }
            if let Err(e) = surface.clear(&o.name) {
                tracing::warn!(output = %o.name, code = e.as_str(), "could not clear the wallpaper");
            }
        }
        tracing::info!("wallpapers cleared");
    }

    fn assignments(library: &Mutex<Library>) -> Vec<Assignment> {
        let lib = library.lock().unwrap_or_else(|p| p.into_inner());
        lib.assignments().unwrap_or_else(|e| {
            tracing::error!(error = %e, "could not read assignments");
            Vec::new()
        })
    }

    /// ¿Alguien necesita saber qué ventanas hay?
    fn watching(&self) -> bool {
        self.pickers > 0 || self.rules.iter().any(|r| r.on)
    }

    /// Le pide a la superficie las ventanas solo si hacen falta, y anota lo que sabe.
    fn watch_apps(&mut self) -> Result<(), &'static str> {
        let on = self.watching();
        let Some(surface) = self.surface.as_mut() else {
            return Err("rules_no_window_list");
        };
        let watched = surface.watch_apps(on);
        if !on || watched.is_err() {
            self.windows.send_if_modified(|w| w.take().is_some());
        }
        let support = surface.window_support();
        let changed = {
            let mut s = lock(&self.state);
            std::mem::replace(&mut s.windows, support) != support
        };
        if changed {
            tracing::info!(problem = ?support.rules, "app rules support changed");
            self.settings_changed();
        }
        watched
    }

    fn settings_changed(&self) {
        let _ = self
            .events
            .send(Event::new(events::SETTINGS_CHANGED, json!({})));
    }

    /// Lo que piden las reglas ahora.
    fn wanted(&self) -> HashMap<String, Hit> {
        let outputs = self.surface.as_ref().map(|s| s.outputs());
        let windows = self.windows.borrow();
        rules::hits(
            &self.rules,
            windows.as_deref().unwrap_or_default(),
            outputs.into_iter().flatten().map(|o| o.name),
        )
    }

    /// Cambiaron las ventanas: si las reglas piden otra cosa, se hace.
    fn follow_rules(&mut self) {
        let now = self.wanted();
        let busy = self.light_app_open();
        if now != self.hits || busy != self.light_busy {
            tracing::info!(
                paused = now.values().filter(|h| h.pause.is_some()).count(),
                light = now.values().filter(|h| h.light.is_some()).count(),
                "app rules in effect on this many monitors"
            );
            self.light_busy = busy;
            self.apply();
        }
    }

    /// Hay una app con regla de copia liviana abierta, o todavía no se sabe. Entonces no se
    /// convierte ningún video: le quitaría fuerza justo al juego.
    fn light_app_open(&self) -> bool {
        let windows = self.windows.borrow();
        let Some(windows) = windows.as_deref() else {
            return true;
        };
        self.light_rules()
            .any(|r| windows.iter().any(|w| rules::same_app(&w.app, &r.app)))
    }

    fn light_rules(&self) -> impl Iterator<Item = &AppRule> {
        self.rules
            .iter()
            .filter(|r| r.on && r.action == rules::Action::Light)
    }

    /// Las copias de las reglas se guardan mientras haya alguna regla que las use.
    fn mark_rule_copies(&mut self) {
        if self.light_rules().next().is_some() {
            self.unneeded.retain(|p| !copies::is_rule_copy(p));
        } else {
            for cancel in self.rule_jobs.values() {
                cancel.store(true, Ordering::Relaxed);
            }
            self.unneeded
                .extend(copies::rule_copies(&self.video.copies_dir));
        }
        self.forget_at = (!self.unneeded.is_empty()).then(|| Instant::now() + FORGET_AFTER);
    }

    /// La copia liviana de un video y cómo hacerla. `None` si no ganaría nada: lo que se
    /// reproduce ya es así de liviano.
    fn light_copy(
        &mut self,
        folder: &str,
        version: &str,
        path: &Path,
        largest: Size,
    ) -> Option<(PathBuf, CopyTarget)> {
        let mut target = CopyTarget::SAVER;
        // Donde el límite de cuadros se hace con una copia (KDE), esta también lo respeta.
        if lock(&self.state).fps_by_copy && self.playback.fps_limit > 0 {
            target.fps_cap = target.fps_cap.min(self.playback.fps_limit);
        }
        let info = video_info(&self.video, &mut self.infos, folder, version, path);
        let light_already = info
            .as_ref()
            .is_some_and(|i| miraishin_core::copies::already_fits(i, &target))
            || level_for(
                &self.video,
                &self.levels,
                &self.unneeded,
                folder,
                version,
                largest,
                false,
            ) == CopyLevel::Saver;
        (!light_already).then(|| {
            let file = copies::rule_copy_path(&self.video.copies_dir, folder, version, &target);
            (file, target)
        })
    }

    /// Decide qué monitores muestran la copia liviana y cuáles la esperan en pausa, y prepara la
    /// que falte, de a una.
    fn plan_light(&mut self, assignments: &[Assignment], outputs: &[OutputInfo], largest: Size) {
        let now = Instant::now();
        let before = std::mem::take(&mut self.light);
        self.light_waiting.clear();
        let mut state = None;
        if self.light_rules().next().is_none() {
            self.light_until.clear();
        } else {
            let busy = self.light_app_open();
            if busy {
                for cancel in self.rule_jobs.values() {
                    cancel.store(true, Ordering::Relaxed);
                }
            }
            let mut until = std::mem::take(&mut self.light_until);
            for output in outputs {
                let name = &output.name;
                let Some((folder, _)) = resolve(assignments, name) else {
                    continue;
                };
                let (version, source) = lookup(&self.library, &self.wallpapers_dir, &folder);
                let Ok(Source::Video(path)) = source else {
                    continue;
                };
                if !path.is_file() {
                    continue;
                }
                let Some((file, target)) = self.light_copy(&folder, &version, &path, largest)
                else {
                    continue;
                };
                let ready = file.is_file();
                let hit = self.hits.get(name);
                let paused = hit.is_some_and(|h| h.pause.is_some());
                let wanted = hit.is_some_and(|h| h.light.is_some());
                let had = before.get(name) == Some(&file);
                // Cada cambio vuelve a empezar el video: en pausa se deja lo que había, y al
                // dejar de valer la regla se espera un poco, por si la app vuelve enseguida.
                let show = if paused {
                    had
                } else if wanted {
                    true
                } else if had {
                    let at = until.remove(name).unwrap_or(now + self.video.light_grace);
                    if at > now {
                        self.light_until.insert(name.clone(), at);
                    }
                    at > now
                } else {
                    false
                };
                if ready {
                    if show {
                        self.light.insert(name.clone(), file);
                    }
                    continue;
                }
                if wanted && !paused {
                    self.light_waiting.insert(name.clone());
                }
                if let Some(code) = self.failed.get(&file) {
                    state = Some(*code);
                } else {
                    if !busy && self.rule_jobs.is_empty() {
                        let cancel = Arc::new(AtomicBool::new(false));
                        self.rule_jobs.insert(file.clone(), cancel.clone());
                        start_copy(
                            &self.video,
                            &self.tx,
                            &path,
                            &file,
                            target,
                            &folder,
                            Some(cancel),
                        );
                    }
                    state = state.or(Some(if busy { "waiting" } else { "making" }));
                }
            }
        }
        let changed = {
            let mut s = lock(&self.state);
            std::mem::replace(&mut s.light, state) != state
        };
        if changed {
            self.settings_changed();
        }
    }

    /// Los monitores con un fondo puesto desde el escritorio.
    fn released(&self) -> HashSet<String> {
        let lib = self.library.lock().unwrap_or_else(|p| p.into_inner());
        let list = lib.released().unwrap_or_else(|e| {
            tracing::error!(error = %e, "could not read the released monitors");
            Vec::new()
        });
        list.into_iter().map(|r| r.output).collect()
    }

    /// Dice si hay que volver a poner algo: falta `apply`.
    fn claim(&mut self, output: &str) -> bool {
        let Some(surface) = self.surface.as_mut() else {
            return false;
        };
        let mut again = false;
        for o in surface.outputs() {
            let chosen = output == ALL_OUTPUTS || output == o.name;
            if chosen && self.placed.contains(&o.name) && surface.claim(&o.name) {
                self.shown.remove(&o.name);
                again = true;
            }
        }
        again
    }

    /// Suelta los monitores donde pusieron otro fondo desde el escritorio, y vuelve a tomar los
    /// sueltos donde eligieron otra vez el nuestro. Dice si cambió algo: falta `apply`.
    fn look(&mut self) -> bool {
        let released = self.released();
        let Some(surface) = self.surface.as_mut() else {
            return false;
        };
        let mut changed = false;
        for output in surface.outputs() {
            let name = &output.name;
            let free = released.contains(name);
            if !free && !self.placed.contains(name) {
                continue;
            }
            // Suelto y sin el nuestro, o nuestro y todavía puesto: nada que hacer.
            if surface.still_ours(name).is_none_or(|ours| ours != free) {
                continue;
            }
            let done = {
                let mut lib = self.library.lock().unwrap_or_else(|p| p.into_inner());
                if free {
                    lib.take_back(name, Utc::now())
                } else {
                    lib.release(name, Utc::now())
                }
            };
            match done {
                Ok(true) => {}
                Ok(false) => continue,
                Err(e) => {
                    tracing::error!(error = %e, "could not save the monitor");
                    continue;
                }
            }
            changed = true;
            if free {
                tracing::info!(output = %name, "our wallpaper was chosen again on the desktop");
                continue;
            }
            tracing::info!(output = %name, "another wallpaper was set on the desktop; monitor released");
            surface.let_go(name);
            self.placed.remove(name);
            self.shown.remove(name);
            self.videos.remove(name);
            self.playing.remove(name);
            self.copying.remove(name);
            self.copy_label.remove(name);
            self.copy_skipped.remove(name);
            self.fps_copy.remove(name);
            self.problems.remove(name);
            self.paused.remove(name);
            self.manual.remove(name);
            self.light.remove(name);
            self.light_until.remove(name);
            self.checks.retain(|(_, o)| o != name);
        }
        if changed {
            let _ = self
                .events
                .send(Event::new(events::PLAYLISTS_CHANGED, json!({})));
        }
        changed
    }

    fn apply(&mut self) {
        let looked = self.look();
        let released = self.released();
        let assignments = Self::assignments(&self.library);
        let Some(outputs) = self.surface.as_ref().map(|s| s.outputs()) else {
            return;
        };
        let largest = outputs
            .iter()
            .map(|o| o.pixel_size())
            .max_by_key(|s| u64::from(s.width) * u64::from(s.height))
            .unwrap_or(Size::new(1920, 1080));
        // Uno nuevo, uno menos o cambiado de lugar: quien los dibuja tiene que saberlo.
        let mut changed = looked || self.known != outputs;
        self.known = outputs.clone();
        let hits = self.wanted();
        changed |= hits != self.hits;
        self.hits = hits;
        self.plan_light(&assignments, &outputs, largest);
        let Some(surface) = self.surface.as_mut() else {
            return;
        };
        // La misma imagen se decodifica una sola vez para todos los monitores.
        let mut decoded: HashMap<PathBuf, Result<render::RgbaImage, render::RenderError>> =
            HashMap::new();

        for output in &outputs {
            let Some((folder, mode)) = resolve(&assignments, &output.name) else {
                self.videos.remove(&output.name);
                self.copying.remove(&output.name);
                self.copy_label.remove(&output.name);
                self.copy_skipped.remove(&output.name);
                self.fps_copy.remove(&output.name);
                let clear = self.first && !released.contains(&output.name);
                if self.shown.remove(&output.name).is_some() || clear {
                    let _ = surface.clear(&output.name);
                    self.placed.remove(&output.name);
                    self.playing.remove(&output.name);
                    changed = true;
                }
                continue;
            };
            let px = output.pixel_size();
            let (version, source) = lookup(&self.library, &self.wallpapers_dir, &folder);
            let key = Shown {
                folder: folder.clone(),
                mode,
                version,
                pixels: (px.width, px.height),
                light: self.light.contains_key(&output.name),
                problem: None,
            };
            if self.shown.get(&output.name).is_some_and(|s| {
                Shown {
                    problem: None,
                    ..s.clone()
                } == key
            }) {
                continue;
            }
            self.copying.remove(&output.name);
            self.copy_label.remove(&output.name);
            self.copy_skipped.remove(&output.name);
            self.fps_copy.remove(&output.name);
            // Video: lo reproduce la superficie, el original o una copia compatible (2.9).
            // Si no sabe, el archivo falta o la copia falla, respaldo.
            let source = match source {
                Ok(Source::Video(path)) if !path.is_file() => Err("video_unreadable".to_string()),
                Ok(Source::Video(path)) => {
                    let light = self.light.get(&output.name).cloned();
                    let fits = fits_saver(
                        &self.video,
                        &mut self.fits_saver,
                        &mut self.infos,
                        &folder,
                        &key.version,
                        &path,
                    );
                    let level = level_for(
                        &self.video,
                        &self.levels,
                        &self.unneeded,
                        &folder,
                        &key.version,
                        largest,
                        fits,
                    );
                    // Límite de cuadros donde el reproductor no lo hace (KDE): con una copia.
                    let base = level.target(largest);
                    let limit = if lock(&self.state).fps_by_copy {
                        self.playback.fps_limit
                    } else {
                        0
                    };
                    let target = if limit > 0 {
                        let info =
                            video_info(&self.video, &mut self.infos, &folder, &key.version, &path);
                        playback::limit_copy(base, limit, largest, info.as_ref())
                    } else {
                        base
                    };
                    // Si la copia por el límite no se pudo hacer (sin ffmpeg, sin espacio), el
                    // video sigue sin límite: el límite es para ahorrar, no debe dejarlo gris.
                    let target = match target {
                        Some(t)
                            if target != base
                                && self.failed.contains_key(&copies::copy_path(
                                    &self.video.copies_dir,
                                    &folder,
                                    &key.version,
                                    &t,
                                )) =>
                        {
                            base
                        }
                        t => t,
                    };
                    if target != base && light.is_none() {
                        self.fps_copy.insert(output.name.clone(), limit);
                    }
                    // Si la copia no se puede hacer, se intenta con el original, salvo que ya se
                    // haya visto que este equipo no lo reproduce.
                    let hopeless = self
                        .unplayable
                        .contains(&(folder.clone(), key.version.clone()));
                    let mut skipped = None;
                    let play = match target {
                        _ if light.is_some() => Ok(light.clone().map(|file| (file, None))),
                        None => Ok(Some((path.clone(), None))),
                        Some(t) => {
                            let cp = copies::copy_path(
                                &self.video.copies_dir,
                                &folder,
                                &key.version,
                                &t,
                            );
                            if cp.is_file() {
                                Ok(Some((cp, Some(t.label()))))
                            } else if let Some(code) = self.failed.get(&cp).copied() {
                                if !hopeless && no_copy_here(code) {
                                    skipped = Some(code);
                                    Ok(Some((path.clone(), None)))
                                } else {
                                    Err(code.to_string())
                                }
                            } else {
                                if !self.jobs.contains_key(&cp) {
                                    start_copy(&self.video, &self.tx, &path, &cp, t, &folder, None);
                                    self.jobs.insert(cp.clone(), 0);
                                }
                                self.copying.insert(output.name.clone(), (cp, t.label()));
                                Ok(None)
                            }
                        }
                    };
                    match play {
                        // Mientras se crea la copia sigue el fondo anterior.
                        Ok(None) => {
                            tracing::info!(output = %output.name, folder = %folder,
                                level = ?level, "making a compatible copy of the video");
                            self.videos.remove(&output.name);
                            self.shown.insert(output.name.clone(), key);
                            changed = true;
                            continue;
                        }
                        Ok(Some((file, label))) => {
                            match surface.show_video(&output.name, &file, mode) {
                                Ok(()) => {
                                    tracing::info!(output = %output.name, folder = %folder,
                                    mode = mode.as_str(), copy = ?label, light = light.is_some(), "video wallpaper shown");
                                    // Recién puesto: la pausa se vuelve a pedir abajo.
                                    self.paused.remove(&output.name);
                                    self.shown.insert(output.name.clone(), key);
                                    self.placed.insert(output.name.clone());
                                    self.videos.insert(output.name.clone());
                                    self.playing.insert(output.name.clone(), file);
                                    if let Some(code) = skipped {
                                        self.copy_skipped.insert(output.name.clone(), code);
                                    }
                                    if let Some(l) = label {
                                        self.copy_label.insert(output.name.clone(), l);
                                    }
                                    self.problems.remove(&output.name);
                                    // Más tarde se pregunta si de verdad se ve (KDE).
                                    self.checks.retain(|(_, o)| *o != output.name);
                                    let now = Instant::now();
                                    for d in &self.video.check_delays {
                                        self.checks.push((now + *d, output.name.clone()));
                                    }
                                    changed = true;
                                    continue;
                                }
                                // Lo que se puede arreglar es la copia: se dice eso.
                                Err(e) => Err(skipped.unwrap_or(e.as_str()).to_string()),
                            }
                        }
                        Err(code) => Err(code),
                    }
                }
                Ok(Source::Image(path)) => Ok(path),
                Err(code) => Err(code),
            };
            let frame = source.and_then(|path| {
                let image = decoded
                    .entry(path.clone())
                    .or_insert_with(|| render::load_file(&path, render::DEFAULT_MAX_PIXELS));
                let image = image.as_ref().map_err(|e| e.as_str().to_string())?;
                let opts = render::Options {
                    mode,
                    ..render::Options::default()
                };
                render::compose(image, px, &opts).map_err(|e| e.as_str().to_string())
            });
            let (frame, problem) = match frame {
                Ok(f) => (f, None),
                Err(code) => {
                    tracing::warn!(output = %output.name, folder = %folder, code = %code,
                        "wallpaper could not be shown; using the fallback color");
                    match Frame::solid(px, FALLBACK) {
                        Ok(f) => (f, Some(code)),
                        Err(_) => continue,
                    }
                }
            };
            match surface.show(&output.name, frame) {
                Ok(()) => {
                    tracing::info!(output = %output.name, folder = %folder, mode = mode.as_str(),
                        problem = ?problem, "wallpaper shown");
                    self.placed.insert(output.name.clone());
                    self.shown
                        .insert(output.name.clone(), Shown { problem, ..key });
                    self.videos.remove(&output.name);
                    self.playing.remove(&output.name);
                    self.fps_copy.remove(&output.name);
                    changed = true;
                }
                Err(e) => {
                    tracing::warn!(output = %output.name, code = e.as_str(), "surface refused the frame");
                }
            }
        }
        // Lo decodificado se suelta aquí: solo quedan los cuadros en la superficie.
        drop(decoded);
        self.first = false;
        let present: Vec<&str> = outputs.iter().map(|o| o.name.as_str()).collect();
        self.shown
            .retain(|name, _| present.contains(&name.as_str()));
        self.videos.retain(|name| present.contains(&name.as_str()));
        self.playing
            .retain(|name, _| present.contains(&name.as_str()));
        self.copying
            .retain(|name, _| present.contains(&name.as_str()));
        self.copy_label
            .retain(|name, _| present.contains(&name.as_str()));
        self.copy_skipped
            .retain(|name, _| present.contains(&name.as_str()));
        self.checks
            .retain(|(_, name)| present.contains(&name.as_str()));
        self.signals
            .retain(|name, _| present.contains(&name.as_str()));
        self.fps_copy
            .retain(|name, _| present.contains(&name.as_str()));
        self.problems
            .retain(|name, _| present.contains(&name.as_str()));
        self.update_watched();
        if self.update_pause() {
            changed = true;
        }
        if changed {
            self.send_outputs();
        }
    }

    fn update_watched(&self) {
        let away = self.system.locked || self.system.asleep;
        let mut now: Vec<String> = match &self.surface {
            Some(s) if !away => s.outputs().into_iter().map(|o| o.name).collect(),
            _ => Vec::new(),
        };
        now.retain(|o| !self.signals.get(o).is_some_and(|s| s.screen_off));
        self.watched.send_if_modified(|before| {
            let changed = *before != now;
            *before = now;
            changed
        });
    }

    fn send_outputs(&self) {
        // Armar la lista en KDE es preguntarle a Plasma: si nadie escucha, no hace falta.
        if self.events.receiver_count() == 0 {
            return;
        }
        let _ = self
            .events
            .send(Event::new(events::OUTPUTS_CHANGED, json!(self.list())));
    }

    /// Velocidad, brillo y límite nuevos. Si el límite lo hace una copia y cambió, los videos
    /// se vuelven a poner (con la copia a ese ritmo, o el original si ya no hay límite).
    fn set_playback(&mut self, p: PlaybackSettings) {
        let old = self.playback;
        self.playback = p;
        tracing::info!(
            speed = p.speed,
            brightness = p.brightness,
            fps_limit = p.fps_limit,
            "playback settings"
        );
        if let Some(s) = self.surface.as_mut() {
            if let Err(e) = s.set_playback(&p) {
                if e != SurfaceError::PlaybackUnsupported {
                    tracing::warn!(code = e.as_str(), "could not change the playback settings");
                }
            }
        }
        if lock(&self.state).fps_by_copy && old.fps_limit != p.fps_limit {
            self.put_videos_again();
        }
    }

    /// Vuelve a elegir qué se reproduce de cada video: el original o una copia.
    fn put_videos_again(&mut self) {
        let again: Vec<String> = self
            .videos
            .iter()
            .chain(self.copying.keys())
            .cloned()
            .collect();
        for o in again {
            self.shown.remove(&o);
        }
        self.apply();
    }

    /// Cambia una señal de todo el equipo y vuelve a decidir la pausa.
    fn set_system(&mut self, field: fn(&mut SystemSignals) -> &mut bool, on: bool) {
        let f = field(&mut self.system);
        if *f != on {
            *f = on;
            self.update_watched();
            if self.update_pause() {
                self.send_outputs();
            }
        }
    }

    fn set_manual(&mut self, output: Option<String>, paused: bool) {
        match (output, paused) {
            (None, true) => self.system.manual_all = true,
            (None, false) => {
                self.system.manual_all = false;
                self.manual.clear();
            }
            (Some(o), true) => {
                self.manual.insert(o);
            }
            (Some(o), false) => {
                if self.system.manual_all {
                    self.system.manual_all = false;
                    let all: Vec<String> = self
                        .surface
                        .as_ref()
                        .map(|s| s.outputs())
                        .unwrap_or_default()
                        .into_iter()
                        .map(|i| i.name)
                        .collect();
                    self.manual.extend(all);
                }
                self.manual.remove(&o);
            }
        }
        tracing::info!(all = self.system.manual_all, outputs = ?self.manual, "manual pause");
    }

    /// Anota cómo quedó el video de cada monitor. Solo cuenta donde hay uno que se vería.
    fn note_pauses(&mut self) {
        let now = awake::now_ms();
        let (videos, away, problems) = (&self.videos, &self.away, &self.problems);
        let plays = |o: &str| {
            videos.contains(o)
                && !away.contains(o)
                && problems.get(o).is_none_or(|p| p == "video_too_slow")
        };
        self.log.keep(plays, now);
        for o in videos.iter().filter(|o| plays(o)) {
            let ours = self.paused.get(o).copied().flatten();
            let reason = ours.or_else(|| self.over.get(o).copied().flatten());
            self.log.note(o, reason, now);
        }
    }

    /// Pide a la superficie la pausa que corresponde en cada monitor con video. Devuelve si
    /// cambió algo que `outputs` muestra.
    fn update_pause(&mut self) -> bool {
        let changed = self.decide_pauses();
        self.note_pauses();
        changed
    }

    fn decide_pauses(&mut self) -> bool {
        let Some(surface) = self.surface.as_mut() else {
            return false;
        };
        let mut changed = false;
        self.paused.retain(|o, _| self.videos.contains(o));
        self.pause_unsupported.retain(|o| self.videos.contains(o));
        let mut videos: Vec<&String> = self.videos.iter().collect();
        videos.sort();
        for output in videos {
            let mut signals = self.signals.get(output).copied().unwrap_or_default();
            signals.manual = self.manual.contains(output);
            signals.app = self.light_waiting.contains(output)
                || self.hits.get(output).is_some_and(|h| h.pause.is_some());
            let wanted = pause::decide(&self.pause_settings, &self.system, &signals);
            match self.paused.get(output) {
                Some(now) if now.is_some() == wanted.is_some() => {
                    // Ya no se quiere pausa: el aviso de «no sabe pausar» sobra.
                    if wanted.is_none() && self.pause_unsupported.remove(output) {
                        changed = true;
                    }
                    if *now != wanted {
                        // Sigue en pausa, por otro motivo: solo cambia lo que se muestra.
                        self.paused.insert(output.clone(), wanted);
                        changed = true;
                    }
                    continue;
                }
                _ => {}
            }
            match surface.set_paused(output, wanted.is_some()) {
                Ok(()) => {
                    if self.paused.insert(output.clone(), wanted) != Some(wanted) {
                        changed = true;
                    }
                    if self.pause_unsupported.remove(output) {
                        changed = true;
                    }
                    tracing::info!(output = %output, reason = wanted.map(|r| r.as_str()),
                        "video pause");
                }
                Err(SurfaceError::PauseUnsupported) => {
                    // Se sigue reproduciendo; se recuerda para no volver a pedirlo.
                    self.paused.insert(output.clone(), None);
                    if wanted.is_some() && self.pause_unsupported.insert(output.clone()) {
                        tracing::info!(output = %output, "this surface cannot pause videos yet");
                        changed = true;
                    } else if wanted.is_none() && self.pause_unsupported.remove(output) {
                        changed = true;
                    }
                }
                Err(e) => {
                    tracing::warn!(output = %output, code = e.as_str(), "could not change the video pause");
                }
            }
        }
        changed
    }

    /// Pregunta a la superficie por los videos cuyo momento llegó. Si uno no se ve por algo
    /// que una copia arregla, sube un nivel (original → pantalla → ahorro) y lo vuelve a poner.
    fn run_checks(&mut self) {
        let now = Instant::now();
        let due: Vec<String> = self
            .checks
            .iter()
            .filter(|(t, _)| *t <= now)
            .map(|(_, o)| o.clone())
            .collect();
        self.checks.retain(|(t, _)| *t > now);
        let mut again = false;
        let mut changed = false;
        for output in due {
            if !self.videos.contains(&output) {
                continue;
            }
            let problem = self.surface.as_ref().and_then(|s| s.video_problem(&output));
            let before = match &problem {
                Some(p) => self.problems.insert(output.clone(), p.clone()),
                None => self.problems.remove(&output),
            };
            if before != problem {
                changed = true;
                self.note_pauses();
            }
            let Some(problem) = problem else {
                continue;
            };
            let Some(shown) = self.shown.get(&output).cloned() else {
                continue;
            };
            // La copia liviana de una regla ya es lo más liviano que hay.
            if !fixable_by_copy(&problem) || shown.light {
                continue;
            }
            let largest = self
                .surface
                .as_ref()
                .map(|s| s.outputs())
                .unwrap_or_default()
                .iter()
                .map(|o| o.pixel_size())
                .max_by_key(|s| u64::from(s.width) * u64::from(s.height))
                .unwrap_or(Size::new(1920, 1080));
            let key = (shown.folder.clone(), shown.version.clone());
            let fits = self.fits_saver.get(&key).copied().unwrap_or(false);
            let current = level_for(
                &self.video,
                &self.levels,
                &self.unneeded,
                &shown.folder,
                &shown.version,
                largest,
                fits,
            );
            let (start, cap) = self.video.saver.levels(self.video.no_real_gpu);
            let no_copy = self.copy_skipped.contains_key(&output);
            // Sin copia posible: a saltos es mejor que un color; si no se ve, el respaldo.
            if no_copy && problem == "video_too_slow" {
                continue;
            }
            // Un original que ya era de ahorro y no se ve pasa directo a la copia de ahorro.
            let next = if no_copy {
                Some(current)
            } else if current == CopyLevel::Original && start == CopyLevel::Saver {
                Some(CopyLevel::Saver)
            } else {
                current.next()
            };
            let Some(next) = next.filter(|n| *n <= cap) else {
                continue;
            };
            tracing::info!(output = %output, folder = %shown.folder, problem = %problem,
                from = ?current, to = ?next, "video does not play well here; using a compatible copy");
            if (no_copy || current == CopyLevel::Original) && problem != "video_too_slow" {
                self.unplayable.insert(key.clone());
            }
            self.levels.insert(key, next);
            // Todos los monitores con ese video se vuelven a poner.
            let same: Vec<String> = self
                .shown
                .iter()
                .filter(|(_, s)| s.folder == shown.folder)
                .map(|(o, _)| o.clone())
                .collect();
            for o in same {
                self.shown.remove(&o);
                self.checks.retain(|(_, c)| *c != o);
            }
            again = true;
        }
        if again {
            self.apply();
        } else if changed {
            self.send_outputs();
        }
    }

    fn list(&self) -> OutputsList {
        let outputs: Vec<OutputInfo> = self
            .surface
            .as_ref()
            .map(|s| s.outputs())
            .unwrap_or_default();
        let assignments = Self::assignments(&self.library);
        let all = assignments.iter().find(|a| a.output == ALL_OUTPUTS);
        let uses = {
            let lib = self.library.lock().unwrap_or_else(|p| p.into_inner());
            lib.playlist_uses().unwrap_or_default()
        };
        let released = {
            let lib = self.library.lock().unwrap_or_else(|p| p.into_inner());
            lib.released().unwrap_or_default()
        };
        let (surface, surface_available) = {
            let s = lock(&self.state);
            (s.surface.clone(), s.available)
        };
        let now = awake::now_ms();
        let pauses = PausesInfo {
            since_ms: now.saturating_sub(self.started),
            items: self
                .log
                .report(now)
                .into_iter()
                .map(|p| OutputPauses {
                    output: p.output,
                    now_ms: p.now,
                    reasons: p
                        .reasons
                        .into_iter()
                        .map(|(reason, ms)| PauseTotal {
                            reason: reason.as_str().to_string(),
                            ms,
                        })
                        .collect(),
                })
                .collect(),
        };
        OutputsList {
            pauses: Some(pauses),
            items: outputs
                .iter()
                .map(|o| {
                    let px = o.pixel_size();
                    let shown = self.shown.get(&o.name);
                    let video = self.videos.contains(&o.name);
                    // Sin quien dibuje no hay a quién preguntarle (y Plasma volvería a abrirse).
                    let ask = video && !self.away.contains(&o.name);
                    // Un video puesto puede no verse aunque la superficie lo aceptó.
                    let problem = shown.and_then(|s| s.problem.clone()).or_else(|| {
                        ask.then(|| self.surface.as_ref()?.video_problem(&o.name))
                            .flatten()
                    });
                    let hit = self.hits.get(&o.name);
                    let paused = self.paused.get(&o.name).copied().flatten().or_else(|| {
                        // KDE: el complemento pausa solo con una ventana encima, y lo avisa si puede.
                        ask.then(|| match self.over.get(&o.name) {
                            Some(told) => *told,
                            None => self.surface.as_ref()?.window_pause(&o.name),
                        })
                        .flatten()
                    });
                    OutputItem {
                        name: o.name.clone(),
                        description: o.description.clone(),
                        width: o.logical.width,
                        height: o.logical.height,
                        scale_percent: o.scale.percent(),
                        pixel_width: px.width,
                        pixel_height: px.height,
                        wallpaper: shown.map(|s| s.folder.clone()),
                        mode: shown.map(|s| s.mode.as_str().to_string()),
                        problem,
                        copy: self.copy_label.get(&o.name).cloned(),
                        copy_problem: self.copy_skipped.get(&o.name).map(|c| c.to_string()),
                        video,
                        copy_progress: self
                            .copying
                            .get(&o.name)
                            .and_then(|(p, _)| self.jobs.get(p).copied()),
                        paused: paused.map(|r| r.as_str().to_string()),
                        paused_app: hit
                            .filter(|_| paused == Some(PauseReason::App))
                            .and_then(|h| h.pause.clone().or_else(|| h.light.clone())),
                        light_app: hit
                            .filter(|_| self.light.contains_key(&o.name))
                            .and_then(|h| h.light.clone()),
                        pause_unsupported: self.pause_unsupported.contains(&o.name),
                        fps_copy: self.fps_copy.get(&o.name).copied(),
                        playlist: playlist_of(&assignments, &uses, &o.name),
                        released: released.iter().find(|r| r.output == o.name).map(|r| {
                            ReleasedInfo {
                                wallpaper: r.folder.clone(),
                                playlist: r.playlist,
                            }
                        }),
                        place: o.place.map(|p| OutputPlace {
                            x: p.x,
                            y: p.y,
                            width: p.width,
                            height: p.height,
                        }),
                        pause_time_problem: self
                            .surface
                            .as_ref()
                            .filter(|_| ask)
                            .and_then(|s| s.window_time_problem(&o.name))
                            .map(Into::into),
                    }
                })
                .collect(),
            surface,
            surface_available,
            all: all.and_then(|a| a.folder.clone()),
            all_mode: all.map(|a| a.mode.clone()),
            all_playlist: uses
                .iter()
                .find(|u| u.output == ALL_OUTPUTS)
                .map(|u| u.playlist),
        }
    }
}

/// La copia falló por algo de este equipo (falta `ffmpeg`, no hay espacio), no porque el video
/// esté dañado.
fn no_copy_here(code: &str) -> bool {
    matches!(code, "copy_unavailable" | "copy_failed")
}

/// ¿El video ya es como la copia de ahorro? Solo se lee cuando se empezaría por ella, y una
/// vez por versión del fondo.
fn fits_saver(
    video: &VideoOptions,
    cache: &mut HashMap<(String, String), bool>,
    infos: &mut HashMap<(String, String), Option<VideoInfo>>,
    folder: &str,
    version: &str,
    path: &Path,
) -> bool {
    let (start, _) = video.saver.levels(video.no_real_gpu);
    if start != CopyLevel::Saver {
        return false;
    }
    let key = (folder.to_string(), version.to_string());
    if let Some(f) = cache.get(&key) {
        return *f;
    }
    let info = video_info(video, infos, folder, version, path);
    let fits = info
        .as_ref()
        .is_some_and(|i| miraishin_core::copies::already_fits(i, &CopyTarget::SAVER));
    cache.insert(key, fits);
    fits
}

/// Cabecera del video (códec, tamaño, cuadros), leída una vez por versión del fondo.
fn video_info(
    video: &VideoOptions,
    cache: &mut HashMap<(String, String), Option<VideoInfo>>,
    folder: &str,
    version: &str,
    path: &Path,
) -> Option<VideoInfo> {
    let key = (folder.to_string(), version.to_string());
    if let Some(i) = cache.get(&key) {
        return i.clone();
    }
    let info = copies::probe(video.ffmpeg.as_deref(), path);
    tracing::info!(folder = %folder, info = ?info, "video header read");
    cache.insert(key, info.clone());
    info
}

/// Nivel con que se muestra un video: el de inicio según el ajuste y la GPU, lo que ya subió
/// en esta sesión, o una copia que ya existe de antes y no está en `unneeded` (sin pasar del
/// máximo). Si se
/// empezaría por la copia de ahorro pero el video ya es así (`fits_saver`), el original.
fn level_for(
    video: &VideoOptions,
    levels: &HashMap<(String, String), CopyLevel>,
    unneeded: &HashSet<PathBuf>,
    folder: &str,
    version: &str,
    largest: Size,
    fits_saver: bool,
) -> CopyLevel {
    let (mut start, cap) = video.saver.levels(video.no_real_gpu);
    let raised = levels
        .get(&(folder.to_string(), version.to_string()))
        .copied();
    if start == CopyLevel::Saver && fits_saver && raised.is_none() {
        start = CopyLevel::Original;
    }
    let mut level = raised.unwrap_or(start).max(start);
    for l in [CopyLevel::Screen, CopyLevel::Saver] {
        if l > level
            && l <= cap
            && l.target(largest).is_some_and(|t| {
                let copy = copies::copy_path(&video.copies_dir, folder, version, &t);
                !unneeded.contains(&copy) && copy.is_file()
            })
        {
            level = l;
        }
    }
    level.min(cap)
}

/// Crea una copia en un hilo aparte; avisa el avance y el final por el canal del hilo.
fn start_copy(
    video: &VideoOptions,
    tx: &mpsc::Sender<Msg>,
    input: &Path,
    output: &Path,
    target: CopyTarget,
    folder: &str,
    // Solo las de las reglas por app: al ponerlo en `true`, se deja a medias.
    cancel: Option<Arc<AtomicBool>>,
) {
    copies::prepare_folder(&video.copies_dir, folder, &[], cancel.is_some());
    let (fail_tx, fail_path) = (tx.clone(), output.to_path_buf());
    let (ffmpeg, input, output, tx) = (
        video.ffmpeg.clone(),
        input.to_path_buf(),
        output.to_path_buf(),
        tx.clone(),
    );
    let spawned = std::thread::Builder::new()
        .name("video-copy".into())
        .spawn(move || {
            let mut last = None;
            let result = copies::make_copy(
                ffmpeg.as_deref(),
                &input,
                &output,
                &target,
                cancel.as_deref(),
                |p| {
                    if last != Some(p) {
                        last = Some(p);
                        let _ = tx.send(Msg::CopyProgress(output.clone(), p));
                    }
                },
            );
            let _ = tx.send(Msg::CopyDone(output, result));
        });
    if spawned.is_err() {
        let _ = fail_tx.send(Msg::CopyDone(fail_path, Err("copy_failed")));
    }
}

/// Qué va en un monitor: lo suyo si tiene, si no lo de «todos». `None` = sin fondo.
pub fn resolve(assignments: &[Assignment], output: &str) -> Option<(String, FitMode)> {
    let own = assignments.iter().find(|a| a.output == output);
    let chosen = own.or_else(|| assignments.iter().find(|a| a.output == ALL_OUTPUTS))?;
    let folder = chosen.folder.clone()?;
    Some((folder, FitMode::parse(&chosen.mode).unwrap_or_default()))
}

/// La lista que cambia el fondo de un monitor: la suya, o la de todos si no tiene nada propio.
fn playlist_of(assignments: &[Assignment], uses: &[PlaylistUse], output: &str) -> Option<i64> {
    let of = |name: &str| uses.iter().find(|u| u.output == name).map(|u| u.playlist);
    if assignments.iter().any(|a| a.output == output) {
        of(output)
    } else {
        of(output).or_else(|| of(ALL_OUTPUTS))
    }
}

/// Archivo de un fondo según su tipo.
enum Source {
    Image(PathBuf),
    Video(PathBuf),
}

/// Versión y archivo de un fondo, o el código de por qué no se puede mostrar.
fn lookup(
    library: &Arc<Mutex<Library>>,
    wallpapers_dir: &std::path::Path,
    folder: &str,
) -> (String, Result<Source, String>) {
    let lib = library.lock().unwrap_or_else(|p| p.into_inner());
    let row = match lib.get(folder) {
        Ok(Some(r)) => r,
        Ok(None) => return (String::new(), Err("wallpaper_not_found".into())),
        Err(_) => return (String::new(), Err("internal".into())),
    };
    let version = row.updated_at.clone();
    if !row.valid {
        return (version, Err("wallpaper_invalid".into()));
    }
    let Some(file) = row.file else {
        return (version, Err("wallpaper_invalid".into()));
    };
    let path = wallpapers_dir.join(folder).join(file);
    match row.kind.as_deref() {
        Some("image") => (version, Ok(Source::Image(path))),
        Some("video") => (version, Ok(Source::Video(path))),
        _ => (version, Err("wallpaper_kind_unsupported".into())),
    }
}

/// La superficie de este escritorio, si hay. Los códigos los explica `ctl` (fase 1.6).
/// `data_dir`: carpeta de datos de la app (en KDE ahí van los cuadros que lee Plasma).
pub fn auto_surface(data_dir: PathBuf) -> SurfaceFactory {
    Box::new(move |sink| {
        #[cfg(target_os = "linux")]
        {
            let desktop = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
            // En KDE, layer-shell tapa los íconos (prueba del 2026-10-30): ahí el fondo va por
            // el complemento de Plasma.
            if desktop.split(':').any(|d| d.eq_ignore_ascii_case("KDE")) {
                return miraishin_surface_plasma::PlasmaSurface::connect(
                    sink,
                    data_dir.join("plasma"),
                )
                .map(|s| (Box::new(s) as Box<dyn Surface>, "plasma"));
            }
            miraishin_surface_wayland::WaylandSurface::connect(sink)
                .map(|s| (Box::new(s) as Box<dyn Surface>, "layer_shell"))
                .map_err(|e| e.as_str().to_string())
        }
        #[cfg(windows)]
        {
            let _ = &data_dir;
            miraishin_surface_windows::WindowsSurface::connect(sink)
                .map(|s| {
                    let name = s.surface_name();
                    (Box::new(s) as Box<dyn Surface>, name)
                })
                .map_err(|e| e.as_str().to_string())
        }
        #[cfg(not(any(target_os = "linux", windows)))]
        {
            let _ = (sink, &data_dir);
            Err("platform_pending".into())
        }
    })
}

fn lock(state: &Mutex<State>) -> std::sync::MutexGuard<'_, State> {
    state.lock().unwrap_or_else(|p| p.into_inner())
}

fn sink(tx: &mpsc::Sender<Msg>) -> EventSink {
    let tx = tx.clone();
    Box::new(move |e| {
        let _ = tx.send(Msg::Surface(e));
    })
}

/// Si puede arreglarse solo: el escritorio todavía se está abriendo.
fn worth_waiting(code: &str) -> bool {
    matches!(code, "kde_plasma_unavailable" | "windows_no_desktop")
}

fn insist<T>(
    patience: Duration,
    pause: Duration,
    mut connect: impl FnMut() -> Result<T, String>,
) -> Result<T, String> {
    let start = Instant::now();
    loop {
        std::thread::sleep(pause);
        match connect() {
            Err(code) if worth_waiting(&code) && start.elapsed() < patience => {}
            other => return other,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn a(output: &str, folder: Option<&str>, mode: &str) -> Assignment {
        Assignment {
            output: output.into(),
            folder: folder.map(Into::into),
            mode: mode.into(),
        }
    }

    #[test]
    fn lo_del_monitor_gana_a_todos() {
        let list = [
            a("*", Some("lluvia"), "fill"),
            a("DP-1", Some("mar"), "fit"),
        ];
        assert_eq!(resolve(&list, "DP-1"), Some(("mar".into(), FitMode::Fit)));
        assert_eq!(
            resolve(&list, "HDMI-A-1"),
            Some(("lluvia".into(), FitMode::Fill))
        );
    }

    #[test]
    fn al_arrancar_con_la_sesion_espera_al_escritorio() {
        let tries = std::cell::Cell::new(0);
        let run = |code: &'static str, ready_at: u32, patience| {
            tries.set(0);
            insist(patience, Duration::ZERO, || {
                tries.set(tries.get() + 1);
                if tries.get() < ready_at {
                    Err(code.to_string())
                } else {
                    Ok(())
                }
            })
        };
        let long = Duration::from_secs(60);
        assert_eq!(run("kde_plasma_unavailable", 3, long), Ok(()));
        assert_eq!(tries.get(), 3);
        // Lo que no se arregla esperando se dice enseguida.
        assert_eq!(run("no_wayland", 3, long), Err("no_wayland".into()));
        assert_eq!(tries.get(), 1);
        assert!(run("kde_plasma_unavailable", 3, Duration::ZERO).is_err());
    }

    #[test]
    fn sin_fondo() {
        assert_eq!(resolve(&[], "DP-1"), None);
        let list = [a("*", Some("lluvia"), "fill"), a("DP-1", None, "fill")];
        assert_eq!(resolve(&list, "DP-1"), None);
    }

    #[test]
    fn modo_desconocido_usa_rellenar() {
        let list = [a("*", Some("lluvia"), "zoom")];
        assert_eq!(resolve(&list, "X"), Some(("lluvia".into(), FitMode::Fill)));
    }
}
