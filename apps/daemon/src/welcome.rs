//! Lo que necesita la bienvenida de la primera vez (fase 4.15): qué tiene el equipo para los
//! videos, y el fondo de ejemplo. Todo se mira al pedirlo, no en cada arranque.

use crate::import::{problem_of, TEMP_IMPORT};
use miraishin_core::import::{free_name, slug_of};
use miraishin_ipc::codes;
use serde_json::json;
use std::io::{ErrorKind, Read};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, Instant};

/// Con este argumento el programa no es el daemon: termina bien si está libmpv. Va en un proceso
/// aparte para no dejarla cargada en el daemon, que en KDE no la usa.
pub const FIND_MPV_ARG: &str = "--find-mpv";

const VIDEO: &str = "brasa.webm";
const PREVIEW: &str = "brasa.webp";
/// El `id` del fondo de ejemplo en la biblioteca, o su comienzo.
pub const EXAMPLE_ID: &str = "miraishin-example-brasa";

/// Dónde está el fondo de ejemplo: junto al programa (en el zip de Windows) o en `share`.
pub fn example_dir() -> PathBuf {
    let Some(bin) = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(Path::to_path_buf))
    else {
        return PathBuf::new();
    };
    let beside = bin.join("example");
    if beside.is_dir() {
        return beside;
    }
    bin.join("../share")
        .join(&miraishin_brand::get().app_id)
        .join("example")
}

pub fn has_example(dir: &Path) -> bool {
    dir.join(VIDEO).is_file()
}

/// Copia el ejemplo a la carpeta de fondos, con su manifiesto. Devuelve la carpeta nueva.
pub fn add_example(from: &Path, wallpapers: &Path, title: &str) -> Result<String, String> {
    if !has_example(from) {
        return Err(codes::EXAMPLE_MISSING.into());
    }
    if !wallpapers.is_dir() {
        return Err(codes::WALLPAPERS_DIR_MISSING.into());
    }
    // Entera o nada, como al importar: si se corta, se limpia en el próximo arranque.
    let temp = wallpapers.join(format!("{TEMP_IMPORT}{}-example", std::process::id()));
    let made = (|| {
        std::fs::create_dir_all(&temp)?;
        std::fs::copy(from.join(VIDEO), temp.join(VIDEO))?;
        let preview = match std::fs::copy(from.join(PREVIEW), temp.join(PREVIEW)) {
            Ok(_) => Some(PREVIEW),
            Err(e) if e.kind() == ErrorKind::NotFound => None,
            Err(e) => return Err(e),
        };
        let folder = free_name(&slug_of(title), |name| wallpapers.join(name).exists());
        let now = chrono::Utc::now().timestamp_micros().to_string();
        let mut manifest = json!({
            "schema_version": miraishin_core::manifest::SCHEMA_VERSION,
            "id": format!("{EXAMPLE_ID}-{}", &miraishin_core::copies::stable_hash(&[&now])[..8]),
            "type": "video",
            "file": VIDEO,
            "title": title,
            "author": miraishin_brand::get().name,
        });
        if let Some(preview) = preview {
            manifest["preview"] = json!(preview);
        }
        std::fs::write(temp.join("manifest.json"), format!("{manifest:#}\n"))?;
        std::fs::rename(&temp, wallpapers.join(&folder))?;
        Ok(folder)
    })();
    made.map_err(|e: std::io::Error| {
        let _ = std::fs::remove_dir_all(&temp);
        tracing::warn!(error = %e, "could not add the example wallpaper");
        problem_of(&e)
    })
}

/// ¿Está libmpv? Lo contesta otro proceso (`FIND_MPV_ARG`).
pub fn has_mpv(program: &Path) -> bool {
    let mut command = crate::quiet_command(program);
    command.arg(FIND_MPV_ARG);
    answer(command).is_some_and(|(ok, _)| ok)
}

/// ¿`ffmpeg` lee HEVC? `None` si no contestó.
pub fn reads_hevc(ffmpeg: &Path) -> Option<bool> {
    let mut command = crate::quiet_command(ffmpeg);
    command.args(["-hide_banner", "-decoders"]);
    answer(command)
        .filter(|(ok, _)| *ok)
        .map(|(_, text)| lists_hevc(&text))
}

/// Solo el decodificador `hevc`: los demás (`hevc_cuvid`, `hevc_qsv`…) piden una tarjeta gráfica
/// en particular, y salen en la lista aunque no esté.
fn lists_hevc(decoders: &str) -> bool {
    decoders
        .lines()
        .any(|l| l.split_whitespace().nth(1) == Some("hevc"))
}

