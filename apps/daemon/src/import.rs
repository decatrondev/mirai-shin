//! Importar un archivo suelto a la biblioteca y quitar un fondo (fase 4.2): la parte con
//! disco. Las reglas (nombres, manifiesto) están en `miraishin_core::import`.
//!
//! Se copia a una carpeta escondida (`.wallpaper-import-…`, que la biblioteca no lee) y se renombra al
//! terminar: una copia a medias nunca aparece como fondo.

use crate::thumbs::{self, Media};
use crate::Folder;
use miraishin_core::import::{free_name, kind_of, manifest_text, slug_of, title_of};
use miraishin_core::manifest::WallpaperKind;
use miraishin_ipc::{codes, events, Event, ImportStatus};
use serde_json::json;
use std::io::{ErrorKind, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::Duration;
use tokio::sync::broadcast;

const TEMP_IMPORT: &str = ".wallpaper-import-";
const TEMP_REMOVE: &str = ".wallpaper-removing-";

struct Job {
    source: PathBuf,
    kind: WallpaperKind,
    ext: String,
    status: ImportStatus,
}

/// La cola de importaciones: una por vez, en su propio hilo.
pub struct Importer {
    jobs: Mutex<mpsc::Sender<Job>>,
    next: AtomicU64,
    /// Los que esperan o se están copiando.
    pending: Arc<AtomicUsize>,
}

impl Importer {
    /// `imported` se llama con cada fondo nuevo ya en su carpeta (para releer la biblioteca).
    pub fn start(
        wallpapers_dir: Folder,
        program: PathBuf,
        events: broadcast::Sender<Event>,
        imported: impl Fn() + Send + 'static,
    ) -> Self {
        let (jobs, rx) = mpsc::channel::<Job>();
        let pending = Arc::new(AtomicUsize::new(0));
        let left = pending.clone();
        // Termina solo cuando se suelta `Importer`.
        std::thread::spawn(move || {
            clean_temporary(&wallpapers_dir.get());
            for mut job in rx {
                let tell = |status: &ImportStatus| {
                    let _ = events.send(Event::new(events::IMPORT_CHANGED, json!(status)));
                };
                job.status.state = "copying".into();
                tell(&job.status);
                let result = import(&wallpapers_dir.get(), &program, &job, |percent| {
                    tell(&ImportStatus {
                        percent,
                        ..job.status.clone()
                    });
                });
                match result {
                    Ok(folder) => {
                        tracing::info!(%folder, "file imported");
                        imported();
                        job.status.state = "done".into();
                        job.status.percent = 100;
                        job.status.folder = Some(folder);
                    }
                    Err(problem) => {
                        tracing::warn!(%problem, "import failed");
                        job.status.state = "failed".into();
                        job.status.problem = Some(problem);
                    }
                }
                left.fetch_sub(1, Ordering::SeqCst);
                tell(&job.status);
            }
        });
        Self {
            jobs: Mutex::new(jobs),
            next: AtomicU64::new(1),
            pending,
        }
    }

    /// Hay algo copiándose o esperando su turno.
    pub fn busy(&self) -> bool {
        self.pending.load(Ordering::SeqCst) > 0
    }

    /// Revisa el archivo y lo pone en la cola. El error es un código.
    pub fn add(&self, path: &Path) -> Result<ImportStatus, &'static str> {
        let meta = std::fs::metadata(path).map_err(|_| codes::IMPORT_NOT_FOUND)?;
        if meta.is_dir() {
            return Err(codes::IMPORT_IS_FOLDER);
        }
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let (kind, ext) = kind_of(&name)
            .filter(|_| meta.is_file())
            .ok_or(codes::IMPORT_UNSUPPORTED)?;
        let title = title_of(&name);
        let status = ImportStatus {
            job: self.next.fetch_add(1, Ordering::Relaxed),
            title: if title.is_empty() { name } else { title },
            state: "waiting".into(),
            ..Default::default()
        };
        let job = Job {
            source: path.to_path_buf(),
            kind,
            ext,
            status: status.clone(),
        };
        let jobs = self.jobs.lock().unwrap_or_else(|p| p.into_inner());
        self.pending.fetch_add(1, Ordering::SeqCst);
        jobs.send(job).map_err(|_| codes::INTERNAL)?;
        Ok(status)
    }
}

