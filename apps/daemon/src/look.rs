//! Mirar una carpeta antes de importarla (fase 4.13): qué hay, qué ya está en la biblioteca y si
//! entra en el disco. No copia nada.

use crate::import::{codes_for, Index, Source};
use miraishin_core::manifest;
use miraishin_ipc::{codes, FolderLook, LookGroup};
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// Cuántos archivos se importan por vez.
pub const MAX_FILES: usize = 1000;
/// Hasta dónde se mira, para que elegir un disco entero no deje a nadie esperando.
const MAX_ENTRIES: usize = 100_000;
const MAX_TIME: Duration = Duration::from_secs(8);
const MAX_DEPTH: usize = 16;

/// Lo encontrado en la carpeta, o en sus subcarpetas.
#[derive(Default)]
struct Found {
    files: Vec<PathBuf>,
    unsupported: u64,
    ready: u64,
    too_many: bool,
}

/// Lo que se va a importar de una carpeta.
pub struct Look {
    pub info: FolderLook,
    pub here: Vec<PathBuf>,
    pub below: Vec<PathBuf>,
}

/// Mira `dir`. `deep`: también las subcarpetas.
pub fn look(
    dir: &Path,
    wallpapers: &Path,
    index: &mut Index,
    deep: bool,
) -> Result<Look, &'static str> {
    let own = real(wallpapers).ok_or(codes::WALLPAPERS_DIR_MISSING)?;
    let whole = real(dir).ok_or(codes::IMPORT_NOT_FOUND)?;
    if whole.starts_with(&own) {
        return Err(codes::IMPORT_OWN_FOLDER);
    }
    let (here, below) = walk(dir, &own, deep).ok_or(codes::IMPORT_NOT_FOUND)?;
    let name = whole
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let info = FolderLook {
        tag: miraishin_core::tags::clean(&name),
        here: group(&here, index),
        below: group(&below, index),
        limit: MAX_FILES as u64,
        free: free_space(wallpapers),
        name,
    };
    Ok(Look {
        info,
        here: here.files,
        below: below.files,
    })
}

/// La ruta de verdad, para comparar: sin `..`, enlaces ni distintas mayúsculas en Windows.
fn real(path: &Path) -> Option<PathBuf> {
    std::fs::canonicalize(path).ok()
}

/// `None` si no se puede leer la carpeta.
fn walk(root: &Path, own: &Path, deep: bool) -> Option<(Found, Found)> {
    let end = Instant::now() + MAX_TIME;
    let (mut here, mut below) = (Found::default(), Found::default());
    if is_ready(root) {
        here.ready = 1;
        return Some((here, below));
    }
    let mut left = MAX_ENTRIES;
    let mut queue = VecDeque::from([(root.to_path_buf(), 0usize)]);
    while let Some((dir, depth)) = queue.pop_front() {
        // Un fondo armado se cuenta entero y no se mira por dentro.
        if depth > 0 && is_ready(&dir) {
            below.ready += 1;
            continue;
        }
        let found = if depth == 0 { &mut here } else { &mut below };
        let read = match std::fs::read_dir(&dir) {
            Ok(r) => r,
            Err(_) if depth == 0 => return None,
            Err(_) => continue,
        };
        for entry in read.flatten() {
            if left == 0 || Instant::now() >= end || found.files.len() > MAX_FILES {
                found.too_many = true;
                break;
            }
            left -= 1;
            // Sin seguir enlaces: podrían salir de la carpeta, o dar vueltas.
            let Ok(meta) = std::fs::symlink_metadata(entry.path()) else {
                continue;
            };
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') || is_hidden(&meta) {
                continue;
            }
            let path = entry.path();
            if meta.is_dir() {
                let is_own =
                    || path.file_name() == own.file_name() && real(&path).as_deref() == Some(own);
                if deep && depth < MAX_DEPTH && !is_own() {
                    queue.push_back((path, depth + 1));
                }
            } else if meta.is_file() {
                match miraishin_core::import::kind_of(&name) {
                    Some(_) => found.files.push(path),
                    None => found.unsupported += 1,
                }
            }
        }
        if below.too_many || here.too_many {
            break;
        }
    }
    for found in [&mut here, &mut below] {
        found
            .files
            .sort_by_cached_key(|p| p.to_string_lossy().to_lowercase());
    }
    here.too_many |= here.files.len() > MAX_FILES;
    below.too_many |= here.files.len() + below.files.len() > MAX_FILES;
    Some((here, below))
}

/// Tiene un `manifest.json` de los nuestros (otros programas usan el mismo nombre).
fn is_ready(dir: &Path) -> bool {
    std::fs::read_to_string(dir.join("manifest.json"))
        .is_ok_and(|text| manifest::validate(&text, |_| true).is_ok())
}

#[cfg(windows)]
fn is_hidden(meta: &std::fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    const HIDDEN: u32 = 2;
    meta.file_attributes() & HIDDEN != 0
}

#[cfg(not(windows))]
fn is_hidden(_: &std::fs::Metadata) -> bool {
    false
}

fn group(found: &Found, index: &mut Index) -> LookGroup {
    let mut out = LookGroup {
        unsupported: found.unsupported,
        ready: found.ready,
        too_many: found.too_many,
        ..Default::default()
    };
    // Con demasiados no se importa nada: no hace falta leerlos.
    if found.too_many {
        return out;
    }
    for path in &found.files {
        let size = std::fs::metadata(path).map_or(0, |m| m.len());
        if index.looks_known(path, size) {
            out.known += 1;
            continue;
        }
        index.add(path.clone(), size, None);
        out.bytes += size;
        match codes_for(path) {
            Ok(Source { is_video: true, .. }) => out.videos += 1,
            _ => out.images += 1,
        }
    }
    out
}