/// Si terminó bien y lo que escribió. `None` si no arrancó o tardó demasiado.
fn answer(mut command: std::process::Command) -> Option<(bool, String)> {
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let mut stdout = child.stdout.take()?;
    let reader = std::thread::spawn(move || {
        let mut text = Vec::new();
        let _ = stdout.read_to_end(&mut text);
        String::from_utf8_lossy(&text).into_owned()
    });
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Some((status.success(), reader.join().ok()?)),
            Ok(None) if Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(10));
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
}

/// La distribución, para saber qué parte de la documentación abrir. Dentro del Flatpak sería la
/// del Flatpak: ahí no se usa.
pub fn distro() -> &'static str {
    if cfg!(target_os = "linux") {
        distro_of(&std::fs::read_to_string("/etc/os-release").unwrap_or_default())
    } else {
        "other"
    }
}

fn distro_of(os_release: &str) -> &'static str {
    let value = |key: &str| {
        os_release
            .lines()
            .find_map(|l| l.strip_prefix(key)?.strip_prefix('='))
            .unwrap_or_default()
            .trim_matches(['"', '\''])
            .to_ascii_lowercase()
    };
    let id = value("ID");
    let like = value("ID_LIKE");
    // Nobara dice que se parece a Fedora, pero tiene sus propios paquetes: va primero, por su ID.
    for name in std::iter::once(id.as_str()).chain(like.split_whitespace()) {
        match name {
            "nobara" => return "nobara",
            "fedora" => return "fedora",
            "arch" => return "arch",
            n if n.starts_with("opensuse") => return "opensuse",
            _ => {}
        }
    }
    "other"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn distribucion() {
        for (text, expected) in [
            (
                "NAME=\"Nobara Linux\"\nID=nobara\nID_LIKE=\"rhel centos fedora\"\n",
                "nobara",
            ),
            ("ID=fedora\nVERSION_ID=44\n", "fedora"),
            (
                "ID=\"opensuse-tumbleweed\"\nID_LIKE=\"opensuse suse\"\n",
                "opensuse",
            ),
            ("ID=manjaro\nID_LIKE=arch\n", "arch"),
            ("ID=ubuntu\nID_LIKE=debian\n", "other"),
            ("", "other"),
        ] {
            assert_eq!(distro_of(text), expected, "{text}");
        }
    }

    #[test]
    fn hevc_solo_cuenta_el_de_verdad() {
        let full = " V..... = Video\n ------\n VFS..D hevc                 HEVC (High Efficiency Video Coding)\n V..... hevc_cuvid           Nvidia CUVID HEVC decoder (codec hevc)\n";
        assert!(lists_hevc(full));
        let free = " V..... hevc_cuvid           Nvidia CUVID HEVC decoder (codec hevc)\n V....D hevc_qsv             HEVC video (codec hevc)\n VFS..D vp9                  Google VP9\n";
        assert!(!lists_hevc(free));
        assert_eq!(reads_hevc(Path::new("no-hay-ffmpeg")), None);
    }

    #[test]
    fn ejemplo_entero_o_nada() {
        let dir = tempfile::tempdir().unwrap();
        let (from, to) = (dir.path().join("example"), dir.path().join("wallpapers"));
        assert_eq!(
            add_example(&from, &to, "Brasa"),
            Err(codes::EXAMPLE_MISSING.into())
        );
        std::fs::create_dir_all(&from).unwrap();
        std::fs::write(from.join(VIDEO), b"video").unwrap();
        assert_eq!(
            add_example(&from, &to, "Brasa"),
            Err(codes::WALLPAPERS_DIR_MISSING.into())
        );
        std::fs::create_dir_all(to.join("brasa")).unwrap();
        // Una carpeta con ese nombre no se pisa. Sin la imagen también sirve.
        assert_eq!(add_example(&from, &to, "Brasa"), Ok("brasa-2".into()));
        std::fs::write(from.join(PREVIEW), b"imagen").unwrap();
        assert_eq!(add_example(&from, &to, "Ember"), Ok("ember".into()));
        let text = std::fs::read_to_string(to.join("ember/manifest.json")).unwrap();
        assert!(
            text.contains(PREVIEW) && text.contains(EXAMPLE_ID),
            "{text}"
        );
        assert_eq!(
            std::fs::read_dir(&to).unwrap().count(),
            3,
            "quedó algo temporal"
        );
    }
}
