//! Fondos por monitor con una superficie falsa en memoria (sin pantalla ni Wayland).

use miraishin_core::fit::FitMode;
use miraishin_core::pause::Cover;
use miraishin_core::playback::PlaybackSettings;
use miraishin_core::rules::AppWindow;
use miraishin_core::surface::{
    check_frame, EventSink, Frame, OutputInfo, Place, Scale, Size, Surface, SurfaceError,
    SurfaceEvent, WindowSupport,
};
use miraishin_daemon::display::{SurfaceFactory, FALLBACK};
use miraishin_daemon::{run, RunConfig};
use miraishin_ipc::{codes, events, methods, CallError, Client, Endpoint};
use miraishin_store::Paths;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::Duration;

#[derive(Default)]
struct Screen {
    outputs: Vec<OutputInfo>,
    frames: HashMap<String, Frame>,
    /// Videos en reproducción (solo si `plays_video`).
    videos: HashMap<String, (std::path::PathBuf, FitMode)>,
    plays_video: bool,
    /// Lo que la superficie sabe después de `show_video` (en KDE lo informa Plasma).
    video_problems: HashMap<String, String>,
    /// Todo lo que se mandó a reproducir, en orden.
    history: Vec<String>,
    /// Sabe pausar (fase 3) y monitores con el video en pausa.
    pauses: bool,
    paused: HashSet<String>,
    /// Lo que la superficie pausa sola (KDE, fase 3.3) y los ajustes que recibió.
    window_pauses: HashMap<String, miraishin_core::pause::PauseReason>,
    /// Por qué no avisa cuánto duran (fase 4.14).
    window_time: Option<&'static str>,
    window_rules: Option<miraishin_core::pause::PauseSettings>,
    /// Sabe velocidad, brillo y límite (fase 3.5), lo último que recibió, y si el límite lo
    /// tiene que hacer el daemon con una copia (como KDE).
    knows_playback: bool,
    playback: Option<PlaybackSettings>,
    fps_by_copy: bool,
    /// Reglas por app (fase 4.11): por qué no hay, si se están mirando las ventanas, y si el
    /// daemon avisó que se va sin quitar los fondos.
    no_rules: Option<&'static str>,
    watching: bool,
    released: bool,
    /// Los monitores que se pidió limpiar.
    cleared: Vec<String>,
    /// Monitores donde se ve otra actividad de KDE, y los que se pidió tomar igual.
    elsewhere: HashSet<String>,
    claimed: Vec<String>,
    /// Monitores donde alguien puso otro fondo desde el escritorio (KDE).
    taken: HashSet<String>,
    sink: Option<EventSink>,
}

type Shared = Arc<Mutex<Screen>>;

impl Screen {
    /// Lo que puso la persona solo se tapa si el daemon ya soltó el monitor: entonces es porque
    /// volvieron a elegir algo en la app.
    fn put(&mut self, output: &str) {
        let ours = self.frames.contains_key(output) || self.videos.contains_key(output);
        assert!(
            !(self.taken.remove(output) && ours),
            "{output}: tapó el fondo de la persona"
        );
    }
}

struct FakeSurface(Shared);

impl Surface for FakeSurface {
    fn outputs(&self) -> Vec<OutputInfo> {
        self.0.lock().unwrap().outputs.clone()
    }
    fn show(&mut self, output: &str, frame: Frame) -> Result<(), SurfaceError> {
        let mut s = self.0.lock().unwrap();
        let o = s
            .outputs
            .iter()
            .find(|o| o.name == output)
            .cloned()
            .ok_or(SurfaceError::UnknownOutput)?;
        check_frame(&o, &frame)?;
        s.put(output);
        s.videos.remove(output);
        s.frames.insert(output.into(), frame);
        Ok(())
    }
    fn show_video(
        &mut self,
        output: &str,
        video: &std::path::Path,
        mode: FitMode,
    ) -> Result<(), SurfaceError> {
        let mut s = self.0.lock().unwrap();
        if !s.plays_video {
            return Err(SurfaceError::VideoUnsupported);
        }
        if !s.outputs.iter().any(|o| o.name == output) {
            return Err(SurfaceError::UnknownOutput);
        }
        s.put(output);
        s.frames.remove(output);
        // Un video recién puesto arranca reproduciéndose.
        s.paused.remove(output);
        s.history.push(video.to_string_lossy().into_owned());
        s.videos.insert(output.into(), (video.to_path_buf(), mode));
        Ok(())
    }
    fn video_problem(&self, output: &str) -> Option<String> {
        self.0.lock().unwrap().video_problems.get(output).cloned()
    }
    fn set_paused(&mut self, output: &str, paused: bool) -> Result<(), SurfaceError> {
        let mut s = self.0.lock().unwrap();
        if !s.pauses {
            return Err(SurfaceError::PauseUnsupported);
        }
        if paused {
            s.paused.insert(output.into());
        } else {
            s.paused.remove(output);
        }
        Ok(())
    }
    fn set_window_rules(&mut self, settings: &miraishin_core::pause::PauseSettings) {
        self.0.lock().unwrap().window_rules = Some(*settings);
    }
    fn window_support(&self) -> WindowSupport {
        WindowSupport {
            rules: self.0.lock().unwrap().no_rules,
            active: true,
            covering: true,
            ..WindowSupport::default()
        }
    }
    fn watch_apps(&mut self, on: bool) -> Result<(), &'static str> {
        let mut s = self.0.lock().unwrap();
        s.watching = on;
        s.no_rules.filter(|_| on).map_or(Ok(()), Err)
    }
    fn release(&mut self) {
        self.0.lock().unwrap().released = true;
    }
    fn still_ours(&mut self, output: &str) -> Option<bool> {
        Some(!self.0.lock().unwrap().taken.contains(output))
    }
    fn claim(&mut self, output: &str) -> bool {
        let mut s = self.0.lock().unwrap();
        let hidden = s.elsewhere.remove(output);
        if hidden {
            s.claimed.push(output.into());
        }
        hidden
    }
    fn let_go(&mut self, output: &str) {
        let mut s = self.0.lock().unwrap();
        s.frames.remove(output);
        s.videos.remove(output);
    }
    fn window_pause(&self, output: &str) -> Option<miraishin_core::pause::PauseReason> {
        self.0.lock().unwrap().window_pauses.get(output).copied()
    }
    fn window_time_problem(&self, _: &str) -> Option<&'static str> {
        self.0.lock().unwrap().window_time
    }
    fn set_playback(&mut self, playback: &PlaybackSettings) -> Result<(), SurfaceError> {
        let mut s = self.0.lock().unwrap();
        if !s.knows_playback {
            return Err(SurfaceError::PlaybackUnsupported);
        }
        s.playback = Some(*playback);
        Ok(())
    }
    fn fps_limit_by_copy(&self) -> bool {
        self.0.lock().unwrap().fps_by_copy
    }
    fn clear(&mut self, output: &str) -> Result<(), SurfaceError> {
        let mut s = self.0.lock().unwrap();
        s.cleared.push(output.into());
        s.frames.remove(output);
        s.videos.remove(output);
        Ok(())
    }
}

fn out(name: &str, w: u32, h: u32, scale: u32) -> OutputInfo {
    OutputInfo {
        name: name.into(),
        description: format!("Monitor {name}"),
        logical: Size::new(w, h),
        scale: Scale(scale),
        place: None,
    }
}

fn factory(screen: Shared) -> SurfaceFactory {
    Box::new(move |sink| {
        screen.lock().unwrap().sink = Some(sink);
        Ok((
            Box::new(FakeSurface(screen.clone())) as Box<dyn Surface>,
            "fake",
        ))
    })
}

fn endpoint(dir: &std::path::Path) -> Endpoint {
    #[cfg(unix)]
    {
        Endpoint::Unix(dir.join("run/daemon.sock"))
    }
    #[cfg(windows)]
    {
        let _ = dir;
        let n = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        Endpoint::Pipe(format!(
            r"\\.\pipe\miraishin-display-test-{}-{n}",
            std::process::id()
        ))
    }
}

