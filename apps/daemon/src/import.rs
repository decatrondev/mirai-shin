//! Importar archivos a la biblioteca y quitar un fondo (fases 4.2 y 4.13): la parte con disco. Las reglas (nombres, manifiesto) están en `miraishin_core::import`.
//!
//! Se copia a una carpeta escondida (`.wallpaper-import-…`, que la biblioteca no lee) y se renombra al
//! terminar: una copia a medias nunca aparece como fondo.

use crate::thumbs::{self, Media};
use crate::Folder;
use miraishin_core::import::{free_name, kind_of, manifest_text, slug_of, title_of};
use miraishin_core::manifest::WallpaperKind;
use miraishin_ipc::{codes, events, Event, ImportFailure, ImportStatus};
use serde_json::json;
use std::cell::OnceCell;
use std::collections::hash_map::DefaultHasher;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::io::{ErrorKind, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::broadcast;

pub(crate) const TEMP_IMPORT: &str = ".wallpaper-import-";
const TEMP_REMOVE: &str = ".wallpaper-removing-";

/// Cada cuánto se avisa el avance, como mucho.
const TELL: Duration = Duration::from_millis(100);
/// Cada cuánto se relee la biblioteca mientras se copian muchos, como mínimo.
const SCAN: Duration = Duration::from_millis(1500);
/// Lo que se responde por dentro cuando alguien canceló.
const CANCELLED: &str = "cancelled";

/// Un archivo que se puede importar.
pub struct Source {
    pub is_video: bool,
    ext: String,
    /// El nombre que va a tener el fondo.
    title: String,
}

/// Qué se haría con ese archivo, según su nombre y lo que es. El error es un código.
pub fn codes_for(path: &Path) -> Result<Source, &'static str> {
    let meta = std::fs::metadata(path).map_err(|_| codes::IMPORT_NOT_FOUND)?;
    if meta.is_dir() {
        return Err(codes::IMPORT_IS_FOLDER);
    }
    let name = name_of(path);
    let (kind, ext) = kind_of(&name)
        .filter(|_| meta.is_file())
        .ok_or(codes::IMPORT_UNSUPPORTED)?;
    Ok(Source {
        is_video: kind == WallpaperKind::Video,
        ext,
        title: readable(&name),
    })
}

fn name_of(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// El nombre para mostrar: el título que va a llevar o, si no sirve, el del archivo.
fn shown(path: &Path) -> String {
    codes_for(path).map_or_else(|_| name_of(path), |s| s.title)
}

fn readable(name: &str) -> String {
    Some(title_of(name))
        .filter(|t| !t.is_empty())
        .unwrap_or_else(|| name.to_string())
}

/// Un fondo que ya está en la biblioteca.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Known {
    pub id: String,
    pub folder: String,
}

struct Entry {
    file: PathBuf,
    known: Option<Known>,
    /// La huella de unos pedazos. Se saca una vez, y solo si hace falta comparar.
    print: OnceCell<Option<u64>>,
}

/// Los archivos que ya están, por tamaño: solo se leen los que pesan exactamente lo mismo.
#[derive(Default)]
pub struct Index(HashMap<u64, Vec<Entry>>);

impl Index {
    pub fn add(&mut self, file: PathBuf, size: u64, known: Option<Known>) {
        self.0.entry(size).or_default().push(Entry {
            file,
            known,
            print: OnceCell::new(),
        });
    }

    /// Los que pesan lo mismo y coinciden en unos pedazos.
    fn alike(&self, path: &Path, size: u64) -> impl Iterator<Item = &Entry> {
        let same = self.0.get(&size).map(Vec::as_slice).unwrap_or_default();
        let print = if same.is_empty() {
            None
        } else {
            fingerprint(path, size)
        };
        same.iter().filter(move |e| {
            print.is_some() && *e.print.get_or_init(|| fingerprint(&e.file, size)) == print
        })
    }

    /// Alcanza para contar, sin leer videos enteros.
    pub fn looks_known(&self, path: &Path, size: u64) -> bool {
        self.alike(path, size).next().is_some()
    }

    /// El fondo que tiene exactamente el mismo archivo.
    fn find(&self, path: &Path, size: u64, stop: &AtomicBool) -> Option<&Known> {
        self.alike(path, size).find_map(|e| {
            e.known
                .as_ref()
                .filter(|_| same_content(path, &e.file, stop).unwrap_or(false))
        })
    }
}

/// La huella del comienzo, el medio y el final. `None` si no se puede leer.
fn fingerprint(path: &Path, size: u64) -> Option<u64> {
    const PIECE: u64 = 64 << 10;
    let mut file = std::fs::File::open(path).ok()?;
    let mut hasher = DefaultHasher::new();
    for at in [0, size / 2, size.saturating_sub(PIECE)] {
        let mut piece = Vec::new();
        file.seek(SeekFrom::Start(at)).ok()?;
        (&mut file).take(PIECE).read_to_end(&mut piece).ok()?;
        piece.hash(&mut hasher);
    }
    Some(hasher.finish())
}

