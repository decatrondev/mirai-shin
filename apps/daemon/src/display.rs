//! Fondos en pantalla (fase 1.5): lo elegido en la biblioteca → un cuadro por monitor.
//! Los videos (fase 2) no pasan por aquí cuadro a cuadro: se le entrega el archivo a la
//! superficie, que lo reproduce.
//!
//! Corre en su propio hilo, porque decodificar y escalar una imagen tarda (hasta ~1 s con
//! una foto grande) y no debe frenar las respuestas del IPC. Habla con el resto por canales.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use miraishin_core::copies::{fixable_by_copy, CopyLevel, CopyTarget, VideoInfo, VideoSaver};
use miraishin_core::fit::FitMode;
use miraishin_core::pause::{self, OutputSignals, PauseReason, PauseSettings, SystemSignals};
use miraishin_core::playback::{self, PlaybackSettings};
use miraishin_core::surface::Size;
use miraishin_core::surface::{EventSink, Frame, OutputInfo, Surface, SurfaceError, SurfaceEvent};
use miraishin_ipc::{events, Event, OutputItem, OutputPlace, OutputsList};
use miraishin_render_image as render;
use miraishin_store::{Assignment, Library, PlaylistUse, ALL_OUTPUTS};
use serde_json::json;
use tokio::sync::{broadcast, oneshot, watch};

use crate::copies;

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
}

impl VideoOptions {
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
}

