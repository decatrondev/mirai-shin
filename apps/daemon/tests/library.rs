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
    // El mismo archivo otra vez: otra carpeta y otro id, ninguno queda inválido.
    assert_eq!(d.import(&file).await["folder"], "orbita-lunar-2");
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