async fn connect(ep: &Endpoint) -> Client {
    for _ in 0..100 {
        if let Ok(c) = Client::connect(ep).await {
            return c;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("el daemon no arrancó");
}

fn image_wallpaper(dir: &std::path::Path, folder: &str, rgba: [u8; 4]) {
    let f = dir.join(folder);
    std::fs::create_dir_all(&f).unwrap();
    image::RgbaImage::from_pixel(20, 10, image::Rgba(rgba))
        .save(f.join("a.png"))
        .unwrap();
    std::fs::write(
        f.join("manifest.json"),
        format!(r#"{{"schema_version":1,"id":"{folder}","type":"image","file":"a.png","title":"{folder}"}}"#),
    )
    .unwrap();
}

fn video_wallpaper(dir: &std::path::Path, folder: &str) {
    let f = dir.join(folder);
    std::fs::create_dir_all(&f).unwrap();
    std::fs::write(f.join("v.mp4"), b"x").unwrap();
    std::fs::write(
        f.join("manifest.json"),
        format!(r#"{{"schema_version":1,"id":"{folder}","type":"video","file":"v.mp4","title":"{folder}"}}"#),
    )
    .unwrap();
}

fn color(screen: &Shared, output: &str) -> Option<[u8; 4]> {
    let s = screen.lock().unwrap();
    let f = s.frames.get(output)?;
    // El centro: con «ajustar» las orillas son del color de fondo.
    let i = (((f.size.height / 2) * f.size.width + f.size.width / 2) * 4) as usize;
    Some(f.rgba[i..i + 4].try_into().unwrap())
}

fn code(r: Result<Value, CallError>) -> String {
    match r {
        Err(CallError::Rpc(e)) => e.code,
        other => panic!("se esperaba un error: {other:?}"),
    }
}

async fn wait_for(mut f: impl FnMut() -> bool) {
    for _ in 0..200 {
        if f() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("no pasó a tiempo");
}

const RED: [u8; 4] = [255, 0, 0, 255];
const BLUE: [u8; 4] = [0, 0, 255, 255];

fn start(paths: &Paths, ep: &Endpoint, screen: &Shared) -> tokio::task::JoinHandle<()> {
    start_with(paths, ep, screen, test_video_env())
}

fn start_with(
    paths: &Paths,
    ep: &Endpoint,
    screen: &Shared,
    env: miraishin_daemon::VideoEnv,
) -> tokio::task::JoinHandle<()> {
    start_full(
        paths,
        ep,
        screen,
        env,
        miraishin_daemon::power::none(),
        miraishin_daemon::session::none(),
    )
}

fn start_full(
    paths: &Paths,
    ep: &Endpoint,
    screen: &Shared,
    env: miraishin_daemon::VideoEnv,
    power: miraishin_daemon::power::PowerFactory,
    session: miraishin_daemon::session::SessionFactory,
) -> tokio::task::JoinHandle<()> {
    let config = RunConfig {
        paths: paths.clone(),
        endpoint: ep.clone(),
        init_logging: false,
        console_logs: false,
        desktop_patience: Duration::ZERO,
        surface: Some(factory(screen.clone())),
        video_env: Some(env),
        power: Some(power),
        session: Some(session),
        program: env!("CARGO_BIN_EXE_miraishin-daemon").into(),
        autostart: miraishin_daemon::autostart::Place::Nowhere,
        stats: None,
        tray: "no-hay-icono".into(),
        example: "no-hay-ejemplo".into(),
    };
    tokio::spawn(async move {
        run(config).await.unwrap();
    })
}

async fn stop(mut c: Client, task: tokio::task::JoinHandle<()>) {
    c.call(methods::SHUTDOWN, Value::Null).await.unwrap();
    // En Windows el nombre del pipe sigue tomado mientras un cliente lo tenga abierto: un
    // daemon nuevo daría `AlreadyRunning`. Se cierra antes de esperar al viejo.
    drop(c);
    tokio::time::timeout(Duration::from_secs(5), task)
        .await
        .unwrap()
        .unwrap();
}

#[tokio::test]
async fn fondos_por_monitor() {
    let t = tempfile::tempdir().unwrap();
    let paths = Paths::under(t.path());
    let ep = endpoint(t.path());
    let wall = paths.default_wallpapers_dir();
    image_wallpaper(&wall, "rojo", RED);
    image_wallpaper(&wall, "azul", BLUE);
    let roto = wall.join("roto");
    std::fs::create_dir_all(&roto).unwrap();
    std::fs::write(roto.join("manifest.json"), r#"{"schema_version":1}"#).unwrap();

    let screen: Shared = Arc::new(Mutex::new(Screen {
        outputs: vec![out("DP-1", 100, 50, 120), out("HDMI-A-1", 40, 40, 240)],
        ..Screen::default()
    }));
    let task = start(&paths, &ep, &screen);
    let mut c = connect(&ep).await;

    let status = c.call(methods::STATUS, Value::Null).await.unwrap();
    assert_eq!(status["surface"], json!("fake"));
    assert_eq!(status["surface_available"], json!(true));

    let list = c.call(methods::OUTPUTS_LIST, Value::Null).await.unwrap();
    assert_eq!(list["items"].as_array().unwrap().len(), 2);
    assert_eq!(list["items"][1]["pixel_width"], json!(80));
    assert_eq!(list["items"][1]["scale_percent"], json!(200));
    assert_eq!(list["items"][0]["wallpaper"], Value::Null);

    // Uno para todos.
    let r = c
        .call(methods::WALLPAPER_SET, json!({"folder": "rojo"}))
        .await
        .unwrap();
    assert_eq!(r["all"], json!("rojo"));
    assert_eq!(color(&screen, "DP-1"), Some(RED));
    assert_eq!(color(&screen, "HDMI-A-1"), Some(RED));
    {
        let s = screen.lock().unwrap();
        assert_eq!(s.frames["HDMI-A-1"].size, Size::new(80, 80));
    }
    assert_eq!(c.next_event().await.unwrap().event, events::OUTPUTS_CHANGED);

    // Uno distinto en un monitor.
    let r = c
        .call(
            methods::WALLPAPER_SET,
            json!({"folder": "azul", "output": "HDMI-A-1", "mode": "fit"}),
        )
        .await
        .unwrap();
    assert_eq!(r["items"][1]["wallpaper"], json!("azul"));
    assert_eq!(r["items"][1]["mode"], json!("fit"));
    assert_eq!(color(&screen, "HDMI-A-1"), Some(BLUE));
    assert_eq!(color(&screen, "DP-1"), Some(RED));

    // Errores con código, sin cambiar lo que se ve.
    let set = |p: Value| (methods::WALLPAPER_SET, p);
    for (params, expected) in [
        (json!({"folder": "nada"}), codes::WALLPAPER_NOT_FOUND),
        (json!({"folder": "roto"}), codes::WALLPAPER_INVALID),
        (
            json!({"folder": "rojo", "output": "DP-9"}),
            codes::UNKNOWN_OUTPUT,
        ),
        (
            json!({"folder": "rojo", "mode": "zoom"}),
            codes::INVALID_MODE,
        ),
        (json!({"carpeta": "rojo"}), codes::INVALID_PARAMS),
    ] {
        let (m, p) = set(params);
        assert_eq!(code(c.call(m, p).await), expected);
    }
    assert_eq!(color(&screen, "HDMI-A-1"), Some(BLUE));

    // Quitar en un monitor: ese queda sin fondo, el otro sigue.
    c.call(methods::WALLPAPER_CLEAR, json!({"output": "HDMI-A-1"}))
        .await
        .unwrap();
    assert_eq!(color(&screen, "HDMI-A-1"), None);
    assert_eq!(color(&screen, "DP-1"), Some(RED));

    // Un monitor nuevo recibe el de «todos».
    {
        let mut s = screen.lock().unwrap();
        let o = out("DP-2", 30, 20, 120);
        s.outputs.push(o.clone());
        (s.sink.as_mut().unwrap())(SurfaceEvent::OutputAdded(o));
    }
    wait_for(|| color(&screen, "DP-2") == Some(RED)).await;

    // El archivo desaparece: rescan → ese fondo queda inválido → color de respaldo y código.
    std::fs::remove_file(wall.join("rojo/a.png")).unwrap();
    c.call(methods::LIBRARY_RESCAN, Value::Null).await.unwrap();
    wait_for(|| color(&screen, "DP-1") == Some(FALLBACK)).await;
    let list = c.call(methods::OUTPUTS_LIST, Value::Null).await.unwrap();
    assert_eq!(list["items"][0]["problem"], json!("wallpaper_invalid"));

    stop(c, task).await;
}

#[tokio::test]
async fn encuadre_y_lugar_de_los_monitores() {
    let t = tempfile::tempdir().unwrap();
    let paths = Paths::under(t.path());
    let ep = endpoint(t.path());
    image_wallpaper(&paths.default_wallpapers_dir(), "rojo", RED);
    let at = |mut o: OutputInfo, x: i32| {
        o.place = Some(Place {
            x,
            y: -40,
            width: o.logical.width,
            height: o.logical.height,
        });
        o
    };
    let screen: Shared = Arc::new(Mutex::new(Screen {
        outputs: vec![at(out("DP-1", 40, 40, 120), 0), out("DP-2", 40, 40, 120)],
        ..Screen::default()
    }));
    let task = start(&paths, &ep, &screen);
    let mut c = connect(&ep).await;

    let list = c.call(methods::OUTPUTS_LIST, Value::Null).await.unwrap();
    assert_eq!(
        list["items"][0]["place"],
        json!({"x": 0, "y": -40, "width": 40, "height": 40})
    );
    assert_eq!(list["items"][1]["place"], Value::Null, "no se sabe");

    let mode = |mode: &str, output: Option<&str>| json!({"mode": mode, "output": output});
    let r = c.call(methods::WALLPAPER_MODE, mode("fit", None)).await;
    assert_eq!(code(r), codes::WALLPAPER_NOT_FOUND, "nada elegido");
    c.call(methods::WALLPAPER_SET, json!({"folder": "rojo"}))
        .await
        .unwrap();
    for (params, want) in [
        (mode("zoom", None), codes::INVALID_MODE),
        (mode("fit", Some("DP-9")), codes::UNKNOWN_OUTPUT),
    ] {
        assert_eq!(code(c.call(methods::WALLPAPER_MODE, params).await), want);
    }

    // «Ajustar» deja orillas arriba y abajo, solo en ese monitor.
    let corner = |o: &str| -> [u8; 4] {
        screen.lock().unwrap().frames[o].rgba[..4]
            .try_into()
            .unwrap()
    };
    let r = c
        .call(methods::WALLPAPER_MODE, mode("fit", Some("DP-2")))
        .await
        .unwrap();
    assert_eq!(
        (&r["items"][0]["mode"], &r["items"][1]["mode"]),
        (&json!("fill"), &json!("fit"))
    );
    assert_eq!((corner("DP-1"), corner("DP-2")), (RED, FALLBACK));
    assert_eq!(color(&screen, "DP-2"), Some(RED));

    // Moverlo de lugar no lo vuelve a dibujar, pero se avisa.
    while tokio::time::timeout(Duration::from_millis(200), c.next_event())
        .await
        .is_ok()
    {}
    {
        let mut s = screen.lock().unwrap();
        let o = at(out("DP-2", 40, 40, 120), 40);
        s.outputs[1] = o.clone();
        (s.sink.as_mut().unwrap())(SurfaceEvent::OutputChanged(o));
    }
    let e = tokio::time::timeout(Duration::from_secs(5), c.next_event())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(e.event, events::OUTPUTS_CHANGED);
    assert_eq!(e.data["items"][1]["place"]["x"], json!(40));

    stop(c, task).await;
}

#[tokio::test]
async fn lo_elegido_se_restaura_al_arrancar() {
    let t = tempfile::tempdir().unwrap();
    let paths = Paths::under(t.path());
    let ep = endpoint(t.path());
    image_wallpaper(&paths.default_wallpapers_dir(), "azul", BLUE);
    let screen: Shared = Arc::new(Mutex::new(Screen {
        outputs: vec![out("DP-1", 10, 10, 120)],
        ..Screen::default()
    }));

    let task = start(&paths, &ep, &screen);
    let mut c = connect(&ep).await;
    c.call(methods::WALLPAPER_SET, json!({"folder": "azul"}))
        .await
        .unwrap();
    stop(c, task).await;

    screen.lock().unwrap().frames.clear();
    let task = start(&paths, &ep, &screen);
    let c = connect(&ep).await;
    wait_for(|| color(&screen, "DP-1") == Some(BLUE)).await;
    stop(c, task).await;
}

#[tokio::test]
async fn sin_superficie_se_guarda_igual() {
    let t = tempfile::tempdir().unwrap();
    let paths = Paths::under(t.path());
    let ep = endpoint(t.path());
    image_wallpaper(&paths.default_wallpapers_dir(), "azul", BLUE);
    let config = RunConfig {
        paths: paths.clone(),
        endpoint: ep.clone(),
        init_logging: false,
        console_logs: false,
        desktop_patience: Duration::ZERO,
        surface: Some(Box::new(|_| Err("kde_plugin_needs_restart".into()))),
        video_env: Some(test_video_env()),
        power: Some(miraishin_daemon::power::none()),
        session: Some(miraishin_daemon::session::none()),
        program: env!("CARGO_BIN_EXE_miraishin-daemon").into(),
        autostart: miraishin_daemon::autostart::Place::Nowhere,
        stats: None,
        tray: "no-hay-icono".into(),
        example: "no-hay-ejemplo".into(),
    };
    let task = tokio::spawn(async move { run(config).await.unwrap() });
    let mut c = connect(&ep).await;
    let status = c.call(methods::STATUS, Value::Null).await.unwrap();
    assert_eq!(status["surface"], json!("kde_plugin_needs_restart"));
    assert_eq!(status["surface_available"], json!(false));
    // Un monitor que no se puede comprobar se acepta: se verá cuando haya superficie.
    let r = c
        .call(
            methods::WALLPAPER_SET,
            json!({"folder": "azul", "output": "Virtual-1"}),
        )
        .await
        .unwrap();
    assert_eq!(r["surface_available"], json!(false));
    assert_eq!(r["items"], json!([]));
    stop(c, task).await;
}

#[tokio::test]
async fn videos() {
    let t = tempfile::tempdir().unwrap();
    let paths = Paths::under(t.path());
    let ep = endpoint(t.path());
    let wall = paths.default_wallpapers_dir();
    image_wallpaper(&wall, "azul", BLUE);
    video_wallpaper(&wall, "olas");
    let screen: Shared = Arc::new(Mutex::new(Screen {
        outputs: vec![out("DP-1", 10, 10, 120), out("DP-2", 10, 10, 120)],
        plays_video: true,
        ..Screen::default()
    }));
    let task = start(&paths, &ep, &screen);
    let mut c = connect(&ep).await;

    // Para todos: la superficie recibe el archivo y el modo, no cuadros.
    let r = c
        .call(
            methods::WALLPAPER_SET,
            json!({"folder": "olas", "mode": "fit"}),
        )
        .await
        .unwrap();
    assert_eq!(r["items"][0]["wallpaper"], json!("olas"));
    assert_eq!(r["items"][0]["problem"], Value::Null);
    {
        let s = screen.lock().unwrap();
        let (path, mode) = &s.videos["DP-2"];
        assert_eq!(path, &wall.join("olas/v.mp4"));
        assert_eq!(*mode, FitMode::Fit);
        assert!(s.frames.is_empty());
    }

    // La superficie aceptó el video pero después supo que no se ve (Plasma sin el
    // decodificador): `outputs` lo dice, sin volver a mandarlo.
    screen
        .lock()
        .unwrap()
        .video_problems
        .insert("DP-2".into(), "video_no_decoder".into());
    let list = c.call(methods::OUTPUTS_LIST, Value::Null).await.unwrap();
    assert_eq!(list["items"][0]["problem"], Value::Null);
    assert_eq!(list["items"][1]["problem"], json!("video_no_decoder"));
    assert_eq!(list["items"][1]["wallpaper"], json!("olas"));

    // Imagen en un monitor: ese deja el video.
    c.call(
        methods::WALLPAPER_SET,
        json!({"folder": "azul", "output": "DP-1"}),
    )
    .await
    .unwrap();
    assert_eq!(color(&screen, "DP-1"), Some(BLUE));
    assert!(!screen.lock().unwrap().videos.contains_key("DP-1"));
    // Con una imagen no se le pregunta por el video (aunque la superficie dijera algo).
    screen
        .lock()
        .unwrap()
        .video_problems
        .insert("DP-1".into(), "video_too_slow".into());
    let list = c.call(methods::OUTPUTS_LIST, Value::Null).await.unwrap();
    assert_eq!(list["items"][0]["problem"], Value::Null);
    screen.lock().unwrap().video_problems.clear();
    assert!(screen.lock().unwrap().videos.contains_key("DP-2"));

    // El archivo desaparece sin rescan: respaldo con su código.
    std::fs::remove_file(wall.join("olas/v.mp4")).unwrap();
    c.call(methods::WALLPAPER_CLEAR, json!({"output": "DP-2"}))
        .await
        .unwrap();
    c.call(
        methods::WALLPAPER_SET,
        json!({"folder": "olas", "output": "DP-2"}),
    )
    .await
    .unwrap();
    assert_eq!(color(&screen, "DP-2"), Some(FALLBACK));
    let list = c.call(methods::OUTPUTS_LIST, Value::Null).await.unwrap();
    assert_eq!(list["items"][1]["problem"], json!("video_unreadable"));
    stop(c, task).await;

    // Una superficie que todavía no reproduce video: respaldo y `video_unsupported`.
    video_wallpaper(&wall, "olas");
    let screen: Shared = Arc::new(Mutex::new(Screen {
        outputs: vec![out("DP-1", 10, 10, 120)],
        ..Screen::default()
    }));
    let task = start(&paths, &ep, &screen);
    let mut c = connect(&ep).await;
    c.call(methods::LIBRARY_RESCAN, Value::Null).await.unwrap();
    c.call(methods::WALLPAPER_SET, json!({"folder": "olas"}))
        .await
        .unwrap();
    wait_for(|| color(&screen, "DP-1") == Some(FALLBACK)).await;
    let list = c.call(methods::OUTPUTS_LIST, Value::Null).await.unwrap();
    assert_eq!(list["items"][0]["wallpaper"], json!("olas"));
    assert_eq!(list["items"][0]["problem"], json!("video_unsupported"));
    stop(c, task).await;
}

/// Sin GPU virtual, sin `ffmpeg` y sin revisiones: nada de copias salvo que la prueba lo pida.
fn test_video_env() -> miraishin_daemon::VideoEnv {
    miraishin_daemon::VideoEnv {
        no_real_gpu: false,
        ffmpeg: None,
        check_delays: Vec::new(),
        light_grace: Duration::from_millis(300),
    }
}

/// `ffmpeg` falso: escribe la duración y el avance como el de verdad y crea el archivo de
/// salida (el último argumento). Con `falla` sale con error. Sin `-progress` (leer la
/// cabecera) escribe el flujo de un video 1080p30 H.264.
#[cfg(unix)]
fn fake_ffmpeg(dir: &std::path::Path, falla: bool) -> std::path::PathBuf {
    fake_ffmpeg_with(dir, falla, "1920x1080", "h264")
}

#[cfg(unix)]
fn fake_ffmpeg_with(
    dir: &std::path::Path,
    falla: bool,
    size: &str,
    codec: &str,
) -> std::path::PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let p = dir.join(format!(
        "ffmpeg-{}-{size}-{codec}",
        if falla { "malo" } else { "bueno" }
    ));
    let probe = format!(
        "case \"$*\" in *-progress*) ;; *) echo '  Stream #0:0: Video: {codec} (High), \
         yuv420p(progressive), {size} [SAR 1:1 DAR 16:9], 30 fps, 30 tbr, 15360 tbn' >&2; \
         exit 1;; esac\n"
    );
    let body = if falla {
        "echo 'Invalid data found' >&2\nexit 1\n".to_string()
    } else {
        "echo '  Duration: 00:00:02.00, start: 0.000000' >&2\necho out_time_us=1000000\n\
         for a in \"$@\"; do last=\"$a\"; done\nprintf webm > \"$last\"\necho progress=end\n"
            .to_string()
    };
    std::fs::write(&p, format!("#!/bin/sh\n{probe}{body}")).unwrap();
    std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
    p
}

fn playing(screen: &Shared, output: &str) -> Option<String> {
    let s = screen.lock().unwrap();
    s.videos
        .get(output)
        .map(|(p, _)| p.to_string_lossy().into_owned())
}

#[cfg(unix)]
#[tokio::test]
async fn copias_compatibles() {
    let t = tempfile::tempdir().unwrap();
    let paths = Paths::under(t.path());
    let ep = endpoint(t.path());
    let wall = paths.default_wallpapers_dir();
    video_wallpaper(&wall, "olas");
    let env = |no_real_gpu, ffmpeg| miraishin_daemon::VideoEnv {
        no_real_gpu,
        ffmpeg: Some(ffmpeg),
        check_delays: vec![Duration::from_millis(50)],
        light_grace: Duration::from_millis(300),
    };

    // 1. Equipo con GPU: primero el original. La superficie dice que no lo puede decodificar
    //    → copia del tamaño de la pantalla (10×10 px); sigue sin verse → copia de ahorro.
    let screen: Shared = Arc::new(Mutex::new(Screen {
        outputs: vec![out("DP-1", 10, 10, 120)],
        plays_video: true,
        ..Screen::default()
    }));
    let task = start_with(
        &paths,
        &ep,
        &screen,
        env(false, fake_ffmpeg(t.path(), false)),
    );
    let mut c = connect(&ep).await;
    c.call(methods::WALLPAPER_SET, json!({"folder": "olas"}))
        .await
        .unwrap();
    assert_eq!(
        playing(&screen, "DP-1"),
        Some(wall.join("olas/v.mp4").to_string_lossy().into_owned())
    );
    screen
        .lock()
        .unwrap()
        .video_problems
        .insert("DP-1".into(), "video_no_decoder".into());
    wait_for(|| playing(&screen, "DP-1").is_some_and(|p| p.contains("1280x720-30-"))).await;
    {
        let h = &screen.lock().unwrap().history;
        assert_eq!(h.len(), 3, "{h:?}");
        assert!(h[0].ends_with("olas/v.mp4"));
        assert!(
            h[1].contains("video-copies") && h[1].contains("/10x10-60-"),
            "{h:?}"
        );
        assert!(h[2].contains("/1280x720-30-"), "{h:?}");
    }
    let list = c.call(methods::OUTPUTS_LIST, Value::Null).await.unwrap();
    assert_eq!(list["items"][0]["copy"], json!("1280x720"));
    assert_eq!(list["items"][0]["copy_progress"], Value::Null);
    // La copia de pantalla se borró al pasar a ahorro: queda una sola.
    let dir = paths.video_copies_dir();
    let copies: Vec<_> = std::fs::read_dir(
        std::fs::read_dir(&dir)
            .unwrap()
            .next()
            .unwrap()
            .unwrap()
            .path(),
    )
    .unwrap()
    .flatten()
    .filter(|e| e.path().extension().is_some_and(|x| x == "webm"))
    .collect();
    assert_eq!(copies.len(), 1);
    // Ya en el último nivel, el problema se informa en vez de subir más.
    tokio::time::sleep(Duration::from_millis(150)).await;
    let list = c.call(methods::OUTPUTS_LIST, Value::Null).await.unwrap();
    assert_eq!(list["items"][0]["problem"], json!("video_no_decoder"));
    stop(c, task).await;

    // 2. Sin GPU real: directo a la copia de ahorro, que ya existe de antes (no se rehace).
    let screen: Shared = Arc::new(Mutex::new(Screen {
        outputs: vec![out("DP-1", 10, 10, 120)],
        plays_video: true,
        ..Screen::default()
    }));
    let task = start_with(&paths, &ep, &screen, env(true, t.path().join("no-existe")));
    let c = connect(&ep).await;
    wait_for(|| playing(&screen, "DP-1").is_some_and(|p| p.contains("1280x720-30-"))).await;
    assert_eq!(
        screen.lock().unwrap().history.len(),
        1,
        "sin pasar por el original"
    );
    stop(c, task).await;

    // 3. La copia de ahorro falla: el original, con un aviso y no con un problema.
    std::fs::remove_dir_all(&dir).unwrap();
    let screen: Shared = Arc::new(Mutex::new(Screen {
        outputs: vec![out("DP-1", 10, 10, 120)],
        plays_video: true,
        ..Screen::default()
    }));
    let task = start_with(&paths, &ep, &screen, env(true, fake_ffmpeg(t.path(), true)));
    let mut c = connect(&ep).await;
    let original = wall.join("olas/v.mp4").to_string_lossy().into_owned();
    wait_for(|| playing(&screen, "DP-1").as_deref() == Some(original.as_str())).await;
    let list = c.call(methods::OUTPUTS_LIST, Value::Null).await.unwrap();
    assert_eq!(list["items"][0]["copy_problem"], json!("copy_failed"));
    assert_eq!(list["items"][0]["problem"], Value::Null);
    stop(c, task).await;

    // 4. Sin GPU real, pero el video ya es de ahorro (720p30 H.264): el original, sin copia.
    //    Si la superficie dice que no se ve, directo a la copia de ahorro.
    std::fs::remove_dir_all(&dir).ok();
    let screen: Shared = Arc::new(Mutex::new(Screen {
        outputs: vec![out("DP-1", 10, 10, 120)],
        plays_video: true,
        ..Screen::default()
    }));
    let ffmpeg = fake_ffmpeg_with(t.path(), false, "1280x720", "h264");
    let task = start_with(&paths, &ep, &screen, env(true, ffmpeg));
    let mut c = connect(&ep).await;
    let original = wall.join("olas/v.mp4").to_string_lossy().into_owned();
    wait_for(|| playing(&screen, "DP-1").as_deref() == Some(original.as_str())).await;
    let list = c.call(methods::OUTPUTS_LIST, Value::Null).await.unwrap();
    assert_eq!(list["items"][0]["copy"], Value::Null);
    assert!(!dir.exists(), "no se creó ninguna copia");
    screen
        .lock()
        .unwrap()
        .video_problems
        .insert("DP-1".into(), "video_too_slow".into());
    wait_for(|| playing(&screen, "DP-1").is_some_and(|p| p.contains("1280x720-30-"))).await;
    {
        let h = &screen.lock().unwrap().history;
        assert_eq!(h.len(), 2, "sin pasar por la copia de pantalla: {h:?}");
    }
    stop(c, task).await;

    // 5. Sin GPU real y 720p en HEVC: se copia igual (Plasma de algunas distros no lo trae).
    std::fs::remove_dir_all(&dir).ok();
    let screen: Shared = Arc::new(Mutex::new(Screen {
        outputs: vec![out("DP-1", 10, 10, 120)],
        plays_video: true,
        ..Screen::default()
    }));
    let ffmpeg = fake_ffmpeg_with(t.path(), false, "1280x720", "hevc");
    let task = start_with(&paths, &ep, &screen, env(true, ffmpeg));
    let c = connect(&ep).await;
    wait_for(|| playing(&screen, "DP-1").is_some_and(|p| p.contains("1280x720-30-"))).await;
    assert_eq!(screen.lock().unwrap().history.len(), 1);
    stop(c, task).await;

    // 6. Archivo cortado (ffmpeg no lo abre): `video_damaged`, no `copy_failed`.
    std::fs::remove_dir_all(&dir).ok();
    let roto = t.path().join("ffmpeg-roto");
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::write(
            &roto,
            "#!/bin/sh\necho '[mov,mp4 @ 0x1] moov atom not found' >&2\n\
             echo 'Error opening input files: Invalid data found when processing input' >&2\nexit 1\n",
        )
        .unwrap();
        std::fs::set_permissions(&roto, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let screen: Shared = Arc::new(Mutex::new(Screen {
        outputs: vec![out("DP-1", 10, 10, 120)],
        plays_video: true,
        ..Screen::default()
    }));
    let task = start_with(&paths, &ep, &screen, env(true, roto));
    let mut c = connect(&ep).await;
    wait_for(|| color(&screen, "DP-1") == Some(FALLBACK)).await;
    let list = c.call(methods::OUTPUTS_LIST, Value::Null).await.unwrap();
    assert_eq!(list["items"][0]["problem"], json!("video_damaged"));
    stop(c, task).await;
}

/// Sin `ffmpeg` (fase 4.10): el original con un aviso, y el respaldo solo si tampoco se ve.
#[tokio::test]
async fn sin_copia_se_ve_el_original() {
    let t = tempfile::tempdir().unwrap();
    let paths = Paths::under(t.path());
    let ep = endpoint(t.path());
    let wall = paths.default_wallpapers_dir();
    video_wallpaper(&wall, "olas");
    let original = wall
        .join("olas")
        .join("v.mp4")
        .to_string_lossy()
        .into_owned();
    let screen: Shared = Arc::new(Mutex::new(Screen {
        outputs: vec![out("DP-1", 10, 10, 120)],
        plays_video: true,
        ..Screen::default()
    }));
    // Sin tarjeta gráfica real y en «automática»: empieza por la copia de ahorro.
    let env = miraishin_daemon::VideoEnv {
        no_real_gpu: true,
        ffmpeg: None,
        check_delays: vec![Duration::from_millis(50)],
        light_grace: Duration::from_millis(300),
    };
    let task = start_with(&paths, &ep, &screen, env);
    let mut c = connect(&ep).await;
    let set = json!({"folder": "olas"});
    c.call(methods::WALLPAPER_SET, set.clone()).await.unwrap();
    wait_for(|| playing(&screen, "DP-1").as_deref() == Some(original.as_str())).await;
    let first = |list: Value| list["items"][0].clone();
    let o = first(c.call(methods::OUTPUTS_LIST, Value::Null).await.unwrap());
    assert_eq!(o["copy_problem"], json!("copy_unavailable"));
    assert_eq!((&o["problem"], &o["video"]), (&Value::Null, &json!(true)));

    // A saltos es mejor que un color.
    let says = |code: &str| {
        let mut s = screen.lock().unwrap();
        s.video_problems.insert("DP-1".into(), code.into());
    };
    says("video_too_slow");
    c.call(methods::WALLPAPER_SET, set.clone()).await.unwrap();
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(playing(&screen, "DP-1").as_deref(), Some(original.as_str()));

    // Este equipo no lo puede leer: el respaldo, y se dice lo que se puede arreglar.
    says("video_no_decoder");
    c.call(methods::WALLPAPER_SET, set.clone()).await.unwrap();
    wait_for(|| color(&screen, "DP-1") == Some(FALLBACK)).await;
    let o = first(c.call(methods::OUTPUTS_LIST, Value::Null).await.unwrap());
    assert_eq!(o["problem"], json!("copy_unavailable"));
    assert_eq!(
        (&o["copy_problem"], &o["video"]),
        (&Value::Null, &json!(false))
    );

    // Cambiar el ajuste vuelve a decidir desde cero.
    screen.lock().unwrap().video_problems.clear();
    for saver in ["off", "on"] {
        c.call(methods::SETTINGS_SET, json!({ "video_saver": saver }))
            .await
            .unwrap();
        c.call(methods::WALLPAPER_SET, set.clone()).await.unwrap();
        wait_for(|| playing(&screen, "DP-1").as_deref() == Some(original.as_str())).await;
    }
    wait_for(|| screen.lock().unwrap().frames.is_empty()).await;
    stop(c, task).await;
}

/// «Salir» quita los fondos; apagar, como siempre, no. Lo elegido vuelve en los dos casos.
#[tokio::test]
async fn salir_quita_los_fondos() {
    let t = tempfile::tempdir().unwrap();
    let paths = Paths::under(t.path());
    image_wallpaper(&paths.default_wallpapers_dir(), "rojo", RED);
    let screen: Shared = Arc::new(Mutex::new(Screen {
        outputs: vec![out("DP-1", 100, 50, 120), out("DP-2", 40, 40, 120)],
        ..Screen::default()
    }));
    let ep = endpoint(t.path());
    let task = start(&paths, &ep, &screen);
    let mut c = connect(&ep).await;
    c.call(methods::WALLPAPER_SET, json!({"folder": "rojo"}))
        .await
        .unwrap();
    stop(c, task).await;
    assert_eq!(color(&screen, "DP-1"), Some(RED), "apagar no los quita");

    let task = start(&paths, &ep, &screen);
    let mut c = connect(&ep).await;
    wait_for(|| screen.lock().unwrap().frames.len() == 2).await;
    c.call(methods::SHUTDOWN, json!({"clear": true}))
        .await
        .unwrap();
    // Avisa antes de cortar: así el icono sabe que no fue una falla.
    while c.next_event().await.unwrap().event != events::STOPPING {}
    drop(c);
    tokio::time::timeout(Duration::from_secs(5), task)
        .await
        .unwrap()
        .unwrap();
    assert!(screen.lock().unwrap().frames.is_empty());

    let task = start(&paths, &ep, &screen);
    let c = connect(&ep).await;
    wait_for(|| color(&screen, "DP-2") == Some(RED)).await;
    stop(c, task).await;
}

fn paused(list: &Value, output: &str) -> Value {
    list["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|o| o["name"] == json!(output))
        .unwrap()["paused"]
        .clone()
}

#[tokio::test]
async fn pausa_a_mano() {
    let t = tempfile::tempdir().unwrap();
    let paths = Paths::under(t.path());
    let ep = endpoint(t.path());
    let wall = paths.default_wallpapers_dir();
    video_wallpaper(&wall, "olas");
    video_wallpaper(&wall, "nubes");
    image_wallpaper(&wall, "rojo", RED);
    let screen: Shared = Arc::new(Mutex::new(Screen {
        outputs: vec![
            out("DP-1", 100, 50, 120),
            out("HDMI-A-1", 40, 40, 120),
            out("eDP-1", 40, 40, 120),
        ],
        plays_video: true,
        pauses: true,
        ..Screen::default()
    }));
    let task = start(&paths, &ep, &screen);
    let mut c = connect(&ep).await;
    let set = |folder: &str, output: Option<&str>| json!({"folder": folder, "output": output});
    c.call(methods::WALLPAPER_SET, set("olas", None))
        .await
        .unwrap();
    c.call(methods::WALLPAPER_SET, set("rojo", Some("eDP-1")))
        .await
        .unwrap();
    let paused_set = |s: &Shared| {
        let mut v: Vec<String> = s.lock().unwrap().paused.iter().cloned().collect();
        v.sort();
        v
    };

    // Todos: los dos con video quedan en pausa; el de la imagen no tiene nada que pausar.
    let r = c.call(methods::PLAYBACK_PAUSE, Value::Null).await.unwrap();
    assert_eq!(paused_set(&screen), vec!["DP-1", "HDMI-A-1"]);
    assert_eq!(paused(&r, "DP-1"), json!("manual"));
    assert_eq!(paused(&r, "eDP-1"), Value::Null);

    // Un video nuevo mientras está en pausa: también queda en pausa.
    c.call(methods::WALLPAPER_SET, set("nubes", Some("DP-1")))
        .await
        .unwrap();
    assert_eq!(paused_set(&screen), vec!["DP-1", "HDMI-A-1"]);

    // Quitar la pausa de uno deja al otro en pausa.
    let r = c
        .call(methods::PLAYBACK_RESUME, json!({"output": "DP-1"}))
        .await
        .unwrap();
    assert_eq!(paused_set(&screen), vec!["HDMI-A-1"]);
    assert_eq!(paused(&r, "DP-1"), Value::Null);
    assert_eq!(paused(&r, "HDMI-A-1"), json!("manual"));

    // Uno solo, y quitar todas.
    c.call(methods::PLAYBACK_PAUSE, json!({"output": "DP-1"}))
        .await
        .unwrap();
    assert_eq!(paused_set(&screen), vec!["DP-1", "HDMI-A-1"]);
    let r = c.call(methods::PLAYBACK_RESUME, Value::Null).await.unwrap();
    assert!(paused_set(&screen).is_empty());
    assert_eq!(paused(&r, "HDMI-A-1"), Value::Null);

    // Monitor que no existe.
    assert_eq!(
        code(
            c.call(methods::PLAYBACK_PAUSE, json!({"output": "VGA-9"}))
                .await
        ),
        codes::UNKNOWN_OUTPUT
    );
    stop(c, task).await;
}

#[tokio::test]
async fn superficie_que_no_sabe_pausar() {
    let t = tempfile::tempdir().unwrap();
    let paths = Paths::under(t.path());
    let ep = endpoint(t.path());
    video_wallpaper(&paths.default_wallpapers_dir(), "olas");
    let screen: Shared = Arc::new(Mutex::new(Screen {
        outputs: vec![out("DP-1", 100, 50, 120)],
        plays_video: true,
        ..Screen::default()
    }));
    let task = start(&paths, &ep, &screen);
    let mut c = connect(&ep).await;
    c.call(methods::WALLPAPER_SET, json!({"folder": "olas"}))
        .await
        .unwrap();
    let r = c.call(methods::PLAYBACK_PAUSE, Value::Null).await.unwrap();
    assert_eq!(paused(&r, "DP-1"), Value::Null);
    assert_eq!(r["items"][0]["pause_unsupported"], json!(true));
    let r = c.call(methods::PLAYBACK_RESUME, Value::Null).await.unwrap();
    assert_eq!(r["items"][0]["pause_unsupported"], json!(false));
    stop(c, task).await;
}

#[tokio::test]
async fn pausa_con_bateria() {
    use miraishin_daemon::power::{PowerSink, PowerState};
    let t = tempfile::tempdir().unwrap();
    let paths = Paths::under(t.path());
    let ep = endpoint(t.path());
    let wall = paths.default_wallpapers_dir();
    video_wallpaper(&wall, "olas");
    image_wallpaper(&wall, "rojo", RED);
    let screen: Shared = Arc::new(Mutex::new(Screen {
        outputs: vec![out("DP-1", 100, 50, 120), out("eDP-1", 40, 40, 120)],
        plays_video: true,
        pauses: true,
        ..Screen::default()
    }));
    // Batería falsa: se guarda a quién avisar y se le mandan estados a mano.
    let power: Arc<Mutex<Option<PowerSink>>> = Arc::default();
    let keep = power.clone();
    let task = start_full(
        &paths,
        &ep,
        &screen,
        test_video_env(),
        Box::new(move |sink| *keep.lock().unwrap() = Some(sink)),
        miraishin_daemon::session::none(),
    );
    let mut c = connect(&ep).await;
    let send = |s: PowerState| (power.lock().unwrap().as_ref().unwrap())(s);
    let status = c.call(methods::STATUS, Value::Null).await.unwrap();
    assert_eq!(status["power"], json!("unavailable"));

    c.call(methods::WALLPAPER_SET, json!({"folder": "olas"}))
        .await
        .unwrap();
    c.call(
        methods::WALLPAPER_SET,
        json!({"folder": "rojo", "output": "eDP-1"}),
    )
    .await
    .unwrap();
    send(PowerState::Ac);
    let status = c.call(methods::STATUS, Value::Null).await.unwrap();
    assert_eq!(status["power"], json!("ac"));
    assert!(screen.lock().unwrap().paused.is_empty());

    // Se desenchufa: se pausa el video (la imagen no tiene nada que pausar).
    send(PowerState::Battery);
    wait_for(|| screen.lock().unwrap().paused.contains("DP-1")).await;
    let list = c.call(methods::OUTPUTS_LIST, Value::Null).await.unwrap();
    assert_eq!(paused(&list, "DP-1"), json!("battery"));
    assert_eq!(paused(&list, "eDP-1"), Value::Null);
    let status = c.call(methods::STATUS, Value::Null).await.unwrap();
    assert_eq!(status["power"], json!("battery"));

    // Con batería y a mano: manda la pausa a mano; al enchufar sigue en pausa.
    let r = c.call(methods::PLAYBACK_PAUSE, Value::Null).await.unwrap();
    assert_eq!(paused(&r, "DP-1"), json!("manual"));
    send(PowerState::Ac);
    let list = c.call(methods::OUTPUTS_LIST, Value::Null).await.unwrap();
    assert_eq!(paused(&list, "DP-1"), json!("manual"));
    assert!(screen.lock().unwrap().paused.contains("DP-1"));
    c.call(methods::PLAYBACK_RESUME, Value::Null).await.unwrap();
    assert!(screen.lock().unwrap().paused.is_empty());

    // Sin UPower (se cortó) no se pausa por batería.
    send(PowerState::Battery);
    wait_for(|| screen.lock().unwrap().paused.contains("DP-1")).await;
    send(PowerState::Unavailable);
    wait_for(|| screen.lock().unwrap().paused.is_empty()).await;
    stop(c, task).await;
}

#[tokio::test]
async fn pausa_al_bloquear_suspender_y_apagar() {
    use miraishin_daemon::session::{LockState, SessionEvent, SessionSink};
    let t = tempfile::tempdir().unwrap();
    let paths = Paths::under(t.path());
    let ep = endpoint(t.path());
    video_wallpaper(&paths.default_wallpapers_dir(), "olas");
    let screen: Shared = Arc::new(Mutex::new(Screen {
        outputs: vec![out("DP-1", 100, 50, 120), out("HDMI-A-1", 40, 40, 120)],
        plays_video: true,
        pauses: true,
        ..Screen::default()
    }));
    // logind falso: se guarda a quién avisar y se le mandan cambios a mano.
    let session: Arc<Mutex<Option<SessionSink>>> = Arc::default();
    let keep = session.clone();
    let task = start_full(
        &paths,
        &ep,
        &screen,
        test_video_env(),
        miraishin_daemon::power::none(),
        Box::new(move |sink| *keep.lock().unwrap() = Some(sink)),
    );
    let mut c = connect(&ep).await;
    let send = |e: SessionEvent| (session.lock().unwrap().as_ref().unwrap())(e);
    let status = c.call(methods::STATUS, Value::Null).await.unwrap();
    assert_eq!(status["lock"], json!("unavailable"));
    c.call(methods::WALLPAPER_SET, json!({"folder": "olas"}))
        .await
        .unwrap();
    send(SessionEvent::Lock(LockState::Unlocked));
    let status = c.call(methods::STATUS, Value::Null).await.unwrap();
    assert_eq!(status["lock"], json!("unlocked"));
    assert!(screen.lock().unwrap().paused.is_empty());

    // Bloqueada: los dos monitores.
    send(SessionEvent::Lock(LockState::Locked));
    wait_for(|| screen.lock().unwrap().paused.len() == 2).await;
    let list = c.call(methods::OUTPUTS_LIST, Value::Null).await.unwrap();
    assert_eq!(paused(&list, "DP-1"), json!("locked"));
    let status = c.call(methods::STATUS, Value::Null).await.unwrap();
    assert_eq!(status["lock"], json!("locked"));
    send(SessionEvent::Lock(LockState::Unlocked));
    wait_for(|| screen.lock().unwrap().paused.is_empty()).await;

    // Suspensión: en pausa hasta despertar.
    send(SessionEvent::Sleep(true));
    wait_for(|| screen.lock().unwrap().paused.len() == 2).await;
    let list = c.call(methods::OUTPUTS_LIST, Value::Null).await.unwrap();
    assert_eq!(paused(&list, "HDMI-A-1"), json!("sleep"));
    send(SessionEvent::Sleep(false));
    wait_for(|| screen.lock().unwrap().paused.is_empty()).await;

    // Pantalla apagada: solo ese monitor.
    let power = |output: &str, off: bool| {
        let mut s = screen.lock().unwrap();
        (s.sink.as_mut().unwrap())(SurfaceEvent::ScreenPower {
            output: output.into(),
            off,
        });
    };
    power("HDMI-A-1", true);
    wait_for(|| screen.lock().unwrap().paused.contains("HDMI-A-1")).await;
    let list = c.call(methods::OUTPUTS_LIST, Value::Null).await.unwrap();
    assert_eq!(paused(&list, "HDMI-A-1"), json!("screen_off"));
    assert_eq!(paused(&list, "DP-1"), Value::Null);
    power("HDMI-A-1", false);
    wait_for(|| screen.lock().unwrap().paused.is_empty()).await;

    // Sin logind (se cortó) no se pausa por bloqueo.
    send(SessionEvent::Lock(LockState::Locked));
    wait_for(|| screen.lock().unwrap().paused.len() == 2).await;
    send(SessionEvent::Lock(LockState::Unavailable));
    wait_for(|| screen.lock().unwrap().paused.is_empty()).await;
    stop(c, task).await;
}

#[tokio::test]
async fn pausa_por_ventanas() {
    use miraishin_core::pause::{PauseReason, PauseSettings};
    let t = tempfile::tempdir().unwrap();
    let paths = Paths::under(t.path());
    let ep = endpoint(t.path());
    video_wallpaper(&paths.default_wallpapers_dir(), "olas");
    let screen: Shared = Arc::new(Mutex::new(Screen {
        outputs: vec![out("DP-1", 100, 50, 120), out("HDMI-A-1", 40, 40, 120)],
        plays_video: true,
        pauses: true,
        ..Screen::default()
    }));
    let task = start(&paths, &ep, &screen);
    let mut c = connect(&ep).await;
    c.call(methods::WALLPAPER_SET, json!({"folder": "olas"}))
        .await
        .unwrap();
    // La superficie recibe los ajustes (KDE los usa para pausar sola).
    assert_eq!(
        screen.lock().unwrap().window_rules,
        Some(PauseSettings::default())
    );
    let covered = |output: &str, fullscreen: bool, maximized: bool| {
        let mut s = screen.lock().unwrap();
        (s.sink.as_mut().unwrap())(SurfaceEvent::Covered {
            output: output.into(),
            cover: Cover {
                fullscreen,
                maximized,
                ..Cover::default()
            },
        });
    };

    // Pantalla completa en DP-1: solo ese monitor.
    covered("DP-1", true, false);
    wait_for(|| screen.lock().unwrap().paused.contains("DP-1")).await;
    let list = c.call(methods::OUTPUTS_LIST, Value::Null).await.unwrap();
    assert_eq!(paused(&list, "DP-1"), json!("fullscreen"));
    assert_eq!(paused(&list, "HDMI-A-1"), Value::Null);

    // Maximizada en el otro monitor: también pausa, con su motivo.
    covered("HDMI-A-1", false, true);
    wait_for(|| screen.lock().unwrap().paused.contains("HDMI-A-1")).await;
    let list = c.call(methods::OUTPUTS_LIST, Value::Null).await.unwrap();
    assert_eq!(paused(&list, "HDMI-A-1"), json!("maximized"));
    covered("HDMI-A-1", false, false);
    covered("DP-1", false, false);
    wait_for(|| screen.lock().unwrap().paused.is_empty()).await;

    // A mano y en pantalla completa: manda la pausa a mano; al salir de la pantalla
    // completa sigue en pausa.
    covered("DP-1", true, false);
    wait_for(|| screen.lock().unwrap().paused.contains("DP-1")).await;
    let r = c
        .call(methods::PLAYBACK_PAUSE, json!({"output": "DP-1"}))
        .await
        .unwrap();
    assert_eq!(paused(&r, "DP-1"), json!("manual"));
    covered("DP-1", false, false);
    let list = c.call(methods::OUTPUTS_LIST, Value::Null).await.unwrap();
    assert_eq!(paused(&list, "DP-1"), json!("manual"));
    c.call(methods::PLAYBACK_RESUME, Value::Null).await.unwrap();
    assert!(screen.lock().unwrap().paused.is_empty());

    // KDE: el complemento pausó solo; `outputs` lo muestra.
    screen
        .lock()
        .unwrap()
        .window_pauses
        .insert("HDMI-A-1".into(), PauseReason::Fullscreen);
    let list = c.call(methods::OUTPUTS_LIST, Value::Null).await.unwrap();
    assert_eq!(paused(&list, "HDMI-A-1"), json!("fullscreen"));
    assert_eq!(paused(&list, "DP-1"), Value::Null);
    stop(c, task).await;
}

/// Lo que dice el servicio de las pausas de un monitor (fase 4.14): la de ahora y el total de cada
/// motivo, en milisegundos.
async fn pauses(c: &mut Client, output: &str) -> (Option<u64>, HashMap<String, u64>) {
    let list = c.call(methods::OUTPUTS_LIST, Value::Null).await.unwrap();
    let items = list["pauses"]["items"].as_array().unwrap();
    let Some(p) = items.iter().find(|p| p["output"] == output) else {
        return (None, HashMap::new());
    };
    let reasons = p["reasons"].as_array().unwrap().iter();
    let total = |r: &Value| {
        (
            r["reason"].as_str().unwrap().to_string(),
            r["ms"].as_u64().unwrap(),
        )
    };
    (p["now_ms"].as_u64(), reasons.map(total).collect())
}

async fn rest(ms: u64) {
    tokio::time::sleep(Duration::from_millis(ms)).await;
}

/// Cuánto duró cada pausa (fase 4.14), cuando la hace el daemon.
#[tokio::test]
async fn cuanto_dura_cada_pausa() {
    let t = tempfile::tempdir().unwrap();
    let paths = Paths::under(t.path());
    let ep = endpoint(t.path());
    video_wallpaper(&paths.default_wallpapers_dir(), "olas");
    image_wallpaper(&paths.default_wallpapers_dir(), "foto", RED);
    let screen: Shared = Arc::new(Mutex::new(Screen {
        outputs: vec![out("DP-1", 100, 50, 120), out("DP-2", 40, 40, 120)],
        plays_video: true,
        pauses: true,
        ..Screen::default()
    }));
    let task = start(&paths, &ep, &screen);
    let mut c = connect(&ep).await;
    for (output, folder) in [("DP-1", "olas"), ("DP-2", "foto")] {
        c.call(
            methods::WALLPAPER_SET,
            json!({"folder": folder, "output": output}),
        )
        .await
        .unwrap();
    }
    assert_eq!(pauses(&mut c, "DP-1").await, (None, HashMap::new()));
    c.call(methods::PLAYBACK_PAUSE, Value::Null).await.unwrap();
    rest(60).await;
    let (now, total) = pauses(&mut c, "DP-1").await;
    assert!(
        now.unwrap() >= 50 && total["manual"] >= 50,
        "{now:?} {total:?}"
    );
    // Una imagen quieta no ahorra nada.
    assert_eq!(pauses(&mut c, "DP-2").await, (None, HashMap::new()));
    c.call(methods::PLAYBACK_RESUME, Value::Null).await.unwrap();
    let (now, total) = pauses(&mut c, "DP-1").await;
    assert_eq!(now, None);
    rest(40).await;
    assert_eq!(pauses(&mut c, "DP-1").await.1, total, "ya no corre");

    // En pausa, pasa de video a imagen: termina ahí.
    c.call(methods::PLAYBACK_PAUSE, Value::Null).await.unwrap();
    c.call(
        methods::WALLPAPER_SET,
        json!({"folder": "foto", "output": "DP-1"}),
    )
    .await
    .unwrap();
    let (now, total) = pauses(&mut c, "DP-1").await;
    assert_eq!(now, None);
    rest(40).await;
    assert_eq!(pauses(&mut c, "DP-1").await.1, total);

    // Con un video otra vez, y el monitor se desconecta en pausa.
    c.call(
        methods::WALLPAPER_SET,
        json!({"folder": "olas", "output": "DP-1"}),
    )
    .await
    .unwrap();
    assert!(pauses(&mut c, "DP-1").await.0.is_some());
    {
        let mut s = screen.lock().unwrap();
        s.outputs.retain(|o| o.name != "DP-1");
        (s.sink.as_mut().unwrap())(SurfaceEvent::OutputRemoved {
            name: "DP-1".into(),
        });
    }
    let (now, total) = pauses(&mut c, "DP-1").await;
    assert_eq!(now, None);
    rest(40).await;
    assert_eq!(
        pauses(&mut c, "DP-1").await.1,
        total,
        "lo que ya sumó sigue"
    );
    stop(c, task).await;
}

/// En KDE avisa el complemento, y Plasma se puede cerrar de golpe en medio de una pausa (A2).
#[tokio::test]
async fn cuanto_dura_cada_pausa_en_kde() {
    use miraishin_core::pause::PauseReason;
    let t = tempfile::tempdir().unwrap();
    let paths = Paths::under(t.path());
    let ep = endpoint(t.path());
    video_wallpaper(&paths.default_wallpapers_dir(), "olas");
    let screen: Shared = Arc::new(Mutex::new(Screen {
        outputs: vec![out("DP-1", 100, 50, 120), out("DP-2", 40, 40, 120)],
        plays_video: true,
        pauses: true,
        window_time: Some("time_old_addon"),
        ..Screen::default()
    }));
    let task = start(&paths, &ep, &screen);
    let mut c = connect(&ep).await;
    c.call(methods::WALLPAPER_SET, json!({"folder": "olas"}))
        .await
        .unwrap();
    let emit = |e: SurfaceEvent| (screen.lock().unwrap().sink.as_mut().unwrap())(e);
    let window = |output: &str, reason| {
        emit(SurfaceEvent::WindowPause {
            output: output.into(),
            reason,
        })
    };
    let away = |output: Option<&str>, away| {
        emit(SurfaceEvent::Away {
            output: output.map(Into::into),
            away,
        })
    };
    // Con un complemento que no avisa, se ve la pausa pero no cuánto dura, y se dice por qué.
    let full = PauseReason::Fullscreen;
    let set = |s: &mut Screen| s.window_pauses.insert("DP-1".into(), full);
    set(&mut screen.lock().unwrap());
    let list = c.call(methods::OUTPUTS_LIST, Value::Null).await.unwrap();
    assert_eq!(paused(&list, "DP-1"), json!("fullscreen"));
    assert_eq!(list["items"][0]["pause_time_problem"], "time_old_addon");
    assert_eq!(pauses(&mut c, "DP-1").await, (None, HashMap::new()));

    // Avisa: cuenta, y manda su aviso sobre lo que quedó escrito.
    screen.lock().unwrap().window_time = None;
    window("DP-1", Some(full));
    window("DP-2", None);
    rest(50).await;
    let (now, total) = pauses(&mut c, "DP-1").await;
    assert!(now.unwrap() >= 40 && total["fullscreen"] >= 40);
    assert_eq!(pauses(&mut c, "DP-2").await, (None, HashMap::new()));

    // A mano encima: la pausa es la misma, con otro motivo.
    c.call(methods::PLAYBACK_PAUSE, Value::Null).await.unwrap();
    rest(30).await;
    let (now, total) = pauses(&mut c, "DP-1").await;
    assert!(
        now.unwrap() >= 70 && total["manual"] >= 20,
        "{now:?} {total:?}"
    );

    // Plasma se cae sin despedirse: se cierran las dos, la de la ventana y la hecha a mano.
    away(None, true);
    let (now, before) = pauses(&mut c, "DP-1").await;
    assert_eq!(now, None);
    assert_eq!(pauses(&mut c, "DP-2").await.0, None);
    rest(50).await;
    assert_eq!(pauses(&mut c, "DP-1").await.1, before, "sin Plasma no suma");
    // Otra cosa que cambie mientras tanto no la abre.
    c.call(methods::PLAYBACK_RESUME, Value::Null).await.unwrap();
    assert_eq!(pauses(&mut c, "DP-1").await, (None, before.clone()));
    // El complemento vuelve, todavía tapado: es una pausa nueva.
    window("DP-1", Some(full));
    rest(30).await;
    let (now, total) = pauses(&mut c, "DP-1").await;
    assert!(now.unwrap() < before["fullscreen"] + 500 && now.unwrap() >= 20);
    assert!(total["fullscreen"] >= before["fullscreen"] + 20);
    window("DP-1", None);
    assert_eq!(pauses(&mut c, "DP-1").await.0, None);

    // Donde el complemento no sabe avisar, alcanza con que Plasma vuelva.
    c.call(methods::PLAYBACK_PAUSE, Value::Null).await.unwrap();
    away(None, true);
    assert_eq!(pauses(&mut c, "DP-2").await.0, None);
    away(None, false);
    assert!(pauses(&mut c, "DP-2").await.0.is_some());
    // Un solo monitor se queda sin complemento.
    away(Some("DP-2"), true);
    assert_eq!(pauses(&mut c, "DP-2").await.0, None);
    assert!(pauses(&mut c, "DP-1").await.0.is_some());
    stop(c, task).await;
}

/// Quien mira se entera de las pausas del complemento sin volver a preguntar.
#[tokio::test]
async fn las_pausas_de_kde_llegan_solas() {
    use miraishin_core::pause::PauseReason;
    let t = tempfile::tempdir().unwrap();
    let paths = Paths::under(t.path());
    let ep = endpoint(t.path());
    video_wallpaper(&paths.default_wallpapers_dir(), "olas");
    let screen: Shared = Arc::new(Mutex::new(Screen {
        outputs: vec![out("DP-1", 100, 50, 120)],
        plays_video: true,
        pauses: true,
        ..Screen::default()
    }));
    let task = start(&paths, &ep, &screen);
    let mut c = connect(&ep).await;
    c.call(methods::WALLPAPER_SET, json!({"folder": "olas"}))
        .await
        .unwrap();
    let mut listener = connect(&ep).await;
    listener.call(methods::PING, Value::Null).await.unwrap();
    for reason in [Some(PauseReason::Maximized), None] {
        (screen.lock().unwrap().sink.as_mut().unwrap())(SurfaceEvent::WindowPause {
            output: "DP-1".into(),
            reason,
        });
        let e = tokio::time::timeout(Duration::from_secs(5), listener.next_event())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(e.event, events::OUTPUTS_CHANGED);
        assert_eq!(
            paused(&e.data, "DP-1"),
            json!(reason.map(PauseReason::as_str))
        );
    }
    stop(c, task).await;
}

/// Cuándo se pausa el video, cambiado en vivo (fase 4.3).
#[tokio::test]
async fn cambiar_cuando_se_pausa() {
    use miraishin_core::pause::PauseSettings;
    let t = tempfile::tempdir().unwrap();
    let paths = Paths::under(t.path());
    let ep = endpoint(t.path());
    video_wallpaper(&paths.default_wallpapers_dir(), "olas");
    let new_screen = || -> Shared {
        Arc::new(Mutex::new(Screen {
            outputs: vec![out("DP-1", 100, 50, 120)],
            plays_video: true,
            pauses: true,
            ..Screen::default()
        }))
    };
    let screen = new_screen();
    let task = start(&paths, &ep, &screen);
    let mut c = connect(&ep).await;
    c.call(methods::WALLPAPER_SET, json!({"folder": "olas"}))
        .await
        .unwrap();
    let st = c.call(methods::STATUS, Value::Null).await.unwrap();
    assert_eq!(
        st["pause"],
        json!({"on_fullscreen": true, "on_maximized": true, "on_battery": true, "on_lock": true,
               "on_screen_off": true, "on_covering": false, "on_active_window": false,
               "rules": [], "not_saved": false,
               "windows": {"rules_problem": null, "active": true, "covering": true,
                           "hidden_counts": false, "light": null}})
    );
    {
        let mut s = screen.lock().unwrap();
        (s.sink.as_mut().unwrap())(SurfaceEvent::Covered {
            output: "DP-1".into(),
            cover: Cover {
                maximized: true,
                ..Cover::default()
            },
        });
    }
    wait_for(|| screen.lock().unwrap().paused.contains("DP-1")).await;

    // Se apaga esa regla: el video vuelve en el momento, lo demás no cambia, y se avisa.
    let mut other = connect(&ep).await;
    other.call(methods::PING, Value::Null).await.unwrap();
    let r = c
        .call(methods::PAUSE_SET, json!({"on_maximized": false}))
        .await
        .unwrap();
    assert_eq!(r["on_maximized"], json!(false));
    assert_eq!(r["on_fullscreen"], json!(true));
    assert!(screen.lock().unwrap().paused.is_empty());
    let rules = PauseSettings {
        on_maximized: false,
        ..PauseSettings::default()
    };
    assert_eq!(screen.lock().unwrap().window_rules, Some(rules));
    tokio::time::timeout(Duration::from_secs(5), async {
        while other.next_event().await.unwrap().event != events::SETTINGS_CHANGED {}
    })
    .await
    .unwrap();

    // Y al volver a encenderla, se pausa: la ventana sigue ahí.
    c.call(methods::PAUSE_SET, json!({"on_maximized": true}))
        .await
        .unwrap();
    assert!(screen.lock().unwrap().paused.contains("DP-1"));

    // Algo que no es sí o no: error y no cambia nada.
    assert_eq!(
        code(
            c.call(methods::PAUSE_SET, json!({"on_battery": "a veces"}))
                .await
        ),
        codes::INVALID_PARAMS
    );
    c.call(
        methods::PAUSE_SET,
        json!({"on_battery": false, "on_maximized": false}),
    )
    .await
    .unwrap();
    // Cambiar la velocidad no pisa las pausas en el archivo.
    c.call(methods::PLAYBACK_SET, json!({"speed": 1.5}))
        .await
        .unwrap();
    let text = std::fs::read_to_string(paths.settings_file()).unwrap();
    assert!(
        text.contains("pause_on_battery = false") && text.contains("speed = 1.5"),
        "{text}"
    );
    stop(c, task).await;

    // Al volver a arrancar vale lo guardado.
    let ep = endpoint(t.path());
    let screen = new_screen();
    let task = start(&paths, &ep, &screen);
    let mut c = connect(&ep).await;
    let st = c.call(methods::STATUS, Value::Null).await.unwrap();
    assert_eq!(st["pause"]["on_battery"], json!(false));
    assert_eq!(st["pause"]["on_lock"], json!(true));
    // Con el archivo roto no se pisa: vale hasta reiniciar, y se dice.
    std::fs::write(paths.settings_file(), "esto no es toml = = =").unwrap();
    let r = c
        .call(methods::PAUSE_SET, json!({"on_lock": false}))
        .await
        .unwrap();
    assert_eq!(
        (r["on_lock"].clone(), r["not_saved"].clone()),
        (json!(false), json!(true))
    );
    stop(c, task).await;
}

fn windows(screen: &Shared, list: &[(&str, &[&str], bool)]) {
    let list = list
        .iter()
        .map(|(app, outputs, front)| AppWindow {
            app: app.to_string(),
            name: format!("Nombre de {app}"),
            outputs: outputs.iter().map(|o| o.to_string()).collect(),
            front: *front,
        })
        .collect();
    let mut s = screen.lock().unwrap();
    (s.sink.as_mut().unwrap())(SurfaceEvent::Windows(list));
}

fn app_rule(app: &str, when: &str, action: &str, place: &str) -> Value {
    json!({"app": app, "name": format!("El {app}"), "when": when, "action": action,
           "place": place, "on": true})
}

async fn outputs_of(c: &mut Client) -> Value {
    c.call(methods::OUTPUTS_LIST, Value::Null).await.unwrap()
}

fn field(list: &Value, output: &str, key: &str) -> Value {
    let items = list["items"].as_array().unwrap();
    items.iter().find(|o| o["name"] == json!(output)).unwrap()[key].clone()
}

/// Reglas por app (fase 4.11): pausar con una app abierta, y decir cuál.
#[tokio::test]
async fn reglas_por_app() {
    let t = tempfile::tempdir().unwrap();
    let paths = Paths::under(t.path());
    let ep = endpoint(t.path());
    video_wallpaper(&paths.default_wallpapers_dir(), "olas");
    let screen: Shared = Arc::new(Mutex::new(Screen {
        outputs: vec![out("DP-1", 100, 50, 120), out("HDMI-A-1", 40, 40, 120)],
        plays_video: true,
        pauses: true,
        ..Screen::default()
    }));
    let task = start(&paths, &ep, &screen);
    let mut c = connect(&ep).await;
    c.call(methods::WALLPAPER_SET, json!({"folder": "olas"}))
        .await
        .unwrap();
    // Sin reglas no se mira qué hay abierto.
    assert!(!screen.lock().unwrap().watching);

    // Las abiertas, para elegir: se miran solo mientras se pregunta.
    let ask = async {
        let mut other = connect(&ep).await;
        other.call(methods::APPS_LIST, Value::Null).await.unwrap()
    };
    let answer = async {
        wait_for(|| screen.lock().unwrap().watching).await;
        windows(
            &screen,
            &[
                ("juego.exe", &["DP-1"], true),
                ("Juego.exe", &[], false),
                ("bloc.exe", &[], false),
            ],
        );
    };
    let (list, ()) = tokio::join!(ask, answer);
    assert_eq!(
        list["items"],
        json!([{"app": "bloc.exe", "name": "Nombre de bloc.exe"},
               {"app": "juego.exe", "name": "Nombre de juego.exe"}])
    );
    wait_for(|| !screen.lock().unwrap().watching).await;

    // Una regla en todos los monitores: también con la ventana minimizada.
    let rule = app_rule("JUEGO.exe", "open", "pause", "all");
    let r = c
        .call(methods::PAUSE_SET, json!({"rules": [rule]}))
        .await
        .unwrap();
    assert_eq!(r["rules"], json!([rule]));
    assert_eq!(r["not_saved"], json!(false));
    assert!(screen.lock().unwrap().watching);
    windows(&screen, &[("juego.exe", &[], false)]);
    wait_for(|| screen.lock().unwrap().paused.len() == 2).await;
    let list = outputs_of(&mut c).await;
    assert_eq!(paused(&list, "DP-1"), json!("app"));
    assert_eq!(field(&list, "DP-1", "paused_app"), json!("El JUEGO.exe"));
    // «Reanudar» no quita una regla.
    c.call(methods::PLAYBACK_RESUME, Value::Null).await.unwrap();
    assert_eq!(screen.lock().unwrap().paused.len(), 2);
    // La pantalla completa va después en el orden: se sigue diciendo la app.
    {
        let mut s = screen.lock().unwrap();
        (s.sink.as_mut().unwrap())(SurfaceEvent::Covered {
            output: "DP-1".into(),
            cover: Cover {
                fullscreen: true,
                ..Cover::default()
            },
        });
    }
    assert_eq!(paused(&outputs_of(&mut c).await, "DP-1"), json!("app"));
    windows(&screen, &[]);
    wait_for(|| screen.lock().unwrap().paused.len() == 1).await;
    let list = outputs_of(&mut c).await;
    assert_eq!(paused(&list, "DP-1"), json!("fullscreen"));
    assert_eq!(field(&list, "DP-1", "paused_app"), Value::Null);

    // Solo donde se ve, y solo al frente.
    let front = app_rule("juego.exe", "front", "pause", "app");
    c.call(methods::PAUSE_SET, json!({"rules": [front]}))
        .await
        .unwrap();
    windows(&screen, &[("juego.exe", &["HDMI-A-1"], false)]);
    assert_eq!(paused(&outputs_of(&mut c).await, "HDMI-A-1"), Value::Null);
    windows(&screen, &[("juego.exe", &["HDMI-A-1"], true)]);
    wait_for(|| screen.lock().unwrap().paused.contains("HDMI-A-1")).await;

    // Una que no sirve: error, y no cambia ninguna.
    let bad = app_rule("juego.exe", "a veces", "pause", "all");
    let r = c.call(methods::PAUSE_SET, json!({"rules": [bad]})).await;
    assert_eq!(code(r), codes::INVALID_PARAMS);
    let st = c.call(methods::STATUS, Value::Null).await.unwrap();
    assert_eq!(st["pause"]["rules"], json!([front]));

    // Al apagarse sin quitar los fondos avisa a la superficie (en KDE quita las pausas).
    stop(c, task).await;
    assert!(screen.lock().unwrap().released);
    // Lo guardado vale al volver, y apagada no hace nada.
    let ep = endpoint(t.path());
    screen.lock().unwrap().watching = false;
    let task = start(&paths, &ep, &screen);
    let mut c = connect(&ep).await;
    outputs_of(&mut c).await;
    assert!(screen.lock().unwrap().watching);
    let mut off = front.clone();
    off["on"] = json!(false);
    c.call(methods::PAUSE_SET, json!({"rules": [off]}))
        .await
        .unwrap();
    assert!(!screen.lock().unwrap().watching);
    stop(c, task).await;
}

/// Sin poder saber qué hay abierto (KDE con el nombre de D-Bus ocupado), lo demás sigue, y las
/// reglas dicen por qué no valen.
#[tokio::test]
async fn sin_reglas_por_app_lo_demas_sigue() {
    let t = tempfile::tempdir().unwrap();
    let paths = Paths::under(t.path());
    let ep = endpoint(t.path());
    video_wallpaper(&paths.default_wallpapers_dir(), "olas");
    let screen: Shared = Arc::new(Mutex::new(Screen {
        outputs: vec![out("DP-1", 100, 50, 120)],
        plays_video: true,
        pauses: true,
        no_rules: Some(codes::RULES_DBUS_NAME),
        ..Screen::default()
    }));
    let task = start(&paths, &ep, &screen);
    let mut c = connect(&ep).await;
    c.call(methods::WALLPAPER_SET, json!({"folder": "olas"}))
        .await
        .unwrap();
    let st = c.call(methods::STATUS, Value::Null).await.unwrap();
    assert_eq!(
        st["pause"]["windows"]["rules_problem"],
        json!("rules_dbus_name")
    );
    let r = c.call(methods::APPS_LIST, Value::Null).await;
    assert_eq!(code(r), codes::RULES_DBUS_NAME);
    let rule = app_rule("a", "open", "pause", "all");
    c.call(methods::PAUSE_SET, json!({"rules": [rule]}))
        .await
        .unwrap();
    c.call(methods::PLAYBACK_PAUSE, Value::Null).await.unwrap();
    assert!(screen.lock().unwrap().paused.contains("DP-1"));
    c.call(methods::PLAYBACK_RESUME, Value::Null).await.unwrap();
    // El nombre quedó libre: al volver a preguntar ya se puede.
    screen.lock().unwrap().no_rules = None;
    let (r, ()) = tokio::join!(c.call(methods::APPS_LIST, Value::Null), async {
        tokio::time::sleep(Duration::from_millis(200)).await;
        windows(&screen, &[("a", &[], false)]);
    });
    assert_eq!(r.unwrap()["items"][0]["app"], json!("a"));
    wait_for(|| screen.lock().unwrap().paused.contains("DP-1")).await;
    let st = c.call(methods::STATUS, Value::Null).await.unwrap();
    assert_eq!(st["pause"]["windows"]["rules_problem"], Value::Null);
    stop(c, task).await;
}

/// Sin `ffmpeg` no hay copia liviana: se pausa y se dice.
#[tokio::test]
async fn copia_liviana_que_no_se_puede_hacer() {
    let t = tempfile::tempdir().unwrap();
    let paths = Paths::under(t.path());
    let ep = endpoint(t.path());
    video_wallpaper(&paths.default_wallpapers_dir(), "olas");
    let screen: Shared = Arc::new(Mutex::new(Screen {
        outputs: vec![out("DP-1", 100, 50, 120)],
        plays_video: true,
        pauses: true,
        ..Screen::default()
    }));
    let task = start(&paths, &ep, &screen);
    let mut c = connect(&ep).await;
    c.call(methods::WALLPAPER_SET, json!({"folder": "olas"}))
        .await
        .unwrap();
    let light = |st: &Value| st["pause"]["windows"]["light"].clone();
    let rule = app_rule("juego.exe", "open", "light", "all");
    c.call(methods::PAUSE_SET, json!({"rules": [rule]}))
        .await
        .unwrap();
    // Todavía no se sabe qué hay abierto: no se convierte nada.
    let st = c.call(methods::STATUS, Value::Null).await.unwrap();
    assert_eq!(light(&st), json!("waiting"));
    windows(&screen, &[]);
    for _ in 0..200 {
        let st = c.call(methods::STATUS, Value::Null).await.unwrap();
        if light(&st) == json!("copy_unavailable") {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let st = c.call(methods::STATUS, Value::Null).await.unwrap();
    assert_eq!(light(&st), json!("copy_unavailable"));
    windows(&screen, &[("juego.exe", &["DP-1"], true)]);
    wait_for(|| screen.lock().unwrap().paused.contains("DP-1")).await;
    let list = outputs_of(&mut c).await;
    assert_eq!(field(&list, "DP-1", "paused_app"), json!("El juego.exe"));
    assert_eq!(field(&list, "DP-1", "light_app"), Value::Null);
    stop(c, task).await;
}

/// La copia liviana de una regla: se prepara con la app cerrada, se usa mientras está, y se vuelve
/// al original un rato después.
#[cfg(unix)]
#[tokio::test]
async fn copia_liviana_por_regla() {
    let t = tempfile::tempdir().unwrap();
    let paths = Paths::under(t.path());
    let ep = endpoint(t.path());
    video_wallpaper(&paths.default_wallpapers_dir(), "olas");
    let screen: Shared = Arc::new(Mutex::new(Screen {
        outputs: vec![out("DP-1", 1920, 1080, 120)],
        plays_video: true,
        pauses: true,
        ..Screen::default()
    }));
    let env = miraishin_daemon::VideoEnv {
        no_real_gpu: false,
        ffmpeg: Some(fake_ffmpeg(t.path(), false)),
        check_delays: Vec::new(),
        light_grace: Duration::from_millis(600),
    };
    let task = start_with(&paths, &ep, &screen, env);
    let mut c = connect(&ep).await;
    c.call(methods::WALLPAPER_SET, json!({"folder": "olas"}))
        .await
        .unwrap();
    let on_light = || {
        playing(&screen, "DP-1")
            .unwrap()
            .contains("rule-1280x720-30-")
    };
    let copies = || miraishin_daemon::copies::rule_copies(&paths.video_copies_dir()).len();
    windows(&screen, &[]);
    let rule = app_rule("juego.exe", "front", "light", "all");
    // Con la app abierta desde antes no se convierte: se pausa.
    c.call(methods::PAUSE_SET, json!({"rules": [rule]}))
        .await
        .unwrap();
    windows(&screen, &[("juego.exe", &["DP-1"], true)]);
    wait_for(|| screen.lock().unwrap().paused.contains("DP-1")).await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(copies(), 0);
    // Tampoco abierta pero sin estar al frente.
    windows(&screen, &[("juego.exe", &["DP-1"], false)]);
    wait_for(|| screen.lock().unwrap().paused.is_empty()).await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(copies(), 0);
    windows(&screen, &[]);
    wait_for(|| copies() == 1).await;
    outputs_of(&mut c).await;
    assert!(!on_light(), "nadie la pide todavía");

    windows(&screen, &[("juego.exe", &["DP-1"], true)]);
    wait_for(on_light).await;
    let list = outputs_of(&mut c).await;
    assert_eq!(paused(&list, "DP-1"), Value::Null);
    assert_eq!(field(&list, "DP-1", "light_app"), json!("El juego.exe"));

    // Ir y volver enseguida no vuelve a empezar el video.
    let count = || screen.lock().unwrap().history.len();
    let before = count();
    windows(&screen, &[("juego.exe", &["DP-1"], false)]);
    tokio::time::sleep(Duration::from_millis(200)).await;
    windows(&screen, &[("juego.exe", &["DP-1"], true)]);
    tokio::time::sleep(Duration::from_millis(700)).await;
    assert!(on_light() && count() == before);
    // Con otra regla que pausa, gana la pausa y no se cambia de archivo.
    let pause = app_rule("juego.exe", "open", "pause", "all");
    c.call(methods::PAUSE_SET, json!({"rules": [rule, pause]}))
        .await
        .unwrap();
    assert!(screen.lock().unwrap().paused.contains("DP-1") && count() == before);
    c.call(methods::PAUSE_SET, json!({"rules": [rule]}))
        .await
        .unwrap();
    // Se cerró: pasado el rato, el original.
    windows(&screen, &[]);
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(on_light());
    wait_for(|| !on_light()).await;
    assert_eq!(count(), before + 1);
    // Sin la regla, la copia sobra (se borra al rato, o al apagarse).
    c.call(methods::PAUSE_SET, json!({"rules": []}))
        .await
        .unwrap();
    stop(c, task).await;
    assert_eq!(copies(), 0);
}

/// Si un video deja de verse después de puesto, se avisa sin que nadie pregunte (fase 4.3).
#[tokio::test]
async fn problema_del_video_se_avisa() {
    let t = tempfile::tempdir().unwrap();
    let paths = Paths::under(t.path());
    let ep = endpoint(t.path());
    video_wallpaper(&paths.default_wallpapers_dir(), "olas");
    let screen: Shared = Arc::new(Mutex::new(Screen {
        outputs: vec![out("DP-1", 100, 50, 120)],
        plays_video: true,
        ..Screen::default()
    }));
    let env = miraishin_daemon::VideoEnv {
        check_delays: vec![Duration::from_millis(300)],
        light_grace: Duration::from_millis(300),
        ..test_video_env()
    };
    let task = start_with(&paths, &ep, &screen, env);
    let mut c = connect(&ep).await;
    c.call(methods::WALLPAPER_SET, json!({"folder": "olas"}))
        .await
        .unwrap();
    screen
        .lock()
        .unwrap()
        .video_problems
        .insert("DP-1".into(), "video_unplayable".into());
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            let e = c.next_event().await.unwrap();
            if e.event == events::OUTPUTS_CHANGED
                && e.data["items"][0]["problem"] == json!("video_unplayable")
            {
                break;
            }
        }
    })
    .await
    .unwrap();
    stop(c, task).await;
}

#[cfg(unix)]
fn playback_of(screen: &Shared) -> Option<PlaybackSettings> {
    screen.lock().unwrap().playback
}

/// Velocidad, brillo y límite de cuadros (fase 3.5).
#[cfg(unix)]
#[tokio::test]
async fn velocidad_brillo_y_cuadros() {
    let t = tempfile::tempdir().unwrap();
    let paths = Paths::under(t.path());
    let ep = endpoint(t.path());
    let wall = paths.default_wallpapers_dir();
    video_wallpaper(&wall, "olas");
    let original = wall.join("olas/v.mp4").to_string_lossy().into_owned();
    let env = |ffmpeg| miraishin_daemon::VideoEnv {
        no_real_gpu: false,
        ffmpeg: Some(ffmpeg),
        check_delays: Vec::new(),
        light_grace: Duration::from_millis(300),
    };
    let new_screen = |by_copy: bool, knows: bool| -> Shared {
        Arc::new(Mutex::new(Screen {
            outputs: vec![out("DP-1", 10, 10, 120)],
            plays_video: true,
            knows_playback: knows,
            fps_by_copy: by_copy,
            ..Screen::default()
        }))
    };

    // 1. Como Sway: la superficie hace todo, el límite incluido (sin copia).
    let screen = new_screen(false, true);
    let task = start_with(&paths, &ep, &screen, env(fake_ffmpeg(t.path(), false)));
    let mut c = connect(&ep).await;
    assert_eq!(playback_of(&screen), Some(PlaybackSettings::default()));
    let st = c.call(methods::STATUS, Value::Null).await.unwrap();
    assert_eq!(
        st["playback"],
        json!({"speed": 1.0, "brightness": 0, "fps_limit": 0, "fps_by_copy": false,
               "supported": true, "not_saved": false})
    );
    c.call(methods::WALLPAPER_SET, json!({"folder": "olas"}))
        .await
        .unwrap();
    let r = c
        .call(methods::PLAYBACK_SET, json!({"speed": 1.5}))
        .await
        .unwrap();
    assert_eq!(
        (r["speed"].clone(), r["supported"].clone()),
        (json!(1.5), json!(true))
    );
    c.call(
        methods::PLAYBACK_SET,
        json!({"brightness": -30, "fps_limit": 30}),
    )
    .await
    .unwrap();
    assert_eq!(
        playback_of(&screen),
        Some(PlaybackSettings {
            speed: 1.5,
            brightness: -30,
            fps_limit: 30
        })
    );
    assert_eq!(playing(&screen, "DP-1").as_deref(), Some(original.as_str()));
    assert_eq!(
        screen.lock().unwrap().history.len(),
        1,
        "sin volver a ponerlo"
    );
    // Fuera de rango: error y no cambia nada.
    for bad in [
        json!({"brightness": 101}),
        json!({"speed": 0.1}),
        json!({"fps_limit": 241}),
        json!({"speed": 2, "fps_limit": -1}),
    ] {
        assert_eq!(
            code(c.call(methods::PLAYBACK_SET, bad).await),
            codes::OUT_OF_RANGE
        );
    }
    assert_eq!(playback_of(&screen).unwrap().speed, 1.5);
    let text = std::fs::read_to_string(paths.settings_file()).unwrap();
    assert!(
        text.contains("speed = 1.5")
            && text.contains("brightness = -30")
            && text.contains("fps_limit = 30"),
        "{text}"
    );
    stop(c, task).await;

    // 2. Al volver a arrancar, la superficie recibe lo guardado.
    let screen = new_screen(false, true);
    let task = start_with(&paths, &ep, &screen, env(fake_ffmpeg(t.path(), false)));
    let mut c = connect(&ep).await;
    assert_eq!(playback_of(&screen).unwrap().fps_limit, 30);
    c.call(
        methods::PLAYBACK_SET,
        json!({"speed": 1, "brightness": 0, "fps_limit": 0}),
    )
    .await
    .unwrap();
    stop(c, task).await;

    // 3. Como KDE: el límite va con una copia. El video es de 30 cuadros (ffmpeg falso).
    let screen = new_screen(true, true);
    let task = start_with(&paths, &ep, &screen, env(fake_ffmpeg(t.path(), false)));
    let mut c = connect(&ep).await;
    wait_for(|| playing(&screen, "DP-1").as_deref() == Some(original.as_str())).await;
    // Límite 30 con un video de 30: no hace falta copia.
    let r = c
        .call(methods::PLAYBACK_SET, json!({"fps_limit": 30}))
        .await
        .unwrap();
    assert_eq!(r["fps_by_copy"], json!(true));
    assert_eq!(playing(&screen, "DP-1").as_deref(), Some(original.as_str()));
    // Límite 24: copia del tamaño de la pantalla (10×10 px) a 24 cuadros.
    c.call(methods::PLAYBACK_SET, json!({"fps_limit": 24}))
        .await
        .unwrap();
    wait_for(|| playing(&screen, "DP-1").is_some_and(|p| p.contains("/10x10-24-"))).await;
    let list = c.call(methods::OUTPUTS_LIST, Value::Null).await.unwrap();
    assert_eq!(list["items"][0]["fps_copy"], json!(24));
    // La superficie no recibe el límite como algo que deba hacer ella, pero sí lo demás.
    assert_eq!(playback_of(&screen).unwrap().fps_limit, 24);
    // Sin límite: vuelve el original.
    c.call(methods::PLAYBACK_SET, json!({"fps_limit": 0}))
        .await
        .unwrap();
    wait_for(|| playing(&screen, "DP-1").as_deref() == Some(original.as_str())).await;
    let list = c.call(methods::OUTPUTS_LIST, Value::Null).await.unwrap();
    assert_eq!(list["items"][0]["fps_copy"], Value::Null);
    stop(c, task).await;

    // 4. Como KDE, pero la copia falla: sigue el original sin límite (no el color de respaldo).
    std::fs::remove_dir_all(paths.video_copies_dir()).ok();
    let screen = new_screen(true, true);
    let task = start_with(&paths, &ep, &screen, env(fake_ffmpeg(t.path(), true)));
    let mut c = connect(&ep).await;
    wait_for(|| playing(&screen, "DP-1").is_some()).await;
    c.call(methods::PLAYBACK_SET, json!({"fps_limit": 15}))
        .await
        .unwrap();
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(playing(&screen, "DP-1").as_deref(), Some(original.as_str()));
    let list = c.call(methods::OUTPUTS_LIST, Value::Null).await.unwrap();
    assert_eq!(list["items"][0]["problem"], Value::Null);
    assert_eq!(list["items"][0]["fps_copy"], Value::Null);
    stop(c, task).await;

    // 5. Una superficie que no sabe: se guarda igual y se avisa.
    let screen = new_screen(false, false);
    let task = start_with(&paths, &ep, &screen, env(fake_ffmpeg(t.path(), false)));
    let mut c = connect(&ep).await;
    let r = c
        .call(methods::PLAYBACK_SET, json!({"speed": 2}))
        .await
        .unwrap();
    assert_eq!(r["supported"], json!(false));
    assert!(std::fs::read_to_string(paths.settings_file())
        .unwrap()
        .contains("speed = 2"));
    stop(c, task).await;
}

/// Volver a elegir un fondo que no se pudo mostrar lo intenta otra vez (fase 4.3).
#[tokio::test]
async fn volver_a_elegir_reintenta() {
    let t = tempfile::tempdir().unwrap();
    let paths = Paths::under(t.path());
    let ep = endpoint(t.path());
    let wall = paths.default_wallpapers_dir();
    image_wallpaper(&wall, "rojo", RED);
    let file = wall.join("rojo/a.png");
    let good = std::fs::read(&file).unwrap();
    let screen: Shared = Arc::new(Mutex::new(Screen {
        outputs: vec![out("DP-1", 100, 50, 120)],
        ..Screen::default()
    }));
    let task = start(&paths, &ep, &screen);
    let mut c = connect(&ep).await;
    std::fs::write(&file, b"x").unwrap();
    let set = json!({ "folder": "rojo", "output": "DP-1" });
    let r = c.call(methods::WALLPAPER_SET, set.clone()).await.unwrap();
    assert_ne!(r["items"][0]["problem"], Value::Null, "{r}");
    std::fs::write(&file, good).unwrap();
    let r = c.call(methods::WALLPAPER_SET, set).await.unwrap();
    assert_eq!(r["items"][0]["problem"], Value::Null, "{r}");
    assert_eq!(color(&screen, "DP-1"), Some(RED));
    stop(c, task).await;
}

#[tokio::test]
async fn quitar_un_fondo_puesto() {
    let t = tempfile::tempdir().unwrap();
    let paths = Paths::under(t.path());
    let ep = endpoint(t.path());
    let wall = paths.default_wallpapers_dir();
    image_wallpaper(&wall, "rojo", RED);
    image_wallpaper(&wall, "azul", BLUE);
    let screen: Shared = Arc::new(Mutex::new(Screen {
        outputs: vec![out("DP-1", 100, 50, 120), out("HDMI-A-1", 40, 40, 120)],
        ..Screen::default()
    }));
    let task = start(&paths, &ep, &screen);
    let mut c = connect(&ep).await;
    c.call(methods::WALLPAPER_SET, json!({ "folder": "rojo" }))
        .await
        .unwrap();
    c.call(
        methods::WALLPAPER_SET,
        json!({ "folder": "azul", "output": "DP-1" }),
    )
    .await
    .unwrap();

    // El monitor que lo tenía queda sin fondo (no hereda el de «todos»); el otro no cambia.
    c.call(methods::LIBRARY_REMOVE, json!({ "folder": "azul" }))
        .await
        .unwrap();
    assert!(!wall.join("azul").exists());
    let list = c.call(methods::OUTPUTS_LIST, Value::Null).await.unwrap();
    assert_eq!(list["items"][0]["wallpaper"], Value::Null, "{list}");
    assert_eq!(list["items"][0]["problem"], Value::Null, "{list}");
    assert_eq!(list["items"][1]["wallpaper"], json!("rojo"));

    // Y el de todos.
    c.call(methods::LIBRARY_REMOVE, json!({ "folder": "rojo" }))
        .await
        .unwrap();
    let list = c.call(methods::OUTPUTS_LIST, Value::Null).await.unwrap();
    assert_eq!(list["items"][1]["wallpaper"], Value::Null, "{list}");
    assert_eq!(list["all"], Value::Null);
    stop(c, task).await;
}

// ---- Listas (fase 4.4)

const GREEN: [u8; 4] = [0, 255, 0, 255];

/// Dos monitores y tres imágenes; `before` prepara la base antes de que arranque el daemon.
fn lists_setup(
    t: &std::path::Path,
    before: impl FnOnce(&mut miraishin_store::Library),
) -> (Paths, Endpoint, Shared) {
    let paths = Paths::under(t);
    let wall = paths.default_wallpapers_dir();
    image_wallpaper(&wall, "rojo", RED);
    image_wallpaper(&wall, "azul", BLUE);
    image_wallpaper(&wall, "verde", GREEN);
    let now = chrono::Utc::now();
    let (mut lib, _) =
        miraishin_store::Library::open(&paths.library_db(), &paths.backups_dir(), now).unwrap();
    lib.rescan(&wall, now).unwrap();
    before(&mut lib);
    let screen: Shared = Arc::new(Mutex::new(Screen {
        outputs: vec![out("DP-1", 40, 20, 120), out("DP-2", 40, 20, 120)],
        ..Screen::default()
    }));
    (paths, endpoint(t), screen)
}

fn save_list(lib: &mut miraishin_store::Library, every_secs: u64, folders: &[&str]) -> i64 {
    let now = chrono::Utc::now();
    let id = lib.create_playlist("Lista", every_secs, now).unwrap();
    let list = miraishin_store::Playlist {
        id,
        name: "Lista".into(),
        every_secs,
        folders: folders.iter().map(|f| f.to_string()).collect(),
        ..Default::default()
    };
    lib.save_playlist(&list, now).unwrap();
    id
}

#[tokio::test]
async fn listas_crear_cambiar_y_usar() {
    let t = tempfile::tempdir().unwrap();
    let (paths, ep, screen) = lists_setup(t.path(), |_| {});
    let task = start(&paths, &ep, &screen);
    let mut c = connect(&ep).await;

    let r = c
        .call(
            methods::PLAYLISTS_CREATE,
            json!({"name": " Noche ", "folders": ["rojo"]}),
        )
        .await
        .unwrap();
    assert_eq!(
        (&r["name"], &r["every_secs"]),
        (&json!("Noche"), &json!(1800))
    );
    let id = r["id"].clone();
    let empty = c
        .call(methods::PLAYLISTS_CREATE, json!({"name": "Vacía"}))
        .await
        .unwrap()["id"]
        .clone();

    // Lo que no sirve no cambia nada.
    for (method, params, want) in [
        (
            methods::PLAYLISTS_CREATE,
            json!({"name": "  "}),
            codes::PLAYLIST_BAD_NAME,
        ),
        (
            methods::PLAYLISTS_CREATE,
            json!({"name": "x", "folders": ["no-esta"]}),
            codes::WALLPAPER_NOT_FOUND,
        ),
        (
            methods::PLAYLISTS_UPDATE,
            json!({"id": id, "shuffle": true, "every_secs": 5}),
            codes::OUT_OF_RANGE,
        ),
        (
            methods::PLAYLISTS_ADD,
            json!({"id": 99, "folder": "rojo"}),
            codes::PLAYLIST_NOT_FOUND,
        ),
        (
            methods::PLAYLISTS_PLAY,
            json!({"id": empty}),
            codes::PLAYLIST_EMPTY,
        ),
        (
            methods::PLAYLISTS_PLAY,
            json!({"id": id, "output": "DP-9"}),
            codes::UNKNOWN_OUTPUT,
        ),
        (
            methods::PLAYLISTS_DELETE,
            json!({"id": 99}),
            codes::PLAYLIST_NOT_FOUND,
        ),
    ] {
        assert_eq!(code(c.call(method, params).await), want);
    }

    let add = json!({"id": id, "folder": "azul"});
    c.call(methods::PLAYLISTS_ADD, add.clone()).await.unwrap();
    let r = c.call(methods::PLAYLISTS_ADD, add).await.unwrap();
    assert_eq!(r["folders"], json!(["rojo", "azul"]), "una sola vez");
    assert_eq!(r["shuffle"], json!(false));
    let r = c
        .call(
            methods::PLAYLISTS_UPDATE,
            json!({"id": id, "folders": ["azul", "verde", "rojo"], "every_secs": 60}),
        )
        .await
        .unwrap();
    assert_eq!(r["folders"], json!(["azul", "verde", "rojo"]));

    // En todos, y después un fondo fijo en uno: ese sale de la lista.
    let r = c
        .call(methods::PLAYLISTS_PLAY, json!({"id": id}))
        .await
        .unwrap();
    assert_eq!((&r["all"], &r["all_playlist"]), (&json!("azul"), &id));
    assert_eq!(r["items"][1]["playlist"], id);
    assert_eq!(color(&screen, "DP-1"), Some(BLUE));
    let r = c
        .call(
            methods::WALLPAPER_SET,
            json!({"folder": "rojo", "output": "DP-2"}),
        )
        .await
        .unwrap();
    assert_eq!(r["items"][0]["playlist"], id);
    assert_eq!(r["items"][1]["playlist"], Value::Null);
    let r = c.call(methods::PLAYLISTS_LIST, Value::Null).await.unwrap();
    let used = &r["items"][0]["uses"][0];
    assert_eq!(
        (&used["output"], &used["waiting"]),
        (&Value::Null, &json!(false))
    );
    let next = chrono::DateTime::parse_from_rfc3339(used["next_at"].as_str().unwrap()).unwrap();
    let left = (next.with_timezone(&chrono::Utc) - chrono::Utc::now()).num_seconds();
    assert!((50..=61).contains(&left), "{left}");

    // Sacar de la lista el que se ve: cambia sin esperar.
    c.call(
        methods::PLAYLISTS_UPDATE,
        json!({"id": id, "folders": ["verde", "rojo"]}),
    )
    .await
    .unwrap();
    wait_for(|| color(&screen, "DP-1") == Some(GREEN)).await;
    // Quitarlo de la biblioteca: igual, y sale de la lista.
    c.call(methods::LIBRARY_REMOVE, json!({"folder": "verde"}))
        .await
        .unwrap();
    wait_for(|| color(&screen, "DP-1") == Some(RED)).await;
    let r = c.call(methods::PLAYLISTS_LIST, Value::Null).await.unwrap();
    assert_eq!(r["items"][0]["folders"], json!(["rojo"]));
    // Con un solo fondo no hay próximo cambio.
    assert_eq!(r["items"][0]["uses"][0]["next_at"], Value::Null);

    // Dejar de usarla conserva el fondo.
    let r = c.call(methods::PLAYLISTS_STOP, Value::Null).await.unwrap();
    assert_eq!(
        (&r["all"], &r["all_playlist"]),
        (&json!("rojo"), &Value::Null)
    );
    assert_eq!(color(&screen, "DP-1"), Some(RED));
    c.call(methods::PLAYLISTS_DELETE, json!({"id": id}))
        .await
        .unwrap();
    let r = c.call(methods::PLAYLISTS_LIST, Value::Null).await.unwrap();
    assert_eq!(r["items"].as_array().unwrap().len(), 1);
    stop(c, task).await;
}

#[tokio::test]
async fn siguiente_a_mano() {
    let t = tempfile::tempdir().unwrap();
    let paths = Paths::under(t.path());
    let wall = paths.default_wallpapers_dir();
    for (folder, rgba) in [("rojo", RED), ("azul", BLUE)] {
        image_wallpaper(&wall, folder, rgba);
    }
    let screen: Shared = Arc::new(Mutex::new(Screen {
        outputs: vec![out("DP-1", 20, 20, 120), out("DP-2", 20, 20, 120)],
        ..Screen::default()
    }));
    let ep = endpoint(t.path());
    let task = start(&paths, &ep, &screen);
    let mut c = connect(&ep).await;
    let r = c.call(methods::PLAYLISTS_NEXT, Value::Null).await;
    assert_eq!(code(r), codes::PLAYLIST_NOT_IN_USE);

    let mut ids = Vec::new();
    for folders in [
        json!(["rojo", "azul"]),
        json!(["azul", "rojo"]),
        json!(["rojo"]),
    ] {
        let made = c
            .call(
                methods::PLAYLISTS_CREATE,
                json!({"name": "x", "folders": folders}),
            )
            .await
            .unwrap();
        ids.push(made["id"].clone());
    }
    // Con una lista en cada monitor, avanzan las dos.
    for (n, output) in ["DP-1", "DP-2"].iter().enumerate() {
        c.call(
            methods::PLAYLISTS_PLAY,
            json!({"id": ids[n], "output": output}),
        )
        .await
        .unwrap();
    }
    let both = |screen: &Shared| (color(screen, "DP-1"), color(screen, "DP-2"));
    assert_eq!(both(&screen), (Some(RED), Some(BLUE)));
    let list = c.call(methods::PLAYLISTS_NEXT, Value::Null).await.unwrap();
    assert_eq!(both(&screen), (Some(BLUE), Some(RED)));
    assert_eq!(list["items"][0]["wallpaper"], json!("azul"));
    // Después del último, el primero.
    c.call(methods::PLAYLISTS_NEXT, Value::Null).await.unwrap();
    assert_eq!(both(&screen), (Some(RED), Some(BLUE)));

    // Una lista con un solo fondo no tiene a dónde ir.
    c.call(methods::PLAYLISTS_STOP, Value::Null).await.unwrap();
    for output in ["DP-1", "DP-2"] {
        c.call(
            methods::PLAYLISTS_PLAY,
            json!({"id": ids[2], "output": output}),
        )
        .await
        .unwrap();
    }
    let r = c.call(methods::PLAYLISTS_NEXT, Value::Null).await;
    assert_eq!(code(r), codes::PLAYLIST_NO_OTHER);
    assert_eq!(both(&screen), (Some(RED), Some(RED)));
    stop(c, task).await;
}

/// Lo que ya tocaba con el daemon apagado cambia al arrancar, una sola vez; y lo que falta se
/// espera de verdad, sin que nadie lo pida.
#[tokio::test]
async fn listas_cambian_solas() {
    let t = tempfile::tempdir().unwrap();
    let ago = |secs| chrono::Utc::now() - chrono::Duration::seconds(secs);
    let (paths, ep, screen) = lists_setup(t.path(), |lib| {
        let id = save_list(lib, 60, &["rojo", "verde", "azul"]);
        lib.play("DP-1", id, "rojo", "fill", &[], ago(100_000))
            .unwrap();
        lib.play("DP-2", id, "azul", "fill", &[], ago(57)).unwrap();
    });
    let task = start(&paths, &ep, &screen);
    let mut c = connect(&ep).await;
    wait_for(|| color(&screen, "DP-1") == Some(GREEN)).await;
    assert_eq!(color(&screen, "DP-2"), Some(BLUE), "todavía no le toca");
    tokio::time::sleep(Duration::from_secs(4)).await;
    assert_eq!(color(&screen, "DP-2"), Some(RED), "da la vuelta");
    assert_eq!(color(&screen, "DP-1"), Some(GREEN));
    let mut told = false;
    while let Ok(Ok(e)) = tokio::time::timeout(Duration::from_millis(200), c.next_event()).await {
        told |= e.event == events::PLAYLISTS_CHANGED;
    }
    assert!(told);
    stop(c, task).await;
}

/// Nadie mira: no se cambia. Al volver, cambia si ya tocaba.
#[tokio::test]
async fn listas_esperan_si_nadie_mira() {
    use miraishin_daemon::session::{LockState, SessionEvent, SessionSink};
    let t = tempfile::tempdir().unwrap();
    let (paths, ep, screen) = lists_setup(t.path(), |lib| {
        let id = save_list(lib, 60, &["rojo", "verde"]);
        let at = chrono::Utc::now() - chrono::Duration::seconds(58);
        lib.play("DP-1", id, "rojo", "fill", &[], at).unwrap();
    });
    let session: Arc<Mutex<Option<SessionSink>>> = Arc::default();
    let keep = session.clone();
    let task = start_full(
        &paths,
        &ep,
        &screen,
        test_video_env(),
        miraishin_daemon::power::none(),
        Box::new(move |sink| {
            sink(SessionEvent::Lock(LockState::Locked));
            *keep.lock().unwrap() = Some(sink);
        }),
    );
    let mut c = connect(&ep).await;
    let send = |e: SessionEvent| (session.lock().unwrap().as_ref().unwrap())(e);
    tokio::time::sleep(Duration::from_secs(3)).await;
    assert_eq!(color(&screen, "DP-1"), Some(RED));
    let r = c.call(methods::PLAYLISTS_LIST, Value::Null).await.unwrap();
    assert_eq!(r["items"][0]["uses"][0]["waiting"], json!(true));

    // Desbloqueado pero con esa pantalla apagada: sigue esperando.
    let power = |off| {
        let mut s = screen.lock().unwrap();
        (s.sink.as_mut().unwrap())(SurfaceEvent::ScreenPower {
            output: "DP-1".into(),
            off,
        });
    };
    power(true);
    send(SessionEvent::Lock(LockState::Unlocked));
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(color(&screen, "DP-1"), Some(RED));
    power(false);
    wait_for(|| color(&screen, "DP-1") == Some(GREEN)).await;
    stop(c, task).await;
}

/// El minuto del día que marca el reloj del equipo, corrido `by` minutos.
fn clock(by: i64) -> i64 {
    use chrono::Timelike;
    let now = chrono::Local::now();
    (i64::from(now.hour() * 60 + now.minute()) + by).rem_euclid(24 * 60)
}

/// Un fondo que ya no está en la biblioteca (un disco sin conectar) no impide pasar a horas.
#[tokio::test]
async fn a_horas_aunque_falte_un_fondo() {
    let t = tempfile::tempdir().unwrap();
    let (paths, ep, screen) = lists_setup(t.path(), |lib| {
        save_list(lib, 3600, &["rojo", "azul", "verde"]);
    });
    std::fs::remove_dir_all(paths.default_wallpapers_dir().join("azul")).unwrap();
    let task = start(&paths, &ep, &screen);
    let mut c = connect(&ep).await;
    c.call(methods::LIBRARY_RESCAN, Value::Null).await.unwrap();

    // Como lo manda la app la primera vez: las franjas ya armadas, con todos los de la lista.
    let all = json!(["rojo", "azul", "verde"]);
    let slots = json!([{"start": 360, "folders": all}, {"start": 720, "folders": []}]);
    let hours = |slots| json!({"id": 1, "by_hour": true, "slots": slots});
    let r = c.call(methods::PLAYLISTS_UPDATE, hours(slots)).await;
    let r = r.unwrap();
    assert_eq!(r["by_hour"], true);
    assert_eq!(r["slots"][0]["folders"], all);
    assert_eq!(r["folders"], all, "vuelve cuando vuelva el disco");
    // Uno que nunca estuvo en la lista sigue sin valer.
    let slots = json!([{"start": 360, "folders": ["no-esta"]}]);
    let r = c.call(methods::PLAYLISTS_UPDATE, hours(slots)).await;
    assert_eq!(code(r), codes::WALLPAPER_NOT_FOUND);
    stop(c, task).await;
}

#[tokio::test]
async fn listas_por_hora_y_siguiente_por_monitor() {
    let t = tempfile::tempdir().unwrap();
    let (paths, ep, screen) = lists_setup(t.path(), |lib| {
        save_list(lib, 3600, &["rojo", "azul"]);
        save_list(lib, 3600, &["verde", "rojo"]);
    });
    let task = start(&paths, &ep, &screen);
    let mut c = connect(&ep).await;
    let both = |screen: &Shared| (color(screen, "DP-1"), color(screen, "DP-2"));

    // Al pasar a horas, todo va a la primera de las tres franjas.
    let update = json!({"id": 1, "by_hour": true});
    let r = c.call(methods::PLAYLISTS_UPDATE, update).await.unwrap();
    let starts: Vec<_> = r["slots"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| &s["start"])
        .collect();
    assert_eq!(starts, [360, 720, 1140]);
    assert_eq!(r["slots"][0]["folders"], json!(["rojo", "azul"]));
    assert!(r["slot_now"].is_number() && r["slot_ends_at"].is_string());

    // Lo que no sirve no cambia nada.
    let slot = |start: i64, folders: &[&str]| json!({"start": start, "folders": folders});
    for (slots, want) in [
        (json!([]), codes::PLAYLIST_SLOTS),
        (
            json!([slot(5, &[]), slot(5, &[])]),
            codes::PLAYLIST_SAME_HOUR,
        ),
        (json!([slot(1440, &[])]), codes::OUT_OF_RANGE),
        (json!([slot(5, &["no-esta"])]), codes::WALLPAPER_NOT_FOUND),
    ] {
        let r = c.call(methods::PLAYLISTS_UPDATE, json!({"id": 1, "slots": slots}));
        assert_eq!(code(r.await), want);
    }

    // Ahora corre la primera; la otra empieza en una hora.
    let slots = json!([
        slot(clock(-60), &["rojo", "azul"]),
        slot(clock(60), &["verde"])
    ]);
    let r = c
        .call(methods::PLAYLISTS_UPDATE, json!({"id": 1, "slots": slots}))
        .await
        .unwrap();
    let mut slots = r["slots"].clone();
    let at = |slots: &Value, first: &str| {
        let slots = slots.as_array().unwrap();
        slots
            .iter()
            .position(|s| s["folders"][0] == *first)
            .unwrap()
    };
    assert_eq!(r["slot_now"], slots[at(&slots, "rojo")]["id"]);
    c.call(methods::PLAYLISTS_PLAY, json!({"id": 1}))
        .await
        .unwrap();
    assert_eq!(both(&screen), (Some(RED), Some(RED)));

    // Uno que sigue la de todos: avanzan los dos, dentro de la franja.
    let on = |output: &str| json!({ "output": output });
    c.call(methods::PLAYLISTS_NEXT, on("DP-2")).await.unwrap();
    assert_eq!(both(&screen), (Some(BLUE), Some(BLUE)));
    // Con su propia lista, solo ese; y por lista, donde se use.
    c.call(methods::PLAYLISTS_PLAY, json!({"id": 2, "output": "DP-2"}))
        .await
        .unwrap();
    c.call(methods::PLAYLISTS_NEXT, on("DP-2")).await.unwrap();
    assert_eq!(both(&screen), (Some(BLUE), Some(RED)));
    c.call(methods::PLAYLISTS_NEXT, json!({"id": 1}))
        .await
        .unwrap();
    assert_eq!(both(&screen), (Some(RED), Some(RED)));
    assert_eq!(
        code(c.call(methods::PLAYLISTS_NEXT, on("DP-9")).await),
        codes::UNKNOWN_OUTPUT
    );
    let r = c.call(methods::PLAYLISTS_NEXT, json!({"id": 9})).await;
    assert_eq!(code(r), codes::PLAYLIST_NOT_IN_USE);

    // Se adelanta la otra franja: ya es su hora.
    let green = at(&slots, "verde");
    slots[green]["start"] = json!(clock(-1));
    c.call(methods::PLAYLISTS_UPDATE, json!({"id": 1, "slots": slots}))
        .await
        .unwrap();
    wait_for(|| both(&screen) == (Some(GREEN), Some(RED))).await;
    let r = c.call(methods::PLAYLISTS_NEXT, on("DP-1")).await;
    assert_eq!(code(r), codes::PLAYLIST_NO_OTHER);
    let r = c.call(methods::PLAYLISTS_LIST, Value::Null).await.unwrap();
    assert_eq!(r["items"][0]["uses"][0]["can_next"], json!(false));
    assert_eq!(r["items"][1]["uses"][0]["can_next"], json!(true));

    // Añadir en una franja, y volver a cambiar cada cierto tiempo.
    let add = json!({"id": 1, "folder": "azul", "slot": r["items"][0]["slot_now"]});
    let r = c.call(methods::PLAYLISTS_ADD, add).await.unwrap();
    assert_eq!(
        r["slots"][at(&r["slots"], "verde")]["folders"],
        json!(["verde", "azul"])
    );
    let back = json!({"id": 1, "by_hour": false});
    let r = c.call(methods::PLAYLISTS_UPDATE, back).await.unwrap();
    assert_eq!(r["folders"].as_array().unwrap().len(), 3);
    assert_eq!(r["slots"].as_array().unwrap().len(), 2, "se recuerdan");
    // A horas con las franjas ya armadas: valen sus fondos, y lo que falta va a la primera.
    let slots = json!([slot(60, &["verde"]), slot(120, &["azul"])]);
    let hours = json!({"id": 2, "by_hour": true, "slots": slots});
    let r = c.call(methods::PLAYLISTS_UPDATE, hours).await.unwrap();
    assert_eq!(r["slots"][0]["folders"], json!(["verde", "rojo"]));
    assert_eq!(r["folders"], json!(["verde", "rojo", "azul"]));
    stop(c, task).await;
}

/// Una lista por hora puesta ayer: la franja de ahora es la de «hoy» y quedó en la de «ayer».
fn left_yesterday(lib: &mut miraishin_store::Library, today: &str, yesterday: &str) {
    let now = chrono::Utc::now();
    let id = save_list(lib, 3600, &[today, yesterday]);
    let mut list = lib.playlist(id).unwrap().unwrap();
    list.by_hour = true;
    list.slots = [(clock(-60), today), (clock(60), yesterday)]
        .map(|(start, folder)| miraishin_store::Slot {
            start: start as u16,
            folders: vec![folder.into()],
            ..Default::default()
        })
        .to_vec();
    lib.save_playlist(&list, now).unwrap();
    let slots = lib.playlist(id).unwrap().unwrap().slots;
    let last = slots.iter().find(|s| s.folders[0] == yesterday).unwrap().id;
    lib.play("*", id, yesterday, "fill", &[], now).unwrap();
    lib.slot_turn("*", last, yesterday, &[]).unwrap();
}

/// Al encender no aparece primero el fondo de otra hora.
#[tokio::test]
async fn al_arrancar_va_directo_al_de_la_hora() {
    let t = tempfile::tempdir().unwrap();
    let paths = Paths::under(t.path());
    let ep = endpoint(t.path());
    let wall = paths.default_wallpapers_dir();
    for folder in ["hoy", "ayer"] {
        video_wallpaper(&wall, folder);
    }
    let now = chrono::Utc::now();
    let (mut lib, _) =
        miraishin_store::Library::open(&paths.library_db(), &paths.backups_dir(), now).unwrap();
    lib.rescan(&wall, now).unwrap();
    left_yesterday(&mut lib, "hoy", "ayer");
    drop(lib);
    let screen: Shared = Arc::new(Mutex::new(Screen {
        outputs: vec![out("DP-1", 100, 50, 120)],
        plays_video: true,
        ..Screen::default()
    }));
    let task = start(&paths, &ep, &screen);
    let c = connect(&ep).await;
    wait_for(|| !screen.lock().unwrap().history.is_empty()).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    let shown = screen.lock().unwrap().history.clone();
    assert!(!shown.iter().any(|h| h.contains("ayer")), "{shown:?}");
    stop(c, task).await;
}

/// Al despertar se mira la hora ya, también sin pantalla bloqueada ni aviso de que se dormía.
#[tokio::test]
async fn al_despertar_va_directo_al_de_la_hora() {
    use miraishin_daemon::session::{SessionEvent, SessionSink};
    let t = tempfile::tempdir().unwrap();
    let (paths, ep, screen) = lists_setup(t.path(), |lib| left_yesterday(lib, "rojo", "azul"));
    let session: Arc<Mutex<Option<SessionSink>>> = Arc::default();
    let keep = session.clone();
    let task = start_full(
        &paths,
        &ep,
        &screen,
        test_video_env(),
        miraishin_daemon::power::none(),
        Box::new(move |sink| *keep.lock().unwrap() = Some(sink)),
    );
    let c = connect(&ep).await;
    wait_for(|| color(&screen, "DP-1") == Some(RED)).await;
    // Al arrancar da más de una vuelta; la hora se cambia cuando ya está quieto.
    tokio::time::sleep(Duration::from_millis(1000)).await;
    // Lo que pasa mientras duerme: llega la otra franja y la espera del servicio no corre.
    let now = chrono::Utc::now();
    let (mut lib, _) =
        miraishin_store::Library::open(&paths.library_db(), &paths.backups_dir(), now).unwrap();
    let mut list = lib.playlists().unwrap().remove(0);
    for s in &mut list.slots {
        s.start = (s.start + 12 * 60) % (24 * 60);
        if s.folders[0] == "azul" {
            s.start = clock(-1) as u16;
        }
    }
    list.slots.sort_by_key(|s| s.start);
    lib.save_playlist(&list, now).unwrap();
    drop(lib);
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(color(&screen, "DP-1"), Some(RED));
    (session.lock().unwrap().as_ref().unwrap())(SessionEvent::Sleep(false));
    wait_for(|| color(&screen, "DP-1") == Some(BLUE)).await;
    stop(c, task).await;
}

/// Alguien pone otro fondo en `output` desde el escritorio. `told`: el complemento avisa.
fn take(screen: &Shared, output: &str, told: bool) {
    let mut s = screen.lock().unwrap();
    s.taken.insert(output.into());
    if told {
        (s.sink.as_mut().unwrap())(SurfaceEvent::Touched);
    }
}

#[tokio::test]
async fn otro_fondo_desde_el_escritorio() {
    let t = tempfile::tempdir().unwrap();
    let paths = Paths::under(t.path());
    let ep = endpoint(t.path());
    let wall = paths.default_wallpapers_dir();
    image_wallpaper(&wall, "rojo", RED);
    image_wallpaper(&wall, "azul", BLUE);
    let screen: Shared = Arc::new(Mutex::new(Screen {
        outputs: vec![out("DP-1", 100, 50, 120), out("DP-2", 100, 50, 120)],
        ..Screen::default()
    }));
    let task = start(&paths, &ep, &screen);
    let mut c = connect(&ep).await;
    let set = |folder: &str, output: Option<&str>| json!({"folder": folder, "output": output});
    let on = |output: &str| json!({ "output": output });

    // Uno sigue lo de todos y el otro tiene el suyo: los dos se sueltan y se recuerda qué había.
    c.call(methods::WALLPAPER_SET, set("rojo", None))
        .await
        .unwrap();
    c.call(methods::WALLPAPER_SET, set("azul", Some("DP-2")))
        .await
        .unwrap();
    take(&screen, "DP-2", true);
    wait_for(|| color(&screen, "DP-2").is_none()).await;
    let list = outputs_of(&mut c).await;
    assert_eq!(field(&list, "DP-2", "wallpaper"), Value::Null);
    assert_eq!(
        field(&list, "DP-2", "released"),
        json!({"wallpaper": "azul", "playlist": null})
    );
    assert_eq!(field(&list, "DP-1", "wallpaper"), json!("rojo"));
    assert_eq!(field(&list, "DP-1", "released"), Value::Null);

    // Al reiniciar el servicio sigue suelto, y nadie toca esa pantalla.
    stop(c, task).await;
    screen.lock().unwrap().cleared.clear();
    let task = start(&paths, &ep, &screen);
    let mut c = connect(&ep).await;
    let list = outputs_of(&mut c).await;
    assert_eq!(field(&list, "DP-2", "released")["wallpaper"], json!("azul"));
    assert_eq!(color(&screen, "DP-2"), None);
    assert!(screen.lock().unwrap().taken.contains("DP-2"));

    // «Volver a poner».
    let list = c
        .call(methods::WALLPAPER_RESTORE, on("DP-2"))
        .await
        .unwrap();
    assert_eq!(field(&list, "DP-2", "wallpaper"), json!("azul"));
    assert_eq!(field(&list, "DP-2", "released"), Value::Null);
    assert_eq!(color(&screen, "DP-2"), Some(BLUE));
    let again = c.call(methods::WALLPAPER_RESTORE, on("DP-2")).await;
    assert_eq!(code(again), codes::WALLPAPER_NOT_FOUND);

    // Sin aviso (Plasma 6.1) también se nota: al mirar los monitores, y antes de cambiar algo.
    take(&screen, "DP-1", false);
    let list = outputs_of(&mut c).await;
    assert_eq!(field(&list, "DP-1", "released")["wallpaper"], json!("rojo"));
    // El que seguía lo de todos vuelve a seguirlo: aquí, lo que haya ahora para todos.
    c.call(methods::WALLPAPER_RESTORE, on("DP-1"))
        .await
        .unwrap();
    assert_eq!(color(&screen, "DP-1"), Some(RED));
    take(&screen, "DP-1", false);
    c.call(methods::LIBRARY_RESCAN, Value::Null).await.unwrap();
    wait_for(|| color(&screen, "DP-1").is_none()).await;

    // Vuelven a elegir el nuestro en el escritorio.
    {
        let mut s = screen.lock().unwrap();
        s.taken.remove("DP-1");
        (s.sink.as_mut().unwrap())(SurfaceEvent::Touched);
    }
    wait_for(|| color(&screen, "DP-1") == Some(RED)).await;

    // Elegir algo para ese monitor, o para todos, también lo recupera.
    take(&screen, "DP-1", false);
    c.call(methods::WALLPAPER_SET, set("azul", Some("DP-1")))
        .await
        .unwrap();
    assert_eq!(color(&screen, "DP-1"), Some(BLUE));
    take(&screen, "DP-1", true);
    take(&screen, "DP-2", true);
    let list = c
        .call(methods::WALLPAPER_SET, set("rojo", None))
        .await
        .unwrap();
    for o in ["DP-1", "DP-2"] {
        assert_eq!(color(&screen, o), Some(RED));
        assert_eq!(field(&list, o, "released"), Value::Null);
    }

    // Se desconecta, y al volver Plasma muestra ahí el de la persona.
    let gone = {
        let mut s = screen.lock().unwrap();
        let o = s.outputs.pop().unwrap();
        (s.sink.as_mut().unwrap())(SurfaceEvent::OutputRemoved {
            name: o.name.clone(),
        });
        o
    };
    while outputs_of(&mut c).await["items"].as_array().unwrap().len() > 1 {}
    {
        let mut s = screen.lock().unwrap();
        s.taken.insert("DP-2".into());
        s.outputs.push(gone.clone());
        (s.sink.as_mut().unwrap())(SurfaceEvent::OutputAdded(gone));
    }
    let list = outputs_of(&mut c).await;
    assert_eq!(field(&list, "DP-2", "released")["wallpaper"], json!("rojo"));
    c.call(methods::WALLPAPER_RESTORE, on("DP-2"))
        .await
        .unwrap();

    // «Salir» no toca el monitor suelto.
    take(&screen, "DP-2", false);
    screen.lock().unwrap().cleared.clear();
    c.call(methods::SHUTDOWN, json!({"clear": true}))
        .await
        .unwrap();
    drop(c);
    task.await.unwrap();
    assert_eq!(screen.lock().unwrap().cleared, ["DP-1"]);
}

/// Con otra actividad de KDE a la vista, solo lo que elige la persona se pone ahí también.
#[tokio::test]
async fn otra_actividad_a_la_vista() {
    let t = tempfile::tempdir().unwrap();
    let paths = Paths::under(t.path());
    let ep = endpoint(t.path());
    let wall = paths.default_wallpapers_dir();
    image_wallpaper(&wall, "rojo", RED);
    image_wallpaper(&wall, "azul", BLUE);
    let screen: Shared = Arc::new(Mutex::new(Screen {
        outputs: vec![out("DP-1", 100, 50, 120), out("DP-2", 100, 50, 120)],
        ..Screen::default()
    }));
    let task = start(&paths, &ep, &screen);
    let mut c = connect(&ep).await;
    let made = json!({"name": "x", "folders": ["rojo", "azul"]});
    let made = c.call(methods::PLAYLISTS_CREATE, made).await.unwrap();
    c.call(methods::PLAYLISTS_PLAY, json!({ "id": made["id"] }))
        .await
        .unwrap();
    let hide = || {
        let mut s = screen.lock().unwrap();
        s.elsewhere = ["DP-1".to_string(), "DP-2".to_string()].into();
        s.claimed.clear();
    };
    hide();
    c.call(methods::PLAYLISTS_NEXT, Value::Null).await.unwrap();
    outputs_of(&mut c).await;
    assert!(screen.lock().unwrap().claimed.is_empty());
    c.call(
        methods::WALLPAPER_SET,
        json!({"folder": "azul", "output": "DP-2"}),
    )
    .await
    .unwrap();
    assert_eq!(screen.lock().unwrap().claimed, ["DP-2"]);
    assert_eq!(color(&screen, "DP-2"), Some(BLUE));
    hide();
    c.call(methods::PLAYLISTS_PLAY, json!({ "id": made["id"] }))
        .await
        .unwrap();
    assert_eq!(screen.lock().unwrap().claimed.len(), 2);
    stop(c, task).await;
}

#[tokio::test]
async fn una_lista_no_tapa_el_fondo_del_escritorio() {
    let t = tempfile::tempdir().unwrap();
    let paths = Paths::under(t.path());
    let ep = endpoint(t.path());
    let wall = paths.default_wallpapers_dir();
    image_wallpaper(&wall, "rojo", RED);
    image_wallpaper(&wall, "azul", BLUE);
    let screen: Shared = Arc::new(Mutex::new(Screen {
        outputs: vec![out("DP-1", 100, 50, 120), out("DP-2", 100, 50, 120)],
        ..Screen::default()
    }));
    let task = start(&paths, &ep, &screen);
    let mut c = connect(&ep).await;
    let made = c
        .call(
            methods::PLAYLISTS_CREATE,
            json!({"name": "x", "folders": ["rojo", "azul"]}),
        )
        .await
        .unwrap();
    let id = made["id"].clone();

    // La lista de todos sigue en los demás.
    c.call(methods::PLAYLISTS_PLAY, json!({ "id": id }))
        .await
        .unwrap();
    take(&screen, "DP-2", false);
    c.call(methods::PLAYLISTS_NEXT, Value::Null).await.unwrap();
    assert_eq!(color(&screen, "DP-1"), Some(BLUE));
    let list = outputs_of(&mut c).await;
    assert_eq!(field(&list, "DP-2", "playlist"), Value::Null);
    assert_eq!(
        field(&list, "DP-2", "released"),
        json!({"wallpaper": "azul", "playlist": id})
    );
    c.call(methods::WALLPAPER_RESTORE, json!({"output": "DP-2"}))
        .await
        .unwrap();
    let list = outputs_of(&mut c).await;
    assert_eq!(field(&list, "DP-2", "playlist"), id);

    // La propia se deja, y «Volver a poner» la usa otra vez.
    c.call(methods::PLAYLISTS_PLAY, json!({"id": id, "output": "DP-2"}))
        .await
        .unwrap();
    take(&screen, "DP-2", true);
    wait_for(|| color(&screen, "DP-2").is_none()).await;
    let lists = c.call(methods::PLAYLISTS_LIST, Value::Null).await.unwrap();
    assert_eq!(lists["items"][0]["uses"].as_array().unwrap().len(), 1);
    c.call(methods::WALLPAPER_RESTORE, json!({"output": "DP-2"}))
        .await
        .unwrap();
    let lists = c.call(methods::PLAYLISTS_LIST, Value::Null).await.unwrap();
    assert_eq!(lists["items"][0]["uses"].as_array().unwrap().len(), 2);
    assert_eq!(color(&screen, "DP-2"), Some(RED));

    // Si la lista ya no existe, vuelve el fondo que se veía.
    take(&screen, "DP-2", true);
    wait_for(|| color(&screen, "DP-2").is_none()).await;
    c.call(methods::PLAYLISTS_DELETE, json!({ "id": id }))
        .await
        .unwrap();
    let list = c
        .call(methods::WALLPAPER_RESTORE, json!({"output": "DP-2"}))
        .await
        .unwrap();
    assert_eq!(field(&list, "DP-2", "wallpaper"), json!("rojo"));
    assert_eq!(field(&list, "DP-2", "playlist"), Value::Null);
    stop(c, task).await;
}

#[tokio::test]
async fn otra_carpeta_cambia_lo_que_se_ve() {
    let t = tempfile::tempdir().unwrap();
    let paths = Paths::under(t.path());
    let ep = endpoint(t.path());
    // El mismo nombre en las dos carpetas, y no es el mismo fondo.
    image_wallpaper(&paths.default_wallpapers_dir(), "uno", RED);
    image_wallpaper(&paths.default_wallpapers_dir(), "dos", RED);
    let other = t.path().join("otra");
    image_wallpaper(&other, "uno", BLUE);
    let screen: Shared = Arc::new(Mutex::new(Screen {
        outputs: vec![out("DP-1", 40, 40, 120), out("DP-2", 40, 40, 120)],
        ..Screen::default()
    }));
    let task = start(&paths, &ep, &screen);
    let mut c = connect(&ep).await;
    for (folder, output) in [("uno", "DP-1"), ("dos", "DP-2")] {
        let p = json!({ "folder": folder, "output": output });
        c.call(methods::WALLPAPER_SET, p).await.unwrap();
    }
    c.call(methods::FOLDER_SET, json!({ "path": other }))
        .await
        .unwrap();
    wait_for(|| color(&screen, "DP-1") == Some(BLUE)).await;
    wait_for(|| color(&screen, "DP-2") == Some(FALLBACK)).await;
    let list = c.call(methods::OUTPUTS_LIST, Value::Null).await.unwrap();
    assert_eq!(
        list["items"][1]["problem"],
        json!(codes::WALLPAPER_NOT_FOUND)
    );
    assert_eq!(list["items"][1]["wallpaper"], json!("dos"));

    // Al volver, todo como estaba.
    c.call(methods::FOLDER_SET, json!({})).await.unwrap();
    wait_for(|| color(&screen, "DP-1") == Some(RED)).await;
    wait_for(|| color(&screen, "DP-2") == Some(RED)).await;
    stop(c, task).await;
}

#[cfg(unix)]
#[tokio::test]
async fn copia_de_ahorro_en_vivo() {
    let t = tempfile::tempdir().unwrap();
    let paths = Paths::under(t.path());
    let ep = endpoint(t.path());
    video_wallpaper(&paths.default_wallpapers_dir(), "mar");
    let screen: Shared = Arc::new(Mutex::new(Screen {
        outputs: vec![out("DP-1", 1920, 1080, 120)],
        plays_video: true,
        ..Screen::default()
    }));
    let env = miraishin_daemon::VideoEnv {
        ffmpeg: Some(fake_ffmpeg(t.path(), false)),
        check_delays: vec![Duration::from_millis(50)],
        light_grace: Duration::from_millis(300),
        ..test_video_env()
    };
    let task = start_with(&paths, &ep, &screen, env);
    let mut c = connect(&ep).await;
    c.call(methods::WALLPAPER_SET, json!({"folder": "mar"}))
        .await
        .unwrap();
    let ends = |with: &str| playing(&screen, "DP-1").is_some_and(|p| p.ends_with(with));
    assert!(ends("v.mp4"));
    c.call(methods::SETTINGS_SET, json!({"video_saver": "on"}))
        .await
        .unwrap();
    wait_for(|| ends(".webm")).await;
    let copies = || {
        std::fs::read_dir(paths.video_copies_dir())
            .into_iter()
            .flatten()
            .flatten()
            .flat_map(|d| std::fs::read_dir(d.path()).unwrap().flatten())
            .filter(|f| f.path().extension().is_some_and(|x| x == "webm"))
            .count()
    };
    assert_eq!(copies(), 1);
    // La copia existe porque se pidió, no porque haga falta: vuelve el original, y se borra.
    c.call(methods::SETTINGS_SET, json!({"video_saver": "auto"}))
        .await
        .unwrap();
    wait_for(|| ends("v.mp4")).await;
    c.call(methods::WALLPAPER_SET, json!({"folder": "mar"}))
        .await
        .unwrap();
    assert!(ends("v.mp4"), "tampoco al volver a elegirlo");
    wait_for_long(|| copies() == 0).await;

    // Si se vuelve a «siempre» antes de borrarla, se queda.
    let set = |v: &str| (methods::SETTINGS_SET, json!({ "video_saver": v }));
    for v in ["on", "off", "on"] {
        let (m, p) = set(v);
        c.call(m, p).await.unwrap();
        wait_for(|| ends(if v == "on" { ".webm" } else { "v.mp4" })).await;
    }
    tokio::time::sleep(Duration::from_millis(3300)).await;
    assert_eq!(copies(), 1);

    // De verdad hace falta: se queda, aunque se haya hecho por «siempre».
    let (m, p) = set("auto");
    c.call(m, p).await.unwrap();
    wait_for(|| ends("v.mp4")).await;
    screen
        .lock()
        .unwrap()
        .video_problems
        .insert("DP-1".into(), "video_too_slow".into());
    c.call(methods::WALLPAPER_SET, json!({"folder": "mar"}))
        .await
        .unwrap();
    wait_for(|| playing(&screen, "DP-1").is_some_and(|p| p.contains("/1280x720-30-"))).await;
    tokio::time::sleep(Duration::from_millis(3300)).await;
    assert_eq!(copies(), 1);
    assert!(ends(".webm"));
    stop(c, task).await;
}

#[tokio::test]
async fn contesta_mientras_espera_al_escritorio() {
    let t = tempfile::tempdir().unwrap();
    let paths = Paths::under(t.path());
    let ep = endpoint(t.path());
    image_wallpaper(&paths.default_wallpapers_dir(), "rojo", RED);
    let screen: Shared = Arc::new(Mutex::new(Screen {
        outputs: vec![out("DP-1", 40, 40, 120)],
        knows_playback: true,
        ..Screen::default()
    }));
    let ready = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let mut real = factory(screen.clone());
    let opened = ready.clone();
    let config = RunConfig {
        paths: paths.clone(),
        endpoint: ep.clone(),
        init_logging: false,
        console_logs: false,
        desktop_patience: Duration::from_secs(60),
        surface: Some(Box::new(move |sink| {
            if opened.load(std::sync::atomic::Ordering::SeqCst) {
                real(sink)
            } else {
                Err("kde_plasma_unavailable".into())
            }
        })),
        video_env: Some(test_video_env()),
        power: Some(miraishin_daemon::power::none()),
        session: Some(miraishin_daemon::session::none()),
        program: env!("CARGO_BIN_EXE_miraishin-daemon").into(),
        autostart: miraishin_daemon::autostart::Place::Nowhere,
        stats: None,
        tray: "no-hay-icono".into(),
        example: "no-hay-ejemplo".into(),
    };
    let task = tokio::spawn(async move { run(config).await.unwrap() });
    let mut c = connect(&ep).await;
    let status = c.call(methods::STATUS, Value::Null).await.unwrap();
    assert_eq!(status["surface"], json!("desktop_waiting"));
    // Lo elegido mientras tanto se guarda, y se pone cuando el escritorio está.
    c.call(methods::WALLPAPER_SET, json!({"folder": "rojo"}))
        .await
        .unwrap();
    assert_eq!(color(&screen, "DP-1"), None);
    ready.store(true, std::sync::atomic::Ordering::SeqCst);
    wait_for_long(|| color(&screen, "DP-1") == Some(RED)).await;
    let status = c.call(methods::STATUS, Value::Null).await.unwrap();
    assert_eq!(status["surface"], json!("fake"));
    assert_eq!(status["surface_available"], json!(true));
    assert_eq!(status["playback"]["supported"], json!(true));
    stop(c, task).await;
}

async fn wait_for_long(mut f: impl FnMut() -> bool) {
    for _ in 0..500 {
        if f() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("no pasó a tiempo");
}