fn same_content(a: &Path, b: &Path, stop: &AtomicBool) -> std::io::Result<bool> {
    let (mut a, mut b) = (std::fs::File::open(a)?, std::fs::File::open(b)?);
    let (mut x, mut y) = (Vec::new(), Vec::new());
    loop {
        if stop.load(Ordering::Relaxed) {
            return Ok(false);
        }
        x.clear();
        y.clear();
        (&mut a).take(1 << 20).read_to_end(&mut x)?;
        (&mut b).take(1 << 20).read_to_end(&mut y)?;
        if x != y {
            return Ok(false);
        }
        if x.is_empty() {
            return Ok(true);
        }
    }
}

/// Lo que se pide de una vez: uno o varios archivos.
struct Batch {
    files: Vec<PathBuf>,
    tag: Option<String>,
    stop: Arc<AtomicBool>,
    status: ImportStatus,
}

/// Lo que la importación necesita de la biblioteca.
pub trait Shelf: Send + 'static {
    /// Los fondos que hay, con su archivo.
    fn known(&self) -> Vec<(Known, PathBuf)>;
    /// Releer la carpeta: hay fondos nuevos.
    fn scan(&self);
    /// Ponerle una etiqueta a un fondo.
    fn tag(&self, id: &str, tag: &str);
    /// Cambiaron las etiquetas de fondos que ya estaban.
    fn tagged(&self);
}

type Running = Arc<Mutex<Vec<(ImportStatus, Arc<AtomicBool>)>>>;

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

/// La cola de importaciones: un archivo por vez, en su propio hilo.
pub struct Importer {
    batches: Mutex<mpsc::Sender<Batch>>,
    next: AtomicU64,
    /// Las que esperan o se están copiando.
    running: Running,
}

struct Worker<S> {
    wallpapers_dir: Folder,
    program: PathBuf,
    events: broadcast::Sender<Event>,
    shelf: S,
    running: Running,
}

impl Importer {
    pub fn start(
        wallpapers_dir: Folder,
        program: PathBuf,
        events: broadcast::Sender<Event>,
        shelf: impl Shelf,
    ) -> Self {
        let (batches, rx) = mpsc::channel::<Batch>();
        let running = Running::default();
        let worker = Worker {
            wallpapers_dir,
            program,
            events,
            shelf,
            running: running.clone(),
        };
        // Termina solo cuando se suelta `Importer`.
        std::thread::spawn(move || {
            clean_temporary(&worker.wallpapers_dir.get());
            for batch in rx {
                worker.run(batch);
            }
        });
        Self {
            batches: Mutex::new(batches),
            next: AtomicU64::new(1),
            running,
        }
    }

    /// Hay algo copiándose o esperando su turno.
    pub fn busy(&self) -> bool {
        !lock(&self.running).is_empty()
    }

    pub fn list(&self) -> Vec<ImportStatus> {
        lock(&self.running).iter().map(|(s, _)| s.clone()).collect()
    }

    /// Corta una importación, o todas. Avisan ellas al terminar.
    pub fn cancel(&self, job: Option<u64>) {
        for (status, stop) in lock(&self.running).iter() {
            if job.is_none_or(|j| j == status.job) {
                stop.store(true, Ordering::Relaxed);
            }
        }
    }

    /// Pone los archivos en la cola. Con uno solo que no sirve, el error es su código; con
    /// varios, los que no sirven se cuentan al final.
    pub fn add(
        &self,
        files: Vec<PathBuf>,
        tag: Option<String>,
    ) -> Result<ImportStatus, &'static str> {
        let first = files.first().ok_or(codes::INVALID_PARAMS)?;
        let title = match codes_for(first) {
            Ok(source) => source.title,
            Err(code) if files.len() == 1 => return Err(code),
            Err(_) => name_of(first),
        };
        let status = ImportStatus {
            job: self.next.fetch_add(1, Ordering::Relaxed),
            title,
            state: "waiting".into(),
            total: files.len() as u64,
            ..Default::default()
        };
        let stop = Arc::new(AtomicBool::new(false));
        let batch = Batch {
            files,
            tag,
            stop: stop.clone(),
            status: status.clone(),
        };
        lock(&self.running).push((status.clone(), stop));
        let sent = lock(&self.batches).send(batch);
        if sent.is_err() {
            lock(&self.running).retain(|(s, _)| s.job != status.job);
            return Err(codes::INTERNAL);
        }
        Ok(status)
    }
}