/// Lo que se sabe de la superficie. Cambia una sola vez: si al arrancar hubo que esperar al
/// escritorio.
#[derive(Debug, Clone, Default)]
struct State {
    /// La forma usada, o el código de por qué no hay.
    surface: String,
    available: bool,
    /// Sabe cambiar velocidad y brillo (fase 3.5).
    playback_supported: bool,
    /// El límite de cuadros lo hace el daemon con una copia del video (KDE).
    fps_by_copy: bool,
}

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
        pause: PauseSettings,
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
            videos: HashSet::new(),
            known: Vec::new(),
            first: true,
            pause_settings: pause,
            system: SystemSignals::default(),
            manual: HashSet::new(),
            signals: HashMap::new(),
            paused: HashMap::new(),
            pause_unsupported: HashSet::new(),
            playback,
            infos: HashMap::new(),
            fps_copy: HashMap::new(),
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
    // ---- Velocidad, brillo y límite de cuadros (fase 3.5)
    playback: PlaybackSettings,
    /// Cabecera de cada video (carpeta, versión), leída una vez con `ffmpeg`.
    infos: HashMap<(String, String), Option<VideoInfo>>,
    /// Monitores cuya copia (hecha o en curso) es por el límite, y a cuántos cuadros.
    fps_copy: HashMap<String, u32>,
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
                };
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
    }

    fn run(mut self, rx: mpsc::Receiver<Msg>) {
        loop {
            let next = self.checks.iter().map(|c| c.0).chain(self.forget_at).min();
            let msg = match next {
                Some(due) => match rx.recv_timeout(due.saturating_duration_since(Instant::now())) {
                    Ok(m) => m,
                    Err(mpsc::RecvTimeoutError::Timeout) => {
                        self.run_checks();
                        if self.forget_at.is_some_and(|at| at <= Instant::now()) {
                            self.forget_copies();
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
                Msg::Surface(SurfaceEvent::Covered {
                    output,
                    fullscreen,
                    maximized,
                }) => {
                    let s = self.signals.entry(output.clone()).or_default();
                    if (s.fullscreen, s.maximized) != (fullscreen, maximized) {
                        s.fullscreen = fullscreen;
                        s.maximized = maximized;
                        tracing::debug!(output = %output, fullscreen, maximized, "windows over the wallpaper");
                        if self.update_pause() {
                            self.send_outputs();
                        }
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
                    let _ = reply.send(self.list());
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
                    match result {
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
                Msg::Saver(saver, reply) => {
                    tracing::info!(saver = saver.as_str(), "video copies setting");
                    let starts_small =
                        |s: VideoSaver| s.levels(self.video.no_real_gpu).0 == CopyLevel::Saver;
                    let (before, now) = (starts_small(self.video.saver), starts_small(saver));
                    self.video.saver = saver;
                    if now {
                        self.unneeded.clear();
                        self.forget_at = None;
                    } else if before {
                        self.unneeded = copies::saver_copies(&self.video.copies_dir)
                            .into_iter()
                            .chain(self.jobs.keys().filter(|p| copies::is_saver(p)).cloned())
                            .collect();
                        self.forget_at = Some(Instant::now() + FORGET_AFTER);
                    }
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
        let jobs = &self.jobs;
        self.unneeded.retain(|p| {
            if has(&wanted, p) {
                return false;
            }
            has(&waiting, p)
                || jobs.contains_key(p)
                || std::fs::remove_file(p).is_err_and(|e| e.kind() != std::io::ErrorKind::NotFound)
        });
        self.forget_at = (!self.unneeded.is_empty()).then(|| Instant::now() + FORGET_AFTER);
    }

    /// Quita los fondos sin tocar lo elegido: la próxima vez vuelven.
    fn clear_all(&mut self) {
        let Some(surface) = self.surface.as_mut() else {
            return;
        };
        for o in surface.outputs() {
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

    fn apply(&mut self) {
        let assignments = Self::assignments(&self.library);
        let Some(surface) = self.surface.as_mut() else {
            return;
        };
        let outputs = surface.outputs();
        let largest = outputs
            .iter()
            .map(|o| o.pixel_size())
            .max_by_key(|s| u64::from(s.width) * u64::from(s.height))
            .unwrap_or(Size::new(1920, 1080));
        // Uno nuevo, uno menos o cambiado de lugar: quien los dibuja tiene que saberlo.
        let mut changed = self.known != outputs;
        self.known = outputs.clone();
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
                if self.shown.remove(&output.name).is_some() || self.first {
                    let _ = surface.clear(&output.name);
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
                    if target != base {
                        self.fps_copy.insert(output.name.clone(), limit);
                    }
                    // Si la copia no se puede hacer, se intenta con el original, salvo que ya se
                    // haya visto que este equipo no lo reproduce.
                    let hopeless = self
                        .unplayable
                        .contains(&(folder.clone(), key.version.clone()));
                    let mut skipped = None;
                    let play = match target {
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
                                    start_copy(&self.video, &self.tx, &path, &cp, t, &folder);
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
                                    mode = mode.as_str(), copy = ?label, "video wallpaper shown");
                                    // Recién puesto: la pausa se vuelve a pedir abajo.
                                    self.paused.remove(&output.name);
                                    self.shown.insert(output.name.clone(), key);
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

    /// Pide a la superficie la pausa que corresponde en cada monitor con video. Devuelve si
    /// cambió algo que `outputs` muestra.
    fn update_pause(&mut self) -> bool {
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
            changed |= before != problem;
            let Some(problem) = problem else {
                continue;
            };
            let Some(shown) = self.shown.get(&output).cloned() else {
                continue;
            };
            if !fixable_by_copy(&problem) {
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
        let (surface, surface_available) = {
            let s = lock(&self.state);
            (s.surface.clone(), s.available)
        };
        OutputsList {
            items: outputs
                .iter()
                .map(|o| {
                    let px = o.pixel_size();
                    let shown = self.shown.get(&o.name);
                    // Un video puesto puede no verse aunque la superficie lo aceptó.
                    let problem = shown.and_then(|s| s.problem.clone()).or_else(|| {
                        self.videos
                            .contains(&o.name)
                            .then(|| self.surface.as_ref()?.video_problem(&o.name))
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
                        video: self.videos.contains(&o.name),
                        copy_progress: self
                            .copying
                            .get(&o.name)
                            .and_then(|(p, _)| self.jobs.get(p).copied()),
                        paused: self
                            .paused
                            .get(&o.name)
                            .copied()
                            .flatten()
                            .or_else(|| {
                                // KDE: el complemento pausa solo con una ventana encima.
                                self.videos
                                    .contains(&o.name)
                                    .then(|| self.surface.as_ref()?.window_pause(&o.name))
                                    .flatten()
                            })
                            .map(|r| r.as_str().to_string()),
                        pause_unsupported: self.pause_unsupported.contains(&o.name),
                        fps_copy: self.fps_copy.get(&o.name).copied(),
                        playlist: playlist_of(&assignments, &uses, &o.name),
                        place: o.place.map(|p| OutputPlace {
                            x: p.x,
                            y: p.y,
                            width: p.width,
                            height: p.height,
                        }),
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
) {
    copies::prepare_folder(&video.copies_dir, folder, &[]);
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
            let result = copies::make_copy(ffmpeg.as_deref(), &input, &output, &target, |p| {
                if last != Some(p) {
                    last = Some(p);
                    let _ = tx.send(Msg::CopyProgress(output.clone(), p));
                }
            });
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