/// Bytes que puede usar esta persona en el disco de `dir`.
#[cfg(unix)]
pub fn free_space(dir: &Path) -> Option<u64> {
    let s = rustix::fs::statvfs(dir).ok()?;
    s.f_bavail.checked_mul(s.f_frsize)
}

#[cfg(windows)]
pub fn free_space(dir: &Path) -> Option<u64> {
    use std::os::windows::ffi::OsStrExt;
    let name: Vec<u16> = dir.as_os_str().encode_wide().chain([0]).collect();
    let mut free = 0u64;
    // SAFETY: `name` termina en cero y vive durante la llamada; `free` es nuestro y los otros dos
    // se pueden dejar vacíos.
    let ok = unsafe {
        windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW(
            name.as_ptr(),
            &mut free,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    };
    (ok != 0).then_some(free)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn put(path: PathBuf, text: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    fn setup() -> (tempfile::TempDir, PathBuf, PathBuf) {
        let t = tempfile::tempdir().unwrap();
        let (own, dir) = (t.path().join("fondos"), t.path().join("Japón"));
        std::fs::create_dir(&own).unwrap();
        std::fs::create_dir(&dir).unwrap();
        (t, own, dir)
    }

    #[test]
    fn cuenta_lo_que_hay() {
        let (_t, own, dir) = setup();
        put(dir.join("b.PNG"), "imagen b");
        put(dir.join("a.mp4"), "video");
        put(dir.join("repetida.png"), "imagen b");
        put(dir.join("notas.txt"), "x");
        put(dir.join(".escondida.png"), "y");
        put(dir.join("mas/c.jpg"), "imagen c");
        put(dir.join("mas/otra/otra-vez.mp4"), "video");
        put(
            dir.join("armado/manifest.json"),
            r#"{"schema_version":1,"id":"x","type":"image","file":"d.png","title":"D"}"#,
        );
        put(dir.join("armado/d.png"), "imagen d");
        // De otro programa: es una carpeta como cualquiera.
        put(dir.join("web/manifest.json"), r#"{"name":"otra cosa"}"#);
        put(dir.join("web/e.webp"), "imagen e");

        let l = look(&dir, &own, &mut Index::default(), true).unwrap();
        let i = &l.info;
        assert_eq!(
            (i.name.as_str(), i.tag.as_deref()),
            ("Japón", Some("Japón"))
        );
        assert_eq!((i.here.images, i.here.videos, i.here.known), (1, 1, 1));
        assert_eq!((i.here.unsupported, i.here.bytes), (1, 13));
        assert_eq!((i.below.images, i.below.videos, i.below.known), (2, 0, 1));
        assert_eq!((i.below.ready, i.below.unsupported), (1, 1));
        assert!(!i.here.too_many && !i.below.too_many && i.free.is_some());
        let names: Vec<_> = l.here.iter().map(|p| p.file_name().unwrap()).collect();
        assert_eq!(names, ["a.mp4", "b.PNG", "repetida.png"]);
        assert_eq!(
            look(&dir, &own, &mut Index::default(), false)
                .unwrap()
                .below
                .len(),
            0
        );
    }

    #[test]
    fn la_carpeta_de_fondos_no_se_importa() {
        let (t, own, _) = setup();
        put(own.join("mar/mar.png"), "x");
        put(t.path().join("suelta.png"), "y");
        let code = |d: &Path| look(d, &own, &mut Index::default(), true).err();
        assert_eq!(code(&own), Some(codes::IMPORT_OWN_FOLDER));
        assert_eq!(code(&own.join("mar")), Some(codes::IMPORT_OWN_FOLDER));
        assert_eq!(code(&t.path().join("nada")), Some(codes::IMPORT_NOT_FOUND));
        // La que la contiene sí, pero sin entrar en ella.
        let l = look(t.path(), &own, &mut Index::default(), true).unwrap();
        assert_eq!((l.here.len(), l.below.len()), (1, 0));
    }

    #[test]
    fn un_fondo_armado_no_se_parte() {
        let (_t, own, dir) = setup();
        let text = r#"{"schema_version":1,"id":"x","type":"image","file":"d.png","title":"D"}"#;
        put(dir.join("manifest.json"), text);
        put(dir.join("d.png"), "x");
        let l = look(&dir, &own, &mut Index::default(), true).unwrap();
        assert_eq!((l.here.len(), l.info.here.ready), (0, 1));
    }

    #[test]
    fn demasiados() {
        let (_t, own, dir) = setup();
        for i in 0..MAX_FILES {
            put(dir.join(format!("{i}.png")), &i.to_string());
        }
        let l = look(&dir, &own, &mut Index::default(), true).unwrap();
        assert!(!l.info.here.too_many && !l.info.below.too_many);
        assert_eq!(l.info.here.images, MAX_FILES as u64);
        // Uno más en una subcarpeta: la carpeta sola todavía se puede.
        put(dir.join("mas/uno.png"), "uno");
        let l = look(&dir, &own, &mut Index::default(), true).unwrap();
        assert!(!l.info.here.too_many && l.info.below.too_many);
        put(dir.join("uno.png"), "dos");
        let l = look(&dir, &own, &mut Index::default(), true).unwrap();
        assert!(l.info.here.too_many);
    }

    #[cfg(unix)]
    #[test]
    fn no_sigue_enlaces() {
        let (t, own, dir) = setup();
        put(t.path().join("afuera/x.png"), "x");
        std::os::unix::fs::symlink(t.path().join("afuera"), dir.join("enlace")).unwrap();
        std::os::unix::fs::symlink(t.path().join("afuera/x.png"), dir.join("x.png")).unwrap();
        let l = look(&dir, &own, &mut Index::default(), true).unwrap();
        assert_eq!((l.here.len(), l.below.len()), (0, 0));
    }
}