impl<S: Shelf> Worker<S> {
    fn tell(&self, status: &ImportStatus) {
        if let Some(r) = lock(&self.running)
            .iter_mut()
            .find(|(s, _)| s.job == status.job)
        {
            r.0 = status.clone();
        }
        let _ = self
            .events
            .send(Event::new(events::IMPORT_CHANGED, json!(status)));
    }

    fn run(&self, batch: Batch) {
        let Batch {
            files,
            tag,
            stop,
            mut status,
        } = batch;
        let total = files.len() as u64;
        let (mut folders, mut failures) = (Vec::new(), Vec::new());
        let mut first_known = None;
        let mut index = Index::default();
        for (known, file) in self.shelf.known() {
            if let Ok(meta) = std::fs::metadata(&file) {
                index.add(file, meta.len(), Some(known));
            }
        }
        status.state = "copying".into();
        self.tell(&status);
        let (mut told, mut next_scan) = (Instant::now(), Instant::now() + SCAN);
        let (mut unseen, mut cancelled) = (false, false);
        for file in &files {
            if stop.load(Ordering::Relaxed) {
                cancelled = true;
                break;
            }
            let done = status.finished;
            let source = codes_for(file);
            status.title = shown(file);
            let result = source.map_err(str::to_string).and_then(|source| {
                let size = std::fs::metadata(file).map_or(0, |m| m.len());
                if let Some(known) = index.find(file, size, &stop) {
                    return Ok((known.clone(), false));
                }
                let (dir, name) = (self.wallpapers_dir.get(), (status.job, done));
                let (known, copy) =
                    import(&dir, &self.program, file, &source, name, &stop, |percent| {
                        status.percent = whole_percent(done, total, percent);
                        if told.elapsed() >= TELL {
                            told = Instant::now();
                            self.tell(&status);
                        }
                    })?;
                index.add(copy, size, Some(known.clone()));
                Ok((known, true))
            });
            match result {
                Ok((known, is_new)) => {
                    if let Some(tag) = &tag {
                        self.shelf.tag(&known.id, tag);
                    }
                    if is_new {
                        tracing::info!(folder = %known.folder, "file imported");
                        folders.push(known.folder);
                        unseen = true;
                    } else {
                        status.known += 1;
                        first_known.get_or_insert(known.folder);
                    }
                }
                Err(problem) if problem == CANCELLED => {
                    cancelled = true;
                    break;
                }
                Err(problem) => {
                    tracing::warn!(%problem, "import failed");
                    failures.push(ImportFailure {
                        title: status.title.clone(),
                        problem,
                    });
                }
            }
            status.finished += 1;
            status.percent = whole_percent(status.finished, total, 0);
            if status.finished < total {
                if unseen && Instant::now() >= next_scan {
                    let start = Instant::now();
                    self.shelf.scan();
                    unseen = false;
                    // Con una biblioteca enorme, releer tarda: que no se vaya el tiempo en eso.
                    next_scan = Instant::now() + SCAN.max(start.elapsed() * 5);
                }
                if told.elapsed() >= TELL {
                    told = Instant::now();
                    // El número ya es el del siguiente: que el nombre también.
                    status.title = shown(&files[status.finished as usize]);
                    self.tell(&status);
                }
            }
        }
        if unseen {
            self.shelf.scan();
        }
        if tag.is_some() && status.known > 0 {
            self.shelf.tagged();
        }
        status.folder = folders.first().cloned().or(first_known);
        status.problem = failures.first().map(|f| f.problem.clone());
        status.state = if cancelled {
            "cancelled"
        } else if folders.is_empty() && status.known == 0 {
            "failed"
        } else {
            status.percent = 100;
            "done"
        }
        .into();
        status.folders = folders;
        status.failures = failures;
        lock(&self.running).retain(|(s, _)| s.job != status.job);
        self.tell(&status);
    }
}

/// El avance de todo: `done` archivos enteros y `percent` del que sigue.
fn whole_percent(done: u64, total: u64, percent: u8) -> u8 {
    ((done * 100 + u64::from(percent)) / total.max(1)).min(99) as u8
}

