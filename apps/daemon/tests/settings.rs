//! Los ajustes que se cambian desde la app (fase 4.6): idioma, copia de ahorro, registro,
//! carpeta de fondos y autoarranque. Todo en carpetas y buses propios.

use miraishin_daemon::autostart::Place;
use miraishin_daemon::{run, RunConfig, VideoEnv};
use miraishin_ipc::{codes, events, methods, CallError, Client, Endpoint};
use miraishin_store::{Paths, Settings};
use serde_json::{json, Value};
use std::path::Path;
use std::time::Duration;

fn endpoint(dir: &Path) -> Endpoint {
    #[cfg(unix)]
    {
        Endpoint::Unix(dir.join("run/daemon.sock"))
    }
    #[cfg(windows)]
    {
        let name = dir.file_name().unwrap().to_string_lossy().into_owned();
        Endpoint::Pipe(format!(r"\\.\pipe\miraishin-settings-test-{name}"))
    }
}

async fn start(root: &Path, autostart: Place) -> (Client, tokio::task::JoinHandle<()>) {
    let ep = endpoint(root);
    let config = RunConfig {
        paths: Paths::under(root),
        endpoint: ep.clone(),
        init_logging: false,
        console_logs: false,
        desktop_patience: Duration::ZERO,
        surface: Some(Box::new(|_| Err("test_no_surface".into()))),
        video_env: Some(VideoEnv {
            no_real_gpu: false,
            ffmpeg: None,
            check_delays: Vec::new(),
            light_grace: Duration::from_millis(300),
        }),
        power: Some(miraishin_daemon::power::none()),
        session: Some(miraishin_daemon::session::none()),
        program: env!("CARGO_BIN_EXE_miraishin-daemon").into(),
        autostart,
        stats: None,
        tray: "no-hay-icono".into(),
        example: root.join("example"),
    };
    let task = tokio::spawn(async move { run(config).await.unwrap() });
    for _ in 0..200 {
        if let Ok(c) = Client::connect(&ep).await {
            return (c, task);
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("el daemon no arrancó");
}

async fn stop(mut c: Client, task: tokio::task::JoinHandle<()>) {
    c.call(methods::SHUTDOWN, Value::Null).await.unwrap();
    drop(c);
    tokio::time::timeout(Duration::from_secs(5), task)
        .await
        .unwrap()
        .unwrap();
}

async fn now(c: &mut Client) -> Value {
    c.call(methods::STATUS, Value::Null).await.unwrap()["settings"].clone()
}

fn code(r: Result<Value, CallError>) -> String {
    match r {
        Err(CallError::Rpc(e)) => e.code,
        other => panic!("se esperaba un error: {other:?}"),
    }
}

fn wallpaper(dir: &Path, folder: &str) {
    let f = dir.join(folder);
    std::fs::create_dir_all(&f).unwrap();
    std::fs::write(f.join("a.png"), b"x").unwrap();
    std::fs::write(
        f.join("manifest.json"),
        format!(r#"{{"schema_version":1,"id":"{folder}","type":"image","file":"a.png","title":"{folder}"}}"#),
    )
    .unwrap();
}

#[tokio::test]
async fn idioma_copia_y_registro() {
    let t = tempfile::tempdir().unwrap();
    let (mut c, task) = start(t.path(), Place::Nowhere).await;
    let file = Paths::under(t.path()).settings_file();
    let s = now(&mut c).await;
    assert_eq!(
        (&s["language"], &s["video_saver"], &s["log_level"]),
        (&json!("system"), &json!("auto"), &json!("info"))
    );
    assert_eq!(s["autostart"]["state"], json!("unavailable"));

    let r = c
        .call(methods::SETTINGS_SET, json!({"language": "es"}))
        .await
        .unwrap();
    assert_eq!(r["language"], json!("es"));
    assert_eq!(r["not_saved"], json!(false));
    assert_eq!(
        c.next_event().await.unwrap().event,
        events::SETTINGS_CHANGED
    );
    c.call(
        methods::SETTINGS_SET,
        json!({"video_saver": "off", "log_level": "debug"}),
    )
    .await
    .unwrap();
    let (saved, _) = Settings::load(&file);
    assert_eq!(saved.language.as_str(), "es", "lo que no viene no cambia");
    assert_eq!(saved.video_saver.as_str(), "off");
    assert_eq!(saved.log_level.as_str(), "debug");

    // Con algo que no vale, no cambia nada.
    let bad = json!({"language": "en", "log_level": "mucho"});
    assert_eq!(
        code(c.call(methods::SETTINGS_SET, bad).await),
        codes::OUT_OF_RANGE
    );
    assert_eq!(now(&mut c).await["language"], json!("es"));

    // Un archivo roto no se pisa: vale igual, y se dice.
    std::fs::write(&file, "esto no es toml = = =").unwrap();
    let r = c
        .call(methods::SETTINGS_SET, json!({"language": "en"}))
        .await
        .unwrap();
    assert_eq!(
        (&r["language"], &r["not_saved"]),
        (&json!("en"), &json!(true))
    );
    assert!(std::fs::read_to_string(&file).unwrap().starts_with("esto"));
    stop(c, task).await;
}

/// En las pruebas no hay programa del icono: se dice, y el ajuste se guarda igual.
#[tokio::test]
async fn icono_de_la_bandeja() {
    let t = tempfile::tempdir().unwrap();
    let (mut c, task) = start(t.path(), Place::Nowhere).await;
    let tray = now(&mut c).await["tray"].clone();
    assert_eq!(tray, json!({"on": true, "problem": "tray_missing"}));
    let s = c
        .call(methods::SETTINGS_SET, json!({"tray": false}))
        .await
        .unwrap();
    assert_eq!(s["tray"], json!({"on": false, "problem": null}));
    // Cambiar otra cosa no lo enciende.
    let s = c
        .call(methods::SETTINGS_SET, json!({"language": "en"}))
        .await
        .unwrap();
    assert_eq!(s["tray"]["on"], json!(false));
    // Un icono que no abrió este daemon se tiene que cerrar.
    let r = c
        .call(
            methods::TRAY_REPORT,
            json!({"token": "otro", "visible": true}),
        )
        .await
        .unwrap();
    assert_eq!(r, json!({"stay": false}));
    stop(c, task).await;
    let (mut c, task) = start(t.path(), Place::Nowhere).await;
    assert_eq!(now(&mut c).await["tray"]["on"], json!(false));
    stop(c, task).await;
}

#[tokio::test]
async fn otra_carpeta_de_fondos() {
    let t = tempfile::tempdir().unwrap();
    let paths = Paths::under(t.path());
    let usual = paths.default_wallpapers_dir();
    wallpaper(&usual, "lluvia");
    wallpaper(&usual, "mar");
    let other = t.path().join("mis fondos");
    wallpaper(&other, "bosque");
    let (mut c, task) = start(t.path(), Place::Nowhere).await;
    c.call(methods::WALLPAPER_SET, json!({"folder": "mar"}))
        .await
        .unwrap();
    assert_eq!(now(&mut c).await["default_folder"], json!(true));

    for (path, want) in [
        (json!("mis fondos"), codes::INVALID_PARAMS),
        (json!(t.path().join("no-esta")), codes::FOLDER_NOT_FOUND),
        (json!(other.join("bosque/a.png")), codes::FOLDER_NOT_FOUND),
    ] {
        let r = c.call(methods::FOLDER_SET, json!({ "path": path })).await;
        assert_eq!(code(r), want);
    }
    let count = |s: &Value| s["valid"].as_u64().unwrap();
    let s = c.call(methods::STATUS, Value::Null).await.unwrap();
    assert_eq!(count(&s), 2, "un error no cambia la carpeta");

    let r = c
        .call(methods::FOLDER_SET, json!({ "path": other }))
        .await
        .unwrap();
    assert_eq!(r["default_folder"], json!(false));
    let list = c.call(methods::LIBRARY_LIST, Value::Null).await.unwrap();
    assert_eq!(list["items"].as_array().unwrap().len(), 1);
    assert_eq!(list["items"][0]["folder"], json!("bosque"));
    assert_eq!(
        Settings::load(&paths.settings_file()).0.wallpapers_dir,
        Some(other.clone())
    );
    // Nada se movió ni se borró, y lo elegido para los monitores sigue anotado.
    assert!(usual.join("mar/a.png").is_file() && usual.join("lluvia/a.png").is_file());
    let outputs = c.call(methods::OUTPUTS_LIST, Value::Null).await.unwrap();
    assert_eq!(outputs["all"], json!("mar"));

    // Sin ruta: la de siempre, y vuelve todo.
    let r = c.call(methods::FOLDER_SET, json!({})).await.unwrap();
    assert_eq!(r["default_folder"], json!(true));
    let s = c.call(methods::STATUS, Value::Null).await.unwrap();
    assert_eq!(count(&s), 2);
    assert_eq!(
        Settings::load(&paths.settings_file()).0.wallpapers_dir,
        None
    );
    stop(c, task).await;
}

#[tokio::test]
async fn autoarranque_con_un_archivo() {
    let t = tempfile::tempdir().unwrap();
    let dir = t.path().join("autostart");
    let place = Place::File {
        dir: dir.clone(),
        program: env!("CARGO_BIN_EXE_miraishin-daemon").into(),
    };
    let (mut c, task) = start(t.path(), place).await;
    assert_eq!(now(&mut c).await["autostart"]["state"], json!("off"));
    let r = c
        .call(methods::AUTOSTART_SET, json!({"on": true}))
        .await
        .unwrap();
    assert_eq!(r["autostart"]["state"], json!("on"));
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
    let r = c
        .call(methods::AUTOSTART_SET, json!({"on": false}))
        .await
        .unwrap();
    assert_eq!(r["autostart"]["state"], json!("off"));
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0);
    stop(c, task).await;
}

/// El portal de Flatpak contra uno falso, en un bus propio (no toca el del equipo).
#[cfg(target_os = "linux")]
mod portal {
    use super::*;
    use std::collections::HashMap;
    use std::io::{BufRead, BufReader};
    use std::process::{Child, Command, Stdio};
    use std::sync::{Arc, Mutex};
    use zbus::zvariant::{OwnedObjectPath, OwnedValue, Value as Variant};

    struct Bus(Child);

    impl Drop for Bus {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    /// Sin `--session`: con esa configuración el bus abre solo el portal de verdad del equipo,
    /// que escribiría en el autoarranque de quien corre la prueba.
    fn private_bus(dir: &Path) -> Option<(Bus, String)> {
        let config = dir.join("bus.conf");
        std::fs::write(
            &config,
            format!(
                "<busconfig><type>session</type><listen>unix:dir={}</listen>\
                 <policy context=\"default\"><allow send_destination=\"*\" eavesdrop=\"true\"/>\
                 <allow eavesdrop=\"true\"/><allow own=\"*\"/></policy></busconfig>",
                dir.display()
            ),
        )
        .unwrap();
        let mut child = Command::new("dbus-daemon")
            .arg(format!("--config-file={}", config.display()))
            .args(["--nofork", "--print-address"])
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .ok()?;
        let mut line = String::new();
        BufReader::new(child.stdout.take()?)
            .read_line(&mut line)
            .ok()?;
        let address = line.trim().to_string();
        (!address.is_empty()).then(|| (Bus(child), address))
    }

    #[derive(Default)]
    struct Seen {
        /// Lo que contesta la persona: código y si queda encendido (`None` = lo que se pidió).
        answer: (u32, Option<bool>),
        command: Vec<String>,
    }

    struct FakePortal(Arc<Mutex<Seen>>);

    #[zbus::interface(name = "org.freedesktop.portal.Background")]
    impl FakePortal {
        async fn request_background(
            &self,
            _parent: String,
            options: HashMap<String, OwnedValue>,
            #[zbus(header)] header: zbus::message::Header<'_>,
            #[zbus(connection)] conn: &zbus::Connection,
        ) -> OwnedObjectPath {
            let token: String = options["handle_token"]
                .try_clone()
                .unwrap()
                .try_into()
                .unwrap();
            let on = bool::try_from(&options["autostart"]).unwrap();
            let (code, answer) = {
                let mut seen = self.0.lock().unwrap();
                seen.command = options["commandline"]
                    .try_clone()
                    .unwrap()
                    .try_into()
                    .unwrap();
                seen.answer
            };
            let me = header
                .sender()
                .unwrap()
                .trim_start_matches(':')
                .replace('.', "_");
            let path = format!("/org/freedesktop/portal/desktop/request/{me}/{token}");
            let results = HashMap::from([
                ("background", Variant::from(true)),
                ("autostart", Variant::from(answer.unwrap_or(on))),
            ]);
            conn.emit_signal(
                header.sender().map(|s| s.to_owned()),
                path.as_str(),
                "org.freedesktop.portal.Request",
                "Response",
                &(code, results),
            )
            .await
            .unwrap();
            OwnedObjectPath::try_from(path).unwrap()
        }
    }

    async fn settled(c: &mut Client) -> Value {
        for _ in 0..250 {
            let a = now(c).await["autostart"].clone();
            if a["state"] != json!("asking") {
                return a;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        panic!("el portal no contestó");
    }

    #[tokio::test]
    async fn autoarranque_con_el_portal() {
        let t = tempfile::tempdir().unwrap();
        let Some((_bus, address)) = private_bus(t.path()) else {
            eprintln!("sin dbus-daemon: prueba omitida");
            return;
        };
        let file = Paths::under(t.path()).settings_file();
        let place = || Place::Portal {
            address: Some(address.clone()),
        };
        let (mut c, task) = start(t.path(), place()).await;
        let set = |on: bool| (methods::AUTOSTART_SET, json!({ "on": on }));

        // Un escritorio sin portal: se dice y queda como estaba.
        let (m, p) = set(true);
        c.call(m, p).await.unwrap();
        let a = settled(&mut c).await;
        assert_eq!(a["state"], json!("off"));
        assert_eq!(a["problem"], json!(codes::AUTOSTART_UNAVAILABLE));

        let seen: Arc<Mutex<Seen>> = Arc::default();
        let server = zbus::connection::Builder::address(address.as_str())
            .unwrap()
            .name("org.freedesktop.portal.Desktop")
            .unwrap()
            .serve_at("/org/freedesktop/portal/desktop", FakePortal(seen.clone()))
            .unwrap()
            .build()
            .await
            .unwrap();

        let (m, p) = set(true);
        c.call(m, p).await.unwrap();
        let a = settled(&mut c).await;
        assert_eq!((&a["state"], &a["problem"]), (&json!("on"), &Value::Null));
        assert_eq!(
            seen.lock().unwrap().command,
            ["miraishin-daemon", "--autostart"]
        );
        assert_eq!(Settings::load(&file).0.autostart, Some(true));

        // Se recuerda al volver a arrancar: el portal no dice cómo está.
        stop(c, task).await;
        let (mut c, task) = start(t.path(), place()).await;
        assert_eq!(now(&mut c).await["autostart"]["state"], json!("on"));
        let (m, p) = set(false);
        c.call(m, p).await.unwrap();
        assert_eq!(settled(&mut c).await["state"], json!("off"));

        // El escritorio dice que no, o la persona cierra la pregunta.
        for answer in [(0, Some(false)), (1, None)] {
            seen.lock().unwrap().answer = answer;
            let (m, p) = set(true);
            c.call(m, p).await.unwrap();
            let a = settled(&mut c).await;
            assert_eq!(a["state"], json!("off"));
            assert_eq!(a["problem"], json!(codes::AUTOSTART_DENIED));
        }
        stop(c, task).await;
        drop(server);
    }
}

/// El consumo (fase 4.7): solo se mide mientras alguien lo pide, y cada conexión pide lo suyo.
#[tokio::test]
async fn consumo_solo_mientras_se_mira() {
    let t = tempfile::tempdir().unwrap();
    let (mut c, task) = start(t.path(), Place::Nowhere).await;
    async fn next(c: &mut Client, wait: u64) -> Option<Value> {
        let look = async {
            loop {
                let e = c.next_event().await.unwrap();
                if e.event == events::STATS {
                    return e.data;
                }
            }
        };
        tokio::time::timeout(Duration::from_millis(wait), look)
            .await
            .ok()
    }
    assert!(next(&mut c, 1500).await.is_none());
    assert_eq!(
        code(c.call(methods::STATS_WATCH, Value::Null).await),
        codes::INVALID_PARAMS
    );

    let mut window = Client::connect(&endpoint(t.path())).await.unwrap();
    let on = json!({ "on": true });
    window.call(methods::STATS_WATCH, on.clone()).await.unwrap();
    window.call(methods::STATS_WATCH, on).await.unwrap();
    let data = next(&mut c, 5000).await.expect("no llegó el consumo");
    if cfg!(any(windows, target_os = "linux")) {
        assert!(data["service"]["cpu"].as_f64().is_some(), "{data}");
        assert!(data["service"]["memory"].as_u64().unwrap() > 0, "{data}");
    }
    // La ventana se cierra sin avisar.
    drop(window);
    while next(&mut c, 3000).await.is_some() {}

    c.call(methods::STATS_WATCH, json!({ "on": true }))
        .await
        .unwrap();
    assert!(next(&mut c, 5000).await.is_some());
    c.call(methods::STATS_WATCH, json!({ "on": false }))
        .await
        .unwrap();
    while next(&mut c, 3000).await.is_some() {}
    stop(c, task).await;
}

/// La bienvenida: a quién le toca, y que nada más cambie por verla.
#[tokio::test(flavor = "multi_thread")]
async fn bienvenida_solo_la_primera_vez() {
    let dir = tempfile::tempdir().unwrap();
    let file = Paths::under(dir.path()).settings_file();
    let (mut c, task) = start(dir.path(), Place::Nowhere).await;
    let first = now(&mut c).await;
    assert_eq!(first["welcome"], true);
    assert_eq!(first["autostart"]["state"], "unavailable");
    assert!(std::fs::read_to_string(&file)
        .unwrap()
        .contains("welcome = \"pending\""));
    stop(c, task).await;

    // Cerró a la mitad: sigue pendiente.
    let (mut c, task) = start(dir.path(), Place::Nowhere).await;
    assert_eq!(now(&mut c).await["welcome"], true);
    let r = c
        .call(methods::SETTINGS_SET, json!({ "welcome": false }))
        .await
        .unwrap();
    assert_eq!(
        (&r["welcome"], &r["not_saved"]),
        (&json!(false), &json!(false))
    );
    stop(c, task).await;

    let (mut c, task) = start(dir.path(), Place::Nowhere).await;
    assert_eq!(now(&mut c).await["welcome"], false);
    // Otro ajuste no la trae de vuelta.
    c.call(methods::SETTINGS_SET, json!({ "language": "es" }))
        .await
        .unwrap();
    assert_eq!(now(&mut c).await["welcome"], false);
    stop(c, task).await;

    // Una base dañada se rehace, y no es alguien nuevo.
    std::fs::write(
        Paths::under(dir.path()).library_db(),
        b"esto no es una base",
    )
    .unwrap();
    let (mut c, task) = start(dir.path(), Place::Nowhere).await;
    assert_eq!(now(&mut c).await["welcome"], false);
    stop(c, task).await;

    // Borró la carpeta de datos, pero los ajustes están en otra: empieza de cero.
    std::fs::remove_dir_all(dir.path().join("data")).unwrap();
    let (mut c, task) = start(dir.path(), Place::Nowhere).await;
    assert_eq!(now(&mut c).await["welcome"], true);
    stop(c, task).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn quien_actualiza_no_ve_la_bienvenida() {
    let dir = tempfile::tempdir().unwrap();
    let paths = Paths::under(dir.path());
    // Como lo deja una versión anterior: hay base y los ajustes no tienen la clave.
    miraishin_store::Library::open(
        &paths.library_db(),
        &paths.backups_dir(),
        chrono::Utc::now(),
    )
    .unwrap();
    Settings::default().save(&paths.settings_file()).unwrap();
    let (mut c, task) = start(dir.path(), Place::Nowhere).await;
    assert_eq!(now(&mut c).await["welcome"], false);
    assert!(!std::fs::read_to_string(paths.settings_file())
        .unwrap()
        .contains("welcome"));
    stop(c, task).await;
}

/// Con los ajustes rotos no se pisa nada, y la bienvenida sale igual.
#[tokio::test(flavor = "multi_thread")]
async fn bienvenida_sin_poder_guardar() {
    let dir = tempfile::tempdir().unwrap();
    let file = Paths::under(dir.path()).settings_file();
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(&file, "= roto").unwrap();
    let (mut c, task) = start(dir.path(), Place::Nowhere).await;
    assert_eq!(now(&mut c).await["welcome"], true);
    let r = c
        .call(methods::SETTINGS_SET, json!({ "welcome": false }))
        .await
        .unwrap();
    assert_eq!(
        (&r["welcome"], &r["not_saved"]),
        (&json!(false), &json!(true))
    );
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "= roto");
    stop(c, task).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn el_ejemplo_solo_si_se_pide() {
    let dir = tempfile::tempdir().unwrap();
    let example = dir.path().join("example");
    std::fs::create_dir_all(&example).unwrap();
    std::fs::write(example.join("brasa.webm"), b"video").unwrap();
    let (mut c, task) = start(dir.path(), Place::Nowhere).await;
    let look = c.call(methods::SYSTEM_LOOK, Value::Null).await.unwrap();
    assert_eq!(
        (&look["example"], &look["ffmpeg"]),
        (&json!(true), &json!(false))
    );
    assert_eq!(look["hevc"], Value::Null);
    let list = c.call(methods::LIBRARY_LIST, Value::Null).await.unwrap();
    assert_eq!(list["items"], json!([]), "no aparece solo");

    let add = json!({ "title": "Brasa" });
    let one = c.call(methods::LIBRARY_EXAMPLE, add.clone()).await.unwrap();
    assert_eq!(
        (&one["folder"], &one["title"]),
        (&json!("brasa"), &json!("Brasa"))
    );
    // Pedirlo otra vez no deja dos.
    let two = c.call(methods::LIBRARY_EXAMPLE, add.clone()).await.unwrap();
    assert_eq!(one, two);
    let outputs = c.call(methods::OUTPUTS_LIST, Value::Null).await.unwrap();
    assert_eq!(outputs["all"], Value::Null, "no se pone solo");

    c.call(methods::LIBRARY_REMOVE, json!({ "folder": "brasa" }))
        .await
        .unwrap();
    c.call(methods::LIBRARY_RESCAN, Value::Null).await.unwrap();
    let list = c.call(methods::LIBRARY_LIST, Value::Null).await.unwrap();
    assert_eq!(list["items"], json!([]), "no vuelve");
    std::fs::remove_dir_all(&example).unwrap();
    assert_eq!(
        code(c.call(methods::LIBRARY_EXAMPLE, add).await),
        codes::EXAMPLE_MISSING
    );
    assert_eq!(
        code(
            c.call(methods::LIBRARY_EXAMPLE, json!({ "title": " " }))
                .await
        ),
        codes::INVALID_PARAMS
    );
    stop(c, task).await;
}
