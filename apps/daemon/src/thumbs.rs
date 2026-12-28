//! Miniaturas de la biblioteca (fase 4.2). Se hacen cuando alguien las pide, de a una y una
//! sola vez: el daemon no gasta nada en ellas si nadie abre la app.
//!
//! Cada una son dos archivos en `<datos>/thumbnails/`: la imagen (`.jpg`) y el tamaño del
//! original (`.json`). El nombre cambia si cambia el archivo del fondo.

use base64::Engine;
use miraishin_core::copies::stable_hash;
use miraishin_core::surface::Size;
use miraishin_ipc::{events, Event, FolderParams, ThumbnailResult};
use miraishin_render_image::{self as images, RgbaImage};
use miraishin_render_video::{Player, Still, VideoError};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::{HashMap, HashSet};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant, UNIX_EPOCH};
use tokio::sync::broadcast;

/// Lo que cubre una miniatura, en píxeles: se ve nítida hasta en 4K.
pub const COVER: Size = Size {
    width: 640,
    height: 360,
};
/// Lo que se espera por el cuadro de un video antes de darlo por imposible.
const VIDEO_TIMEOUT: Duration = Duration::from_secs(10);
/// El archivo está dañado o no es lo que dice su extensión.
pub const FILE_DAMAGED: &str = "file_damaged";

/// Los archivos de un fondo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Media {
    pub file: PathBuf,
    pub is_video: bool,
    /// La imagen que trae el fondo para mostrarse, si trae.
    pub preview: Option<PathBuf>,
}

/// Una imagen ya achicada, con el tamaño del original.
pub struct Picture {
    pub jpeg: Vec<u8>,
    pub width: u32,
    pub height: u32,
}

#[derive(Serialize, Deserialize)]
struct Info {
    width: u32,
    height: u32,
}

struct Shared {
    dir: PathBuf,
    program: PathBuf,
    /// Pedidas y todavía sin hacer.
    pending: Mutex<HashSet<String>>,
    /// Las que no se pudieron, por nombre: no se reintentan hasta que cambie el archivo, se
    /// vuelva a leer la carpeta o se reinicie el daemon.
    failed: Mutex<HashMap<String, String>>,
    events: broadcast::Sender<Event>,
}

struct Job {
    folder: String,
    name: String,
    media: Media,
}

pub struct Thumbs {
    shared: Arc<Shared>,
    jobs: Mutex<mpsc::Sender<Job>>,
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

impl Thumbs {
    /// `program` es este mismo daemon (ver `still_command`).
    pub fn start(dir: PathBuf, program: PathBuf, events: broadcast::Sender<Event>) -> Self {
        let shared = Arc::new(Shared {
            dir,
            program,
            pending: Mutex::default(),
            failed: Mutex::default(),
            events,
        });
        let (jobs, rx) = mpsc::channel::<Job>();
        let worker = shared.clone();
        // Termina solo cuando se suelta `Thumbs`.
        std::thread::spawn(move || {
            for job in rx {
                worker.make(job);
            }
        });
        Self {
            shared,
            jobs: Mutex::new(jobs),
        }
    }

    /// La miniatura si está; si no, la pide y responde `pending`. Lee el disco.
    pub fn get(&self, folder: &str, media: Media) -> ThumbnailResult {
        let s = &self.shared;
        let name = file_name(folder, &media);
        if let Some(found) = s.read(&name) {
            return found;
        }
        if let Some(problem) = lock(&s.failed).get(&name) {
            return ThumbnailResult {
                state: "failed".into(),
                problem: Some(problem.clone()),
                ..Default::default()
            };
        }
        if lock(&s.pending).insert(name.clone()) {
            let _ = lock(&self.jobs).send(Job {
                folder: folder.to_string(),
                name,
                media,
            });
        }
        ThumbnailResult {
            state: "pending".into(),
            ..Default::default()
        }
    }