/// Copia y deja el fondo en su carpeta. Devuelve cuál es y dónde quedó el archivo.
fn import(
    dir: &Path,
    program: &Path,
    from: &Path,
    source: &Source,
    (job, number): (u64, u64),
    stop: &AtomicBool,
    progress: impl FnMut(u8),
) -> Result<(Known, PathBuf), String> {
    if !dir.is_dir() {
        return Err(codes::WALLPAPERS_DIR_MISSING.into());
    }
    // Se abre antes de copiar: algo dañado no llega a la biblioteca. Si a este equipo le falta
    // con qué leer el video, se importa igual (puede verse con una copia compatible).
    let media = Media {
        file: from.to_path_buf(),
        is_video: source.is_video,
        preview: None,
    };
    if let Err(problem) = thumbs::picture(program, &media) {
        if [thumbs::FILE_DAMAGED, "image_too_large", "image_unreadable"].contains(&problem.as_str())
        {
            return Err(problem);
        }
    }

    let kind = if source.is_video {
        WallpaperKind::Video
    } else {
        WallpaperKind::Image
    };
    let slug = slug_of(&source.title);
    let temp = dir.join(format!(
        "{TEMP_IMPORT}{}-{job}-{number}",
        std::process::id()
    ));
    let result = (|| {
        std::fs::create_dir_all(&temp)?;
        let file = format!("{slug}.{}", source.ext);
        copy(from, &temp.join(&file), stop, progress)?;
        let folder = free_name(&slug, |name| dir.join(name).exists());
        // El id lleva la hora: dos fondos con el mismo nombre no chocan, ni siquiera si alguien
        // cambia de nombre una carpeta.
        let now = chrono::Utc::now().timestamp_micros().to_string();
        let id = format!(
            "{folder}-{}",
            &miraishin_core::copies::stable_hash(&[&folder, &now])[..8]
        );
        let text = manifest_text(&id, kind, &file, &source.title);
        std::fs::write(temp.join("manifest.json"), text)?;
        std::fs::rename(&temp, dir.join(&folder))?;
        let copy = dir.join(&folder).join(file);
        Ok((Known { id, folder }, copy))
    })();
    result.map_err(|e: std::io::Error| {
        let _ = std::fs::remove_dir_all(&temp);
        if stop.load(Ordering::Relaxed) && e.kind() == ErrorKind::Interrupted {
            return CANCELLED.into();
        }
        tracing::warn!(error = %e, "could not copy the file");
        problem_of(&e)
    })
}

/// El código de por qué no se pudo copiar.
pub(crate) fn problem_of(e: &std::io::Error) -> String {
    match e.kind() {
        ErrorKind::StorageFull | ErrorKind::QuotaExceeded | ErrorKind::FileTooLarge => {
            codes::NO_SPACE.into()
        }
        _ => "copy_failed".into(),
    }
}

/// Copia avisando el porcentaje, como mucho una vez por cada 1 % y por cada 100 ms.
/// Si se cancela, el error es `Interrupted`.
fn copy(
    from: &Path,
    to: &Path,
    stop: &AtomicBool,
    mut progress: impl FnMut(u8),
) -> std::io::Result<()> {
    let mut input = std::fs::File::open(from)?;
    let total = input.metadata()?.len().max(1);
    let mut output = std::fs::File::create(to)?;
    let mut buffer = vec![0u8; 1 << 20];
    let (mut done, mut told) = (0u64, 0u8);
    let mut last = Instant::now();
    loop {
        if stop.load(Ordering::Relaxed) {
            return Err(ErrorKind::Interrupted.into());
        }
        let n = input.read(&mut buffer)?;
        if n == 0 {
            return output.sync_all();
        }
        output.write_all(&buffer[..n])?;
        done += n as u64;
        let percent = (done * 100 / total).min(99) as u8;
        if percent > told && last.elapsed() >= TELL {
            (told, last) = (percent, Instant::now());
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
        let stop = AtomicBool::new(false);
        copy(&a, &b, &stop, |p| assert!(p < 100)).unwrap();
        assert_eq!(std::fs::read(&b).unwrap().len(), 3 << 20);
        stop.store(true, Ordering::Relaxed);
        let e = copy(&a, &b, &stop, |_| ()).unwrap_err();
        assert_eq!(e.kind(), ErrorKind::Interrupted);
    }

    #[test]
    fn encuentra_el_mismo_archivo() {
        let t = tempfile::tempdir().unwrap();
        let put = |name: &str, at: usize| {
            let mut bytes = vec![0u8; 3 << 20];
            bytes[at] = 1;
            let path = t.path().join(name);
            std::fs::write(&path, bytes).unwrap();
            path
        };
        let size = 3 << 20;
        // Distintos solo donde no miran las muestras: lo nota la comparación entera.
        let (a, b, same) = (put("a", 500_000), put("b", 600_000), put("c", 500_000));
        let known = Known {
            id: "1".into(),
            folder: "a".into(),
        };
        let mut index = Index::default();
        index.add(a, size, Some(known.clone()));
        let stop = AtomicBool::new(false);
        assert_eq!(index.find(&same, size, &stop), Some(&known));
        assert_eq!(index.find(&b, size, &stop), None);
        assert!(index.looks_known(&same, size));
        assert!(!index.looks_known(&same, size - 1));
        assert!(!index.looks_known(&put("d", 10), size));
    }

    #[test]
    fn avance_de_todo() {
        assert_eq!(whole_percent(0, 1, 40), 40);
        assert_eq!(whole_percent(1, 4, 0), 25);
        assert_eq!(whole_percent(3, 4, 100), 99);
    }
}
