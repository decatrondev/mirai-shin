//! Importar, quitar y miniaturas (fase 4.2), con el daemon entero y carpetas temporales.

use miraishin_daemon::{run, RunConfig};
use miraishin_ipc::{codes, events, methods, CallError, Client, Endpoint};
use miraishin_store::Paths;
use serde_json::{json, Value};
use std::path::Path;
use std::time::Duration;

struct Daemon {
    client: Client,
    task: tokio::task::JoinHandle<()>,
    paths: Paths,
    /// Fuera de los datos de la app: de donde se importa.
    downloads: std::path::PathBuf,
    _dir: tempfile::TempDir,
}

fn endpoint(dir: &Path) -> Endpoint {
    #[cfg(unix)]
    {
        Endpoint::Unix(dir.join("run/daemon.sock"))
    }
    #[cfg(windows)]
    {
        let id = dir.file_name().unwrap().to_string_lossy().into_owned();
        Endpoint::Pipe(format!(r"\\.\pipe\miraishin-library-test-{id}"))
    }
}

async fn start() -> Daemon {
    let dir = tempfile::tempdir().unwrap();
    let paths = Paths::under(dir.path());
    let ep = endpoint(dir.path());
    let downloads = dir.path().join("descargas");
    std::fs::create_dir_all(&downloads).unwrap();
    let config = RunConfig {
        paths: paths.clone(),
        endpoint: ep.clone(),
        init_logging: false,
        console_logs: false,
        desktop_patience: Duration::ZERO,
        surface: Some(Box::new(|_| Err("test_no_surface".into()))),
        video_env: Some(miraishin_daemon::VideoEnv {
            no_real_gpu: false,
            ffmpeg: None,
            check_delays: Vec::new(),
            light_grace: Duration::from_millis(300),
        }),
        power: Some(miraishin_daemon::power::none()),
        session: Some(miraishin_daemon::session::none()),
        program: env!("CARGO_BIN_EXE_miraishin-daemon").into(),
        autostart: miraishin_daemon::autostart::Place::Nowhere,
        stats: None,
        tray: "no-hay-icono".into(),
        example: "no-hay-ejemplo".into(),
    };
    let task = tokio::spawn(async move { run(config).await.unwrap() });
    for _ in 0..200 {
        if let Ok(client) = Client::connect(&ep).await {
            return Daemon {
                client,
                task,
                paths,
                downloads,
                _dir: dir,
            };
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("el daemon no arrancó");
}

impl Daemon {
    async fn call(&mut self, method: &str, params: Value) -> Value {
        self.client.call(method, params).await.unwrap()
    }

    async fn code(&mut self, method: &str, params: Value) -> String {
        match self.client.call(method, params).await {
            Err(CallError::Rpc(e)) => e.code,
            other => panic!("se esperaba un error: {other:?}"),
        }
    }

    /// Espera un aviso que cumpla `want` y devuelve sus datos.
    async fn wait(&mut self, event: &str, want: impl Fn(&Value) -> bool) -> Value {
        tokio::time::timeout(Duration::from_secs(20), async {
            loop {
                let e = self.client.next_event().await.unwrap();
                if e.event == event && want(&e.data) {
                    return e.data;
                }
            }
        })
        .await
        .unwrap_or_else(|_| panic!("no llegó {event}"))
    }

    /// Importa y espera el final.
    async fn import(&mut self, path: &Path) -> Value {
        let r = self
            .call(methods::LIBRARY_IMPORT, json!({ "path": path }))
            .await;
        assert_eq!(r["state"], "waiting");
        let job = r["job"].clone();
        self.wait(events::IMPORT_CHANGED, |d| {
            d["job"] == job && (d["state"] == "done" || d["state"] == "failed")
        })
        .await
    }

    async fn thumbnail(&mut self, folder: &str) -> Value {
        let params = json!({ "folder": folder });
        let r = self.call(methods::LIBRARY_THUMBNAIL, params.clone()).await;
        if r["state"] != "pending" {
            return r;
        }
        self.wait(events::THUMBNAIL_READY, |d| d["folder"] == folder)
            .await;
        self.call(methods::LIBRARY_THUMBNAIL, params).await
    }

    async fn folders(&mut self) -> Vec<String> {
        let list = self.call(methods::LIBRARY_LIST, Value::Null).await;
        let items = list["items"].as_array().unwrap().iter();
        items
            .map(|i| i["folder"].as_str().unwrap().to_string())
            .collect()
    }

    /// Lo que hay de verdad en la carpeta de fondos, también lo escondido.
    fn on_disk(&self) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(self.paths.default_wallpapers_dir())
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }

    async fn stop(mut self) {
        self.call(methods::SHUTDOWN, Value::Null).await;
        tokio::time::timeout(Duration::from_secs(5), self.task)
            .await
            .unwrap()
            .unwrap();
    }
}

fn png(path: &Path, w: u32, h: u32) {
    image::RgbaImage::from_pixel(w, h, image::Rgba([200, 40, 40, 255]))
        .save(path)
        .unwrap();
}

#[tokio::test]
async fn importar_una_imagen() {
    let mut d = start().await;
    let file = d.downloads.join("Órbita_lunar.PNG");
    png(&file, 1600, 900);

    let done = d.import(&file).await;
    assert_eq!(done["state"], "done", "{done}");
    assert_eq!(done["title"], "Órbita lunar");
    assert_eq!(done["folder"], "orbita-lunar");
    // El mismo archivo otra vez, aunque tenga otro nombre: no se copia.
    let copy = d.downloads.join("copia.png");
    std::fs::copy(&file, &copy).unwrap();
    for file in [&file, &copy] {
        let again = d.import(file).await;
        assert_eq!(
            (&again["state"], &again["known"]),
            (&json!("done"), &json!(1))
        );
        assert_eq!(again["folder"], "orbita-lunar");
        assert_eq!(again["folders"], json!([]));
    }
    // Otro con el mismo nombre: otra carpeta y otro id, ninguno queda inválido.
    png(&file, 1600, 901);
    assert_eq!(d.import(&file).await["folder"], "orbita-lunar-2");
    png(&file, 1600, 900);
    let list = d.call(methods::LIBRARY_LIST, Value::Null).await;
    let items = list["items"].as_array().unwrap();
    assert_eq!(items.len(), 2);
    assert!(items.iter().all(|i| i["valid"] == true), "{list}");
    // Es una copia: el original sigue, y no quedan restos.
    assert!(file.is_file());
    assert_eq!(d.on_disk(), ["orbita-lunar", "orbita-lunar-2"]);

    // La miniatura: tamaño del original, y una imagen que se puede abrir.
    let t = d.thumbnail("orbita-lunar").await;
    assert_eq!((&t["width"], &t["height"]), (&json!(1600), &json!(900)));
    assert_eq!(t["bytes"], std::fs::metadata(&file).unwrap().len());
    use base64::Engine;
    let jpeg = base64::engine::general_purpose::STANDARD
        .decode(t["jpeg"].as_str().unwrap())
        .unwrap();
    let small = image::load_from_memory(&jpeg).unwrap();
    assert_eq!((small.width(), small.height()), (640, 360));
    d.stop().await;
}

#[tokio::test]
async fn lo_que_no_se_puede_importar() {
    let mut d = start().await;
    let import = methods::LIBRARY_IMPORT;
    let (gif, fake, folder) = (
        d.downloads.join("a.gif"),
        d.downloads.join("foto.jpg"),
        d.downloads.join("carpeta.mp4"),
    );
    std::fs::write(&gif, b"x").unwrap();
    std::fs::write(&fake, b"esto no es una foto").unwrap();
    std::fs::create_dir(&folder).unwrap();
    let missing = d.downloads.join("no-existe.png");
    for (path, code) in [
        (&gif, codes::IMPORT_UNSUPPORTED),
        (&folder, codes::IMPORT_IS_FOLDER),
        (&missing, codes::IMPORT_NOT_FOUND),
    ] {
        assert_eq!(d.code(import, json!({ "path": path })).await, code);
    }
    let relative = json!({ "path": "foto.jpg" });
    assert_eq!(d.code(import, relative).await, codes::INVALID_PARAMS);

    // Dañado: se sabe al abrirlo, y no deja nada en la biblioteca.
    let r = d.import(&fake).await;
    assert_eq!(
        (&r["state"], &r["problem"]),
        (&json!("failed"), &json!("file_damaged"))
    );
    assert!(d.on_disk().is_empty());
    d.stop().await;
}

#[tokio::test]
async fn quitar() {
    let mut d = start().await;
    let file = d.downloads.join("mar.png");
    png(&file, 64, 36);
    d.import(&file).await;
    d.thumbnail("mar").await;
    let thumbs = d.paths.thumbnails_dir();
    assert_eq!(std::fs::read_dir(&thumbs).unwrap().count(), 2);

    // Una carpeta con archivos de la persona (sin manifiesto) nunca se borra.
    let photos = d.paths.default_wallpapers_dir().join("fotos");
    std::fs::create_dir(&photos).unwrap();
    std::fs::write(photos.join("viaje.jpg"), b"x").unwrap();
    d.call(methods::LIBRARY_RESCAN, Value::Null).await;
    let remove = methods::LIBRARY_REMOVE;
    assert_eq!(
        d.code(remove, json!({ "folder": "fotos" })).await,
        codes::REMOVE_NOT_A_WALLPAPER
    );
    // Ni una ruta que sale de la biblioteca.
    for folder in ["../data", "..", "", "mar/.."] {
        assert_eq!(
            d.code(remove, json!({ "folder": folder })).await,
            codes::WALLPAPER_NOT_FOUND
        );
    }

    d.call(remove, json!({ "folder": "mar" })).await;
    assert_eq!(d.folders().await, ["fotos"]);
    assert_eq!(d.on_disk(), ["fotos"]);
    assert!(photos.join("viaje.jpg").is_file() && file.is_file());
    assert_eq!(std::fs::read_dir(&thumbs).unwrap().count(), 0);
    d.stop().await;
}

#[tokio::test]
async fn importar_una_carpeta() {
    let mut d = start().await;
    let dir = d.downloads.join("Japón");
    std::fs::create_dir_all(dir.join("mas")).unwrap();
    for i in 1..=4 {
        png(&dir.join(format!("foto {i}.png")), 60 + i, 40);
    }
    std::fs::write(dir.join("rota.png"), b"no es una foto").unwrap();
    std::fs::write(dir.join("notas.txt"), b"x").unwrap();
    png(&dir.join("mas/otra.png"), 99, 40);
    // Uno ya estaba, importado de otro lado y con otro nombre.
    let before = d.downloads.join("kioto.png");
    std::fs::copy(dir.join("foto 1.png"), &before).unwrap();
    d.import(&before).await;

    let r = d
        .call(methods::LIBRARY_LOOK, json!({ "paths": [before, dir] }))
        .await;
    assert_eq!(r["files"], json!([before]));
    assert_eq!(r["folders"], json!([dir]));
    let (here, below) = (&r["first"]["here"], &r["first"]["below"]);
    assert_eq!((&here["images"], &here["known"]), (&json!(4), &json!(1)));
    assert_eq!(
        (&here["unsupported"], &below["images"]),
        (&json!(1), &json!(1))
    );
    assert_eq!(r["first"]["tag"], "Japón");

    let params = json!({ "folder": dir, "tag": "Japón" });
    let job = d.call(methods::LIBRARY_IMPORT, params.clone()).await;
    assert_eq!(
        (&job["state"], &job["total"]),
        (&json!("waiting"), &json!(5))
    );
    let end = d
        .wait(events::IMPORT_CHANGED, |e| e["state"] == "done")
        .await;
    assert_eq!(end["folders"], json!(["foto-2", "foto-3", "foto-4"]));
    assert_eq!((&end["known"], &end["finished"]), (&json!(1), &json!(5)));
    assert_eq!(
        end["failures"],
        json!([{ "title": "rota", "problem": "file_damaged" }])
    );
    // La etiqueta la llevan los nuevos y también el que ya estaba.
    let list = d.call(methods::LIBRARY_LIST, Value::Null).await;
    let items = list["items"].as_array().unwrap();
    assert_eq!(items.len(), 4);
    assert!(
        items.iter().all(|i| i["tags"] == json!(["Japón"])),
        "{list}"
    );

    // Otra vez, con subcarpetas y sin etiqueta: solo falta la de adentro.
    let params = json!({ "folder": dir, "subfolders": true });
    d.call(methods::LIBRARY_IMPORT, params).await;
    let end = d
        .wait(events::IMPORT_CHANGED, |e| e["state"] == "done")
        .await;
    assert_eq!(
        (&end["folders"], &end["known"]),
        (&json!(["otra"]), &json!(4))
    );
    let imports = d.call(methods::LIBRARY_IMPORTS, Value::Null).await;
    assert_eq!(imports["items"], json!([]));
    // La carpeta de los fondos no se importa a sí misma.
    let own = json!({ "folder": d.paths.default_wallpapers_dir() });
    let code = d.code(methods::LIBRARY_IMPORT, own).await;
    assert_eq!(code, codes::IMPORT_OWN_FOLDER);
    d.stop().await;
}

#[tokio::test]
async fn cancelar_una_importacion() {
    let mut d = start().await;
    let dir = d.downloads.join("muchas");
    std::fs::create_dir(&dir).unwrap();
    for i in 0..200 {
        png(&dir.join(format!("{i:03}.png")), 300 + i, 300);
    }
    d.call(methods::LIBRARY_IMPORT, json!({ "folder": dir }))
        .await;
    // Otra en la cola: también se corta.
    let extra = d.downloads.join("extra.png");
    png(&extra, 20, 20);
    d.call(methods::LIBRARY_IMPORT, json!({ "path": extra }))
        .await;
    d.wait(events::IMPORT_CHANGED, |e| e["finished"].as_u64() > Some(2))
        .await;
    let running = d.call(methods::LIBRARY_IMPORTS, Value::Null).await;
    assert_eq!(running["items"].as_array().unwrap().len(), 2);
    d.call(methods::LIBRARY_CANCEL, Value::Null).await;
    let end = d
        .wait(events::IMPORT_CHANGED, |e| e["state"] == "cancelled")
        .await;
    let kept = end["folders"].as_array().unwrap().len();
    assert!(kept > 2 && kept < 200, "{kept}");
    let second = d
        .wait(events::IMPORT_CHANGED, |e| e["state"] == "cancelled")
        .await;
    assert_eq!(second["total"], 1);
    // Lo copiado se queda, entero, y nada a medias.
    assert_eq!(d.folders().await.len(), kept);
    assert_eq!(d.on_disk().len(), kept);
    d.stop().await;
}

#[tokio::test]
async fn favoritos_y_etiquetas() {
    let mut d = start().await;
    for name in ["mar", "sol"] {
        let file = d.downloads.join(format!("{name}.png"));
        png(&file, if name == "mar" { 64 } else { 65 }, 36);
        d.import(&file).await;
    }
    let mark = methods::LIBRARY_MARK;
    let r = d
        .call(mark, json!({ "folder": "mar", "favorite": true }))
        .await;
    assert_eq!((&r["favorite"], &r["tags"]), (&json!(true), &json!([])));
    d.wait(events::MARKS_CHANGED, |_| true).await;
    let r = d
        .call(mark, json!({ "folder": "mar", "tags": ["Azul", "calma"] }))
        .await;
    assert_eq!(r["tags"], json!(["Azul", "calma"]));
    assert_eq!(r["favorite"], true, "lo que no se manda no cambia");
    let r = d
        .call(mark, json!({ "folder": "sol", "tags": ["AZUL", "azul"] }))
        .await;
    assert_eq!(r["tags"], json!(["Azul"]));

    let many: Vec<String> = (0..21).map(|i| i.to_string()).collect();
    let many = json!({ "folder": "sol", "tags": many });
    assert_eq!(d.code(mark, many).await, codes::OUT_OF_RANGE);
    let nobody = json!({ "folder": "nadie", "favorite": true });
    assert_eq!(d.code(mark, nobody).await, codes::WALLPAPER_NOT_FOUND);

    // Al quitar el fondo se van sus marcas: si vuelve, vuelve sin nada.
    d.call(methods::LIBRARY_REMOVE, json!({ "folder": "mar" }))
        .await;
    let file = d.downloads.join("mar.png");
    d.import(&file).await;
    let list = d.call(methods::LIBRARY_LIST, Value::Null).await;
    let mar = &list["items"][0];
    assert_eq!(
        (&mar["folder"], &mar["favorite"]),
        (&json!("mar"), &json!(false))
    );
    d.stop().await;
}

/// Necesita libmpv: en Linux está en el sistema; en Windows va junto al programa y aquí no está.
#[cfg(target_os = "linux")]
#[tokio::test]
async fn un_video_que_no_es_un_video() {
    let mut d = start().await;
    let file = d.downloads.join("cortado.mp4");
    std::fs::write(&file, b"esto no es un video").unwrap();
    assert_eq!(d.import(&file).await["problem"], "file_damaged");
    assert!(d.on_disk().is_empty());
    d.stop().await;
}