    /// Después de releer la carpeta: olvida los fallos (quizá ya se arregló) y borra las de
    /// fondos que ya no están.
    pub fn retain<'a>(&self, folders: impl Iterator<Item = &'a str>) {
        lock(&self.shared.failed).clear();
        let known: HashSet<String> = folders.map(|f| stable_hash(&[f])).collect();
        self.shared.delete(|owner, _| !known.contains(owner));
    }
}

/// `<hash de la carpeta>-<hash del contenido>`, sin extensión.
fn file_name(folder: &str, media: &Media) -> String {
    let stamp = |p: &Path| {
        let meta = std::fs::metadata(p).ok();
        let modified = meta
            .as_ref()
            .and_then(|m| m.modified().ok())
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map_or(0, |d| d.as_nanos());
        format!("{}|{}|{modified}", p.display(), meta.map_or(0, |m| m.len()))
    };
    let preview = media.preview.as_deref().map(stamp).unwrap_or_default();
    let version = stable_hash(&[&stamp(&media.file), &preview]);
    format!("{}-{}", stable_hash(&[folder]), &version[..12])
}

impl Shared {
    fn read(&self, name: &str) -> Option<ThumbnailResult> {
        let info = std::fs::read(self.dir.join(format!("{name}.json"))).ok()?;
        let info: Info = serde_json::from_slice(&info).ok()?;
        let jpeg = std::fs::read(self.dir.join(format!("{name}.jpg"))).ok()?;
        Some(ThumbnailResult {
            state: "ready".into(),
            jpeg: Some(base64::engine::general_purpose::STANDARD.encode(jpeg)),
            width: Some(info.width),
            height: Some(info.height),
            ..Default::default()
        })
    }

    fn make(&self, job: Job) {
        let result = picture(&self.program, &job.media).and_then(|p| {
            self.save(&job, &p).map_err(|e| {
                tracing::warn!(error = %e, "could not save a thumbnail");
                "thumbnail_not_saved".to_string()
            })
        });
        if let Err(problem) = result {
            tracing::info!(folder = %job.folder, %problem, "no thumbnail for this wallpaper");
            lock(&self.failed).insert(job.name.clone(), problem);
        }
        lock(&self.pending).remove(&job.name);
        let data = json!(FolderParams { folder: job.folder });
        let _ = self.events.send(Event::new(events::THUMBNAIL_READY, data));
    }

    fn save(&self, job: &Job, p: &Picture) -> std::io::Result<()> {
        std::fs::create_dir_all(&self.dir)?;
        let info = json!(Info {
            width: p.width,
            height: p.height
        });
        // El `.json` va al final: sin él, la miniatura no existe.
        std::fs::write(self.dir.join(format!("{}.jpg", job.name)), &p.jpeg)?;
        std::fs::write(
            self.dir.join(format!("{}.json", job.name)),
            info.to_string(),
        )?;
        let mine = stable_hash(&[&job.folder]);
        self.delete(|owner, name| owner == mine && name != job.name);
        Ok(())
    }

    /// Borra las que cumplan `gone(hash de la carpeta, nombre sin extensión)`.
    fn delete(&self, gone: impl Fn(&str, &str) -> bool) {
        let Ok(entries) = std::fs::read_dir(&self.dir) else {
            return;
        };
        for path in entries.flatten().map(|e| e.path()) {
            let ours = path.extension().is_some_and(|x| x == "jpg" || x == "json");
            let name = path.file_stem().and_then(|n| n.to_str()).unwrap_or("");
            if ours && name.split_once('-').is_some_and(|(o, _)| gone(o, name)) {
                let _ = std::fs::remove_file(&path);
            }
        }
    }
}

/// La imagen de un fondo: la que trae, o sacada del archivo. El archivo se abre siempre, para
/// saber su tamaño y si sirve.
pub fn picture(program: &Path, media: &Media) -> Result<Picture, String> {
    let main = if media.is_video {
        from_video(program, &media.file)
    } else {
        from_image(&media.file)
    }?;
    let preview = media.preview.as_deref().and_then(|p| from_image(p).ok());
    Ok(match preview {
        Some(p) => Picture {
            jpeg: p.jpeg,
            ..main
        },
        None => main,
    })
}

