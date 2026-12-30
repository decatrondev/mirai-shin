//! Copias compatibles de los videos (fase 2.9): la parte con disco y procesos. Las reglas
//! están en `miraishin_core::copies`.
//!
//! Cada fondo tiene su carpeta en `<datos>/video-copies/<hash de la carpeta>/` con un
//! `folder.txt` (el nombre del fondo, para poder limpiar) y sus copias. La copia se escribe
//! como `.part` y se renombra al terminar, así una copia a medias nunca se reproduce.

use std::ffi::OsStr;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};

use miraishin_core::copies::{self, CopyTarget, VideoInfo};

/// La carpeta de copias de un fondo.
pub fn folder_dir(copies_dir: &Path, folder: &str) -> PathBuf {
    copies_dir.join(copies::folder_dir_name(folder))
}

/// Dónde está la copia de un fondo para un destino.
pub fn copy_path(copies_dir: &Path, folder: &str, version: &str, target: &CopyTarget) -> PathBuf {
    copies_dir
        .join(copies::folder_dir_name(folder))
        .join(copies::copy_file_name(version, target))
}

/// Dónde está la copia liviana que usan las reglas por app (fase 4.11).
pub fn rule_copy_path(
    copies_dir: &Path,
    folder: &str,
    version: &str,
    target: &CopyTarget,
) -> PathBuf {
    folder_dir(copies_dir, folder).join(copies::rule_copy_file_name(version, target))
}

/// ¿Es una copia de una regla por app?
pub fn is_rule_copy(path: &Path) -> bool {
    path.file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n.starts_with(copies::RULE_COPY))
}

/// ¿Este equipo no tiene GPU real? (Linux: fabricantes de `/sys/class/drm`.) En Windows,
/// por ahora, se supone que sí la tiene.
pub fn no_real_gpu() -> bool {
    #[cfg(target_os = "linux")]
    {
        let mut vendors = Vec::new();
        if let Ok(dir) = std::fs::read_dir("/sys/class/drm") {
            for e in dir.flatten() {
                let name = e.file_name().to_string_lossy().into_owned();
                // card0, card1… (no card0-HDMI-A-1, que son las salidas).
                if name.starts_with("card") && !name.contains('-') {
                    if let Some(v) = std::fs::read_to_string(e.path().join("device/vendor"))
                        .ok()
                        .and_then(|t| copies::parse_vendor(&t))
                    {
                        vendors.push(v);
                    }
                }
            }
        }
        copies::no_real_gpu(&vendors)
    }
    #[cfg(not(target_os = "linux"))]
    {
        false
    }
}

/// El programa `ffmpeg`: primero el que viene con la app (en Windows, junto al servicio; en el
/// Flatpak, `/app/bin`) y, si no está, el del sistema.
pub fn find_ffmpeg() -> Option<PathBuf> {
    let own = if cfg!(windows) {
        std::env::current_exe()
            .ok()
            .and_then(|exe| exe.parent().map(Path::to_path_buf))
    } else {
        Some(PathBuf::from("/app/bin"))
    };
    first_ffmpeg(own, std::env::var_os("PATH").as_deref())
}

fn first_ffmpeg(own: Option<PathBuf>, path: Option<&OsStr>) -> Option<PathBuf> {
    let name = format!("ffmpeg{}", std::env::consts::EXE_SUFFIX);
    own.into_iter()
        .chain(path.into_iter().flat_map(std::env::split_paths))
        .map(|dir| dir.join(&name))
        .find(|file| file.is_file())
}

/// Lee códec, tamaño y cuadros del video con `ffmpeg -i` (solo la cabecera, como mucho 5 s).
/// `None` si no hay `ffmpeg` o no se entiende: entonces se sigue como si necesitara copia.
pub fn probe(ffmpeg: Option<&Path>, input: &Path) -> Option<VideoInfo> {
    let mut child = crate::quiet_command(ffmpeg?)
        .args(copies::probe_args(input))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .ok()?;
    let stderr = child.stderr.take()?;
    let reader = std::thread::spawn(move || {
        let mut text = String::new();
        let _ = std::io::Read::read_to_string(&mut BufReader::new(stderr), &mut text);
        text
    });
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if std::time::Instant::now() < deadline => {
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                tracing::warn!(file = %input.display(), "reading the video header took too long");
                return None;
            }
        }
    }
    copies::parse_video_info(&reader.join().ok()?)
}

/// Se dejó a medias a propósito (`cancel`): no es un problema.
pub const CANCELLED: &str = "copy_cancelled";