/// Copia y deja el fondo en su carpeta, cuyo nombre devuelve.
fn import(
    dir: &Path,
    program: &Path,
    job: &Job,
    progress: impl FnMut(u8),
) -> Result<String, String> {
    if !dir.is_dir() {
        return Err(codes::WALLPAPERS_DIR_MISSING.into());
    }
    // Se abre antes de copiar: algo dañado no llega a la biblioteca. Si a este equipo le falta
    // con qué leer el video, se importa igual (puede verse con una copia compatible).
    let media = Media {
        file: job.source.clone(),
        is_video: job.kind == WallpaperKind::Video,
        preview: None,
    };
    if let Err(problem) = thumbs::picture(program, &media) {
        if [thumbs::FILE_DAMAGED, "image_too_large", "image_unreadable"].contains(&problem.as_str())
        {
            return Err(problem);
        }
    }

    let slug = slug_of(&job.status.title);
    let temp = dir.join(format!(
        "{TEMP_IMPORT}{}-{}",
        std::process::id(),
        job.status.job
    ));
    let result = (|| {
        std::fs::create_dir_all(&temp)?;
        let file = format!("{slug}.{}", job.ext);
        copy(&job.source, &temp.join(&file), progress)?;
        let folder = free_name(&slug, |name| dir.join(name).exists());
        // El id lleva la hora: dos fondos con el mismo nombre no chocan, ni siquiera si alguien
        // cambia de nombre una carpeta.
        let now = chrono::Utc::now().timestamp_micros().to_string();
        let id = format!(
            "{folder}-{}",
            &miraishin_core::copies::stable_hash(&[&folder, &now])[..8]
        );
        let text = manifest_text(&id, job.kind, &file, &job.status.title);
        std::fs::write(temp.join("manifest.json"), text)?;
        std::fs::rename(&temp, dir.join(&folder))?;
        Ok(folder)
    })();
    result.map_err(|e: std::io::Error| {
        tracing::warn!(error = %e, "could not copy the file");
        let _ = std::fs::remove_dir_all(&temp);
        match e.kind() {
            ErrorKind::StorageFull | ErrorKind::QuotaExceeded | ErrorKind::FileTooLarge => {
                "no_space".into()
            }
            _ => "copy_failed".into(),
        }
    })
}

/// Copia avisando el porcentaje, como mucho una vez por cada 1 % y por cada 100 ms.
fn copy(from: &Path, to: &Path, mut progress: impl FnMut(u8)) -> std::io::Result<()> {
    let mut input = std::fs::File::open(from)?;
    let total = input.metadata()?.len().max(1);
    let mut output = std::fs::File::create(to)?;
    let mut buffer = vec![0u8; 1 << 20];
    let (mut done, mut told) = (0u64, 0u8);
    let mut last = std::time::Instant::now();
    loop {
        let n = input.read(&mut buffer)?;
        if n == 0 {
            return output.sync_all();
        }
        output.write_all(&buffer[..n])?;
        done += n as u64;
        let percent = (done * 100 / total).min(99) as u8;
        if percent > told && last.elapsed() >= Duration::from_millis(100) {
            (told, last) = (percent, std::time::Instant::now());
            progress(percent);
        }
    }
}

/// Restos de una importación o un borrado que se cortó (se apagó el equipo).
fn clean_temporary(dir: &Path) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for e in entries.flatten() {
        let name = e.file_name();
        let name = name.to_string_lossy();
        if name.starts_with(TEMP_IMPORT) || name.starts_with(TEMP_REMOVE) {
            let _ = std::fs::remove_dir_all(e.path());
        }
    }
}

/// Borra la carpeta de un fondo, entera o nada: primero se le cambia el nombre, y si algo la
/// está usando no se toca. Bloquea (reintenta un par de segundos: en Windows, el reproductor
/// tarda un momento en soltar el video).
pub fn remove_folder(dir: &Path, folder: &str) -> std::io::Result<()> {
    let gone = dir.join(format!("{TEMP_REMOVE}{}-{folder}", std::process::id()));
    let mut tries = 0;
    while let Err(e) = std::fs::rename(dir.join(folder), &gone) {
        tries += 1;
        if tries == 20 || e.kind() == ErrorKind::NotFound {
            return Err(e);
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    if let Err(e) = std::fs::remove_dir_all(&gone) {
        // Ya no está en la biblioteca; lo que quede se limpia al arrancar.
        tracing::warn!(error = %e, "some files of a removed wallpaper are left");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn limpia_lo_que_quedo_a_medias() {
        let t = tempfile::tempdir().unwrap();
        for d in [
            ".wallpaper-import-1-1",
            ".wallpaper-removing-1-mar",
            "mar",
            ".otra",
        ] {
            std::fs::create_dir(t.path().join(d)).unwrap();
        }
        clean_temporary(t.path());
        assert!(!t.path().join(".wallpaper-import-1-1").exists());
        assert!(!t.path().join(".wallpaper-removing-1-mar").exists());
        assert!(t.path().join("mar").exists() && t.path().join(".otra").exists());
    }

    #[test]
    fn copia_con_avance() {
        let t = tempfile::tempdir().unwrap();
        let (a, b) = (t.path().join("a"), t.path().join("b"));
        std::fs::write(&a, vec![7u8; 3 << 20]).unwrap();
        copy(&a, &b, |p| assert!(p < 100)).unwrap();
        assert_eq!(std::fs::read(&b).unwrap().len(), 3 << 20);
    }
}