fn from_image(path: &Path) -> Result<Picture, String> {
    let image = images::load_file(path, images::DEFAULT_MAX_PIXELS).map_err(|e| match e {
        images::RenderError::Corrupt | images::RenderError::UnsupportedFormat => {
            FILE_DAMAGED.to_string()
        }
        e => e.as_str().to_string(),
    })?;
    Ok(Picture {
        width: image.width(),
        height: image.height(),
        jpeg: images::thumbnail(&image, COVER).ok_or(FILE_DAMAGED)?,
    })
}

fn from_video(program: &Path, path: &Path) -> Result<Picture, String> {
    let still = run_still(program, path)?;
    let image = RgbaImage::from_raw(still.width, still.height, still.rgba).ok_or(FILE_DAMAGED)?;
    Ok(Picture {
        width: still.source_width,
        height: still.source_height,
        jpeg: images::thumbnail(&image, COVER).ok_or(FILE_DAMAGED)?,
    })
}

/// Con este argumento el programa no es el daemon: saca un cuadro de un video y termina.
/// Va en un proceso aparte porque libmpv aborta con algunos archivos (se llevaría el fondo), y
/// así su memoria se devuelve entera.
pub const STILL_ARG: &str = "--video-still";

/// Este mismo programa. En Linux sirve aunque una actualización haya cambiado el archivo.
pub fn own_program() -> PathBuf {
    if cfg!(target_os = "linux") {
        return "/proc/self/exe".into();
    }
    std::env::current_exe().unwrap_or_default()
}

/// Primera línea de lo que escribe el proceso aparte; con `problem` vacío, siguen los píxeles.
#[derive(Default, Serialize, Deserialize)]
struct Head {
    problem: String,
    size: (u32, u32),
    source: (u32, u32),
}

/// Lo que hace el proceso aparte: escribe el cuadro en la salida estándar.
pub fn still_command(path: &Path) -> std::io::Result<()> {
    let (head, pixels) = match Player::still(path, (COVER.width, COVER.height), VIDEO_TIMEOUT) {
        Ok(s) => (
            Head {
                problem: String::new(),
                size: (s.width, s.height),
                source: (s.source_width, s.source_height),
            },
            s.rgba,
        ),
        Err(e) => (
            Head {
                problem: match e {
                    VideoError::Unplayable => FILE_DAMAGED.into(),
                    e => e.as_str().into(),
                },
                ..Default::default()
            },
            Vec::new(),
        ),
    };
    let mut out = std::io::stdout().lock();
    writeln!(out, "{}", json!(head))?;
    out.write_all(&pixels)?;
    out.flush()
}

fn run_still(program: &Path, path: &Path) -> Result<Still, String> {
    const FAILED: &str = "thumbnail_failed";
    let mut command = Command::new(program);
    command
        .arg(STILL_ARG)
        .arg(path)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = command.spawn().map_err(|e| {
        tracing::warn!(error = %e, "could not start the thumbnail process");
        FAILED
    })?;
    let mut stdout = child.stdout.take().ok_or(FAILED)?;
    let reader = std::thread::spawn(move || {
        let mut bytes = Vec::new();
        let _ = stdout.read_to_end(&mut bytes);
        bytes
    });
    let deadline = Instant::now() + VIDEO_TIMEOUT + Duration::from_secs(5);
    while matches!(child.try_wait(), Ok(None)) {
        if Instant::now() >= deadline {
            let _ = child.kill();
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let _ = child.wait();
    let mut bytes = reader.join().map_err(|_| FAILED)?;

    // Sin primera línea, el proceso se cayó: ese archivo tampoco se podría reproducir.
    let end = bytes.iter().position(|b| *b == b'\n').ok_or(FILE_DAMAGED)?;
    let head: Head = serde_json::from_slice(&bytes[..end]).map_err(|_| FAILED)?;
    if !head.problem.is_empty() {
        return Err(head.problem);
    }
    bytes.drain(..=end);
    Ok(Still {
        width: head.size.0,
        height: head.size.1,
        source_width: head.source.0,
        source_height: head.source.1,
        rgba: bytes,
    })
}