/// Crea la copia (bloquea: se llama desde un hilo propio). `progress` recibe el porcentaje.
/// Devuelve el código del problema si falla: `copy_unavailable` (no hay `ffmpeg`),
/// `video_damaged` (el archivo está roto: `ffmpeg` no lo puede abrir), `copy_failed` (no se
/// pudo convertir por otra razón, por ejemplo falta espacio).
pub fn make_copy(
    ffmpeg: Option<&Path>,
    input: &Path,
    output: &Path,
    target: &CopyTarget,
    cancel: Option<&AtomicBool>,
    mut progress: impl FnMut(u8),
) -> Result<(), &'static str> {
    let ffmpeg = ffmpeg.ok_or("copy_unavailable")?;
    let dir = output.parent().ok_or("copy_failed")?;
    std::fs::create_dir_all(dir).map_err(|_| "copy_failed")?;
    let part = output.with_extension("webm.part");
    let mut child = crate::quiet_command(ffmpeg)
        .args(copies::ffmpeg_args(input, &part, target))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|_| "copy_unavailable")?;

    // La duración llega por la salida de errores; el avance, por la estándar.
    let stderr = child.stderr.take();
    let (dur_tx, dur_rx) = std::sync::mpsc::channel();
    let reader = std::thread::spawn(move || {
        let mut tail = Vec::new();
        if let Some(err) = stderr {
            for line in BufReader::new(err).lines().map_while(Result::ok) {
                if let Some(d) = copies::parse_duration_us(&line) {
                    let _ = dur_tx.send(d);
                }
                tail.push(line);
                if tail.len() > 20 {
                    tail.remove(0);
                }
            }
        }
        tail
    });
    let mut total = 0;
    if let Some(out) = child.stdout.take() {
        for line in BufReader::new(out).lines().map_while(Result::ok) {
            if total == 0 {
                total = dur_rx.try_recv().unwrap_or(0);
            }
            // `ffmpeg` cuenta cómo va cada medio segundo.
            if cancel.is_some_and(|c| c.load(Ordering::Relaxed)) {
                let _ = child.kill();
                let _ = child.wait();
                let _ = std::fs::remove_file(&part);
                return Err(CANCELLED);
            }
            if let Some(done) = copies::parse_progress_us(&line) {
                progress(copies::percent(done, total));
            }
        }
    }
    let status = child.wait().map_err(|_| "copy_failed")?;
    let tail = reader.join().unwrap_or_default();
    if !status.success() {
        tracing::warn!(status = ?status.code(), last = ?tail.last(), "video copy failed");
        let _ = std::fs::remove_file(&part);
        return Err(if could_not_start(status.code()) {
            "copy_unavailable"
        } else if copies::is_damaged_input(&tail) {
            "video_damaged"
        } else {
            "copy_failed"
        });
    }
    std::fs::rename(&part, output).map_err(|_| {
        let _ = std::fs::remove_file(&part);
        "copy_failed"
    })?;
    Ok(())
}

/// ¿Windows no pudo ni abrir el programa? Pasa si a `ffmpeg.exe` le falta una DLL, o si está
/// dañada: el proceso termina con uno de estos códigos sin llegar a correr.
fn could_not_start(code: Option<i32>) -> bool {
    const DLL_NOT_FOUND: u32 = 0xC000_0135;
    const ENTRYPOINT_NOT_FOUND: u32 = 0xC000_0139;
    const INVALID_IMAGE_FORMAT: u32 = 0xC000_007B;
    cfg!(windows)
        && code.is_some_and(|c| {
            [DLL_NOT_FOUND, ENTRYPOINT_NOT_FOUND, INVALID_IMAGE_FORMAT].contains(&(c as u32))
        })
}

/// Anota a qué fondo pertenece su carpeta de copias y borra las copias viejas de ese fondo
/// (de otra versión del video o de otro destino), menos `keep`. Solo las de su clase: las de las
/// reglas (`rule`) o las demás.
pub fn prepare_folder(copies_dir: &Path, folder: &str, keep: &[PathBuf], rule: bool) {
    let dir = copies_dir.join(copies::folder_dir_name(folder));
    if std::fs::create_dir_all(&dir).is_err() {
        return;
    }
    let _ = std::fs::write(dir.join("folder.txt"), folder);
    if let Ok(entries) = std::fs::read_dir(&dir) {
        for e in entries.flatten() {
            let p = e.path();
            let is_copy = p.extension().is_some_and(|x| x == "webm" || x == "part");
            if is_copy && is_rule_copy(&p) == rule && !keep.contains(&p) {
                let _ = std::fs::remove_file(&p);
            }
        }
    }
}

/// ¿Es una copia de ahorro? (De cualquier fondo y versión.)
pub fn is_saver(path: &Path) -> bool {
    let t = CopyTarget::SAVER;
    path.file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n.starts_with(&format!("{}-{}-", t.label(), t.fps_cap)))
}

/// Las copias de ahorro terminadas, de todos los fondos.
pub fn saver_copies(copies_dir: &Path) -> Vec<PathBuf> {
    finished(copies_dir, is_saver)
}

/// Las copias terminadas de las reglas por app, de todos los fondos.
pub fn rule_copies(copies_dir: &Path) -> Vec<PathBuf> {
    finished(copies_dir, is_rule_copy)
}

fn finished(copies_dir: &Path, kind: fn(&Path) -> bool) -> Vec<PathBuf> {
    let files = |dir: &Path| std::fs::read_dir(dir).into_iter().flatten().flatten();
    files(copies_dir)
        .flat_map(|folder| files(&folder.path()).map(|f| f.path()).collect::<Vec<_>>())
        .filter(|p| p.extension().is_some_and(|x| x == "webm") && kind(p))
        .collect()
}

/// Borra las carpetas de copias de fondos que ya no existen. `exists` dice si un fondo
/// sigue en la biblioteca. Las copias a medias (`.part`) de una sesión anterior también.
pub fn cleanup(copies_dir: &Path, exists: impl Fn(&str) -> bool) {
    let Ok(entries) = std::fs::read_dir(copies_dir) else {
        return;
    };
    for e in entries.flatten() {
        let dir = e.path();
        if !dir.is_dir() {
            continue;
        }
        let folder = std::fs::read_to_string(dir.join("folder.txt")).ok();
        if folder.as_deref().is_none_or(|f| !exists(f)) {
            let _ = std::fs::remove_dir_all(&dir);
            continue;
        }
        if let Ok(files) = std::fs::read_dir(&dir) {
            for f in files.flatten() {
                if f.path().extension().is_some_and(|x| x == "part") {
                    let _ = std::fs::remove_file(f.path());
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn limpieza() {
        let t = tempfile::tempdir().unwrap();
        let root = t.path();
        let keep = copy_path(root, "olas", "v2", &CopyTarget::SAVER);
        let old = copy_path(root, "olas", "v1", &CopyTarget::SAVER);
        std::fs::create_dir_all(keep.parent().unwrap()).unwrap();
        std::fs::write(&keep, b"x").unwrap();
        std::fs::write(&old, b"x").unwrap();
        prepare_folder(root, "olas", std::slice::from_ref(&keep), false);
        assert!(keep.is_file() && !old.exists());

        let gone = copy_path(root, "borrado", "v1", &CopyTarget::SAVER);
        prepare_folder(root, "borrado", &[], false);
        std::fs::write(&gone, b"x").unwrap();
        std::fs::write(keep.with_extension("webm.part"), b"x").unwrap();
        cleanup(root, |f| f == "olas");
        assert!(keep.is_file());
        assert!(!keep.with_extension("webm.part").exists());
        assert!(!gone.parent().unwrap().exists());
    }

    #[test]
    fn primero_el_ffmpeg_que_viene_con_la_app() {
        let t = tempfile::tempdir().unwrap();
        let name = format!("ffmpeg{}", std::env::consts::EXE_SUFFIX);
        let put = |dir: &str| {
            let dir = t.path().join(dir);
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join(&name), b"x").unwrap();
            dir
        };
        let (own, system) = (put("con la app ñ"), put("sistema"));
        let empty = t.path().join("vacía");
        let path = std::env::join_paths([&empty, &system]).unwrap();
        let find = |own: &Path| first_ffmpeg(Some(own.to_path_buf()), Some(&path));

        assert_eq!(find(&own), Some(own.join(&name)));
        assert_eq!(find(&empty), Some(system.join(&name)));
        assert_eq!(first_ffmpeg(None, Some(&path)), Some(system.join(&name)));
        assert_eq!(first_ffmpeg(Some(empty), None), None);
    }

    #[test]
    fn ffmpeg_sin_una_de_sus_dll() {
        assert_eq!(could_not_start(Some(-1073741515)), cfg!(windows));
        assert!(!could_not_start(Some(1)) && !could_not_start(None));
    }

    #[test]
    fn sin_ffmpeg() {
        let t = tempfile::tempdir().unwrap();
        let r = make_copy(
            None,
            &t.path().join("a.mp4"),
            &t.path().join("c/a.webm"),
            &CopyTarget::SAVER,
            None,
            |_| {},
        );
        assert_eq!(r, Err("copy_unavailable"));
    }
}
