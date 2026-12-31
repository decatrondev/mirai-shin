//! Guiones para `org.kde.PlasmaShell.evaluateScript` y la lectura de su respuesta.
//! Puro: se prueba sin Plasma. Todo texto que entra va como literal JSON (válido en JS).

/// Tipo de fondo de Plasma por defecto, para devolver si no se sabe cuál había.
pub const PLASMA_DEFAULT: &str = "org.kde.image";

use miraishin_core::pause::{PauseReason, PauseSettings};
use miraishin_core::playback::{self, PlaybackSettings};

fn lit(s: &str) -> String {
    serde_json::to_string(s).unwrap_or_else(|_| "\"\"".into())
}

/// Comprueba que Plasma responde y si ya ve el complemento.
pub fn probe(plugin_name: &str) -> String {
    format!(
        "print(knownWallpaperPlugins()[{}] !== undefined ? \"known\" : \"unknown\");",
        lit(plugin_name)
    )
}

/// Pone nuestro complemento en la pantalla del monitor `output` y escribe su configuración
/// en el orden dado (Plasma avisa al complemento de cada clave). Imprime `ok:<tipo anterior>`.
///
/// Sin `take`, solo donde ya está el nuestro (en otra actividad de KDE puede haber otro fondo), y
/// si no está en ninguna, no toca nada e imprime `other`.
pub fn show(output: &str, entries: &[(&str, &str)], plugin_id: &str, take: bool) -> String {
    let writes: String = entries
        .iter()
        .map(|(k, v)| format!("\n  d.writeConfig({}, {});", lit(k), lit(v)))
        .collect();
    format!(
        "var s = screenForConnector({out});
var now = s >= 0 ? desktopForScreen(s) : undefined;
var all = !now ? [] : {take} ? [now] : desktops().filter(d => d.screen == s && d.wallpaperPlugin == {id});
if (!now) {{ print(\"no_desktop\"); }} else if (!all.length) {{ print(\"other\"); }} else {{
  var prev = all[0].wallpaperPlugin;
  all.forEach(d => {{
  d.wallpaperPlugin = {id};
  d.currentConfigGroup = [\"Wallpaper\", {id}, \"General\"];{writes}
  }});
  print(\"ok:\" + prev);
}}",
        out = lit(output),
        id = lit(plugin_id),
    )
}

/// Configuración para mostrar un cuadro fijo (PNG ya encuadrado por el daemon).
/// La imagen primero: el video se quita cuando la imagen ya está. `rules`: ver `Rules` en
/// `main.qml`.
pub fn image_entries(url: &str, rules: &str) -> Vec<(&'static str, String)> {
    vec![
        ("Rules", rules.to_string()),
        ("Image", url.to_string()),
        ("Video", String::new()),
    ]
}

/// Configuración para reproducir un video. El modo, la pausa, la velocidad y el brillo
/// antes que el video, para que arranque ya así; la imagen anterior la suelta el complemento
/// cuando el video se ve. `pause_when`: ver `pause_when`.
pub fn video_entries(
    url: &str,
    mode: &str,
    paused: bool,
    pause_when: &str,
    rules: &str,
    playback: &PlaybackSettings,
) -> Vec<(&'static str, String)> {
    let mut v = vec![
        ("Mode", mode.to_string()),
        ("Paused", paused_value(paused)),
        ("PauseWhen", pause_when.to_string()),
        ("Rules", rules.to_string()),
    ];
    v.extend(playback_entries(playback));
    v.push(("Video", url.to_string()));
    v.push(("Image", String::new()));
    v
}

/// Claves `Speed` (velocidad del reproductor, `1` = normal) y `Brightness` (de −1 a 1,
/// `0` = normal) de la fase 3.5. El límite de cuadros no va: en KDE lo hace una copia.
pub fn playback_entries(p: &PlaybackSettings) -> Vec<(&'static str, String)> {
    vec![
        ("Speed", p.speed_text()),
        ("Brightness", playback::plasma_brightness(p.brightness)),
    ]
}

/// Valor de la clave `PauseWhen` (fase 3.3): con qué ventanas encima pausa solo el
/// complemento.
pub fn pause_when(s: &PauseSettings) -> String {
    [
        (s.on_fullscreen, PauseReason::Fullscreen),
        (s.on_maximized, PauseReason::Maximized),
        (s.on_covering, PauseReason::Covering),
        (s.on_active_window, PauseReason::ActiveWindow),
    ]
    .into_iter()
    .filter(|(on, _)| *on)
    .map(|(_, reason)| reason.as_str())
    .collect::<Vec<_>>()
    .join(" ")
}

/// La versión de Plasma.
pub const VERSION: &str = "print(applicationVersion);";

/// Valor de la clave `Paused` (fase 3).
pub fn paused_value(paused: bool) -> String {
    if paused { "true" } else { "" }.to_string()
}

/// Escribe claves en la configuración de nuestro complemento en la pantalla de `output`, sin
/// cambiar el tipo de fondo. Imprime `ok:` o `none` si ahí no está el nuestro.
pub fn write(output: &str, entries: &[(&str, &str)], plugin_id: &str) -> String {
    let writes: String = entries
        .iter()
        .map(|(k, v)| format!("\n  d.writeConfig({}, {});", lit(k), lit(v)))
        .collect();
    format!(
        "var s = screenForConnector({out});
var d = s >= 0 ? desktopForScreen(s) : undefined;
if (!d || d.wallpaperPlugin != {id}) {{ print(\"none\"); }} else {{
  d.currentConfigGroup = [\"Wallpaper\", {id}, \"General\"];{writes}
  print(\"ok:\");
}}",
        out = lit(output),
        id = lit(plugin_id),
    )
}

/// ¿Está el nuestro en la pantalla de `output`? Cuenta en cualquier actividad de KDE: pasar a otra
/// no es cambiar el fondo. Imprime `ours`, `other:<tipo que hay>` o `no_desktop`.
pub fn whose(output: &str, plugin_id: &str) -> String {
    format!(
        "var s = screenForConnector({out});
var d = s >= 0 ? desktopForScreen(s) : undefined;
if (!d) {{ print(\"no_desktop\"); }}
else if (desktops().some(d => d.screen == s && d.wallpaperPlugin == {id})) {{ print(\"ours\"); }}
else {{ print(\"other:\" + d.wallpaperPlugin); }}",
        out = lit(output),
        id = lit(plugin_id),
    )
}

/// De la respuesta de `whose`: `Ok` si es el nuestro, `Err` con el tipo que hay si es otro.
/// `None` si no se sabe.
pub fn parse_whose(reply: &str) -> Option<Result<(), String>> {
    match reply.trim() {
        "ours" => Some(Ok(())),
        r => Some(Err(r
            .strip_prefix("other:")
            .filter(|p| !p.is_empty())?
            .to_string())),
    }
}

/// Devuelve el tipo de fondo anterior en la pantalla de `output`, si tiene el nuestro.
pub fn clear(output: &str, restore: &str, plugin_id: &str) -> String {
    format!(
        "var s = screenForConnector({out});
var d = s >= 0 ? desktopForScreen(s) : undefined;
if (!d) {{ print(\"no_desktop\"); }} else {{
  if (d.wallpaperPlugin == {id}) {{ d.wallpaperPlugin = {restore}; }}
  print(\"ok:\");
}}",
        out = lit(output),
        id = lit(plugin_id),
        restore = lit(restore),
    )
}

/// Lee el estado que el complemento dejó en su configuración para el monitor `output`
/// (`Status`, ver `main.qml`). Imprime `status:<valor>` o `none` si ahí no está el nuestro.
pub fn read_status(output: &str, plugin_id: &str) -> String {
    format!(
        "var s = screenForConnector({out});
var d = s >= 0 ? desktopForScreen(s) : undefined;
if (!d || d.wallpaperPlugin != {id}) {{ print(\"none\"); }} else {{
  d.currentConfigGroup = [\"Wallpaper\", {id}, \"General\"];
  print(\"status:\" + d.readConfig(\"Status\"));
}}",
        out = lit(output),
        id = lit(plugin_id),
    )
}

/// Lee por qué ventana pausó solo el complemento en `output` (`Covered`, fase 3.3). Imprime
/// `covered:<valor>` o `none`.
pub fn read_covered(output: &str, plugin_id: &str) -> String {
    format!(
        "var s = screenForConnector({out});
var d = s >= 0 ? desktopForScreen(s) : undefined;
if (!d || d.wallpaperPlugin != {id}) {{ print(\"none\"); }} else {{
  d.currentConfigGroup = [\"Wallpaper\", {id}, \"General\"];
  print(\"covered:\" + d.readConfig(\"Covered\"));
}}",
        out = lit(output),
        id = lit(plugin_id),
    )
}

/// De la respuesta de `read_covered`, el motivo.
pub fn parse_covered(reply: &str) -> Option<PauseReason> {
    let value = reply.trim().strip_prefix("covered:")?;
    [
        PauseReason::Fullscreen,
        PauseReason::Maximized,
        PauseReason::Covering,
        PauseReason::ActiveWindow,
    ]
    .into_iter()
    .find(|r| r.as_str() == value)
}

/// De la respuesta de `read_status`, el código del problema si el complemento informó uno
/// (`video_…`). `loading`, `playing`, vacío o algo raro → `None`. Solo deja pasar letras
/// minúsculas y `_`: el código termina en un texto de `ctl`.
pub fn parse_status(reply: &str) -> Option<String> {
    let value = reply.trim().strip_prefix("status:")?;
    let ok = value.starts_with("video_")
        && value.len() <= 40
        && value.bytes().all(|b| b.is_ascii_lowercase() || b == b'_');
    ok.then(|| value.to_string())
}

/// Lee la respuesta de `show`/`clear`: `Ok(tipo anterior)` o el código del problema.
pub fn parse(reply: &str) -> Result<String, String> {
    let reply = reply.trim();
    if let Some(prev) = reply.strip_prefix("ok:") {
        return Ok(prev.to_string());
    }
    if reply == "no_desktop" {
        return Err("kde_no_desktop".into());
    }
    Err("kde_script_failed".into())
}

/// `file://` de una ruta absoluta, con los caracteres raros escapados.
pub fn file_url(path: &std::path::Path) -> String {
    let mut out = String::from("file://");
    for b in path.to_string_lossy().bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'/' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char)
            }
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn el_texto_entra_escapado() {
        let s = show(
            "DP-1\"); evil(); (\"",
            &[("Image", "file:///x.png"), ("Video", "\");x(\"")],
            "net.x.Y",
            true,
        );
        assert!(s.contains(r#"screenForConnector("DP-1\"); evil(); (\"")"#));
        assert!(s.contains(r#"d.wallpaperPlugin = "net.x.Y";"#));
        assert!(s.contains(r#"d.writeConfig("Image", "file:///x.png");"#));
        assert!(s.contains(r#"d.writeConfig("Video", "\");x(\"");"#));
        // En orden.
        assert!(s.find("\"Image\"").unwrap() < s.find("\"Video\"").unwrap());
        let c = clear("Virtual-1", PLASMA_DEFAULT, "net.x.Y");
        assert!(c.contains(
            r#"if (d.wallpaperPlugin == "net.x.Y") { d.wallpaperPlugin = "org.kde.image"; }"#
        ));
        assert!(probe("Mirai Shin").contains(r#"knownWallpaperPlugins()["Mirai Shin"]"#));
    }

    #[test]
    fn claves_de_imagen_y_video() {
        assert_eq!(
            image_entries("file:///a.png", "7"),
            vec![
                ("Rules", "7".into()),
                ("Image", "file:///a.png".into()),
                ("Video", String::new())
            ]
        );
        let normal = PlaybackSettings::default();
        let v = video_entries("file:///v.mp4", "fit", false, "fullscreen", "", &normal);
        assert_eq!(v[0], ("Mode", "fit".into()));
        assert_eq!(v[1], ("Paused", String::new()));
        assert_eq!(v[2], ("PauseWhen", "fullscreen".into()));
        assert_eq!(v[3], ("Rules", String::new()));
        assert_eq!(v[4], ("Speed", "1".into()));
        assert_eq!(v[5], ("Brightness", "0".into()));
        assert_eq!(v[6], ("Video", "file:///v.mp4".into()));
        assert_eq!(v[7], ("Image", String::new()));
        assert_eq!(
            video_entries("file:///v.mp4", "fill", true, "", "", &normal)[1],
            ("Paused", "true".into())
        );
        let other = PlaybackSettings {
            speed: 1.5,
            brightness: -40,
            fps_limit: 30,
        };
        assert_eq!(
            playback_entries(&other),
            vec![("Speed", "1.5".into()), ("Brightness", "-0.4".into())]
        );
        let mut s = PauseSettings::default();
        assert_eq!(pause_when(&s), "fullscreen maximized");
        s.on_covering = true;
        s.on_active_window = true;
        s.on_fullscreen = false;
        assert_eq!(pause_when(&s), "maximized covering active_window");
        s.on_maximized = false;
        s.on_covering = false;
        s.on_active_window = false;
        assert_eq!(pause_when(&s), "");
        let w = write("DP-1", &[("Paused", "true")], "net.x.Y");
        assert!(w.contains(r#"d.wallpaperPlugin != "net.x.Y""#));
        assert!(w.contains(r#"d.writeConfig("Paused", "true");"#));
        assert!(!w.contains("d.wallpaperPlugin ="));
    }

    #[test]
    fn de_quien_es_el_fondo() {
        // Sin permiso para tomar la pantalla, solo se escribe donde ya está el nuestro.
        let s = show("DP-1", &[], "net.x.Y", false);
        assert!(s.contains(r#"false ? [now] : desktops().filter("#));
        assert!(s.contains(r#"d.wallpaperPlugin == "net.x.Y")"#));
        let w = whose("DP-1", "net.x.Y");
        assert!(w.contains(r#"screenForConnector("DP-1")"#));
        assert!(!w.contains("d.wallpaperPlugin = "), "solo lee");
        assert_eq!(parse_whose("ours\n"), Some(Ok(())));
        assert_eq!(
            parse_whose("other:org.kde.color"),
            Some(Err("org.kde.color".into()))
        );
        for unknown in ["no_desktop", "", "other:", "TypeError: x"] {
            assert_eq!(parse_whose(unknown), None, "{unknown}");
        }
    }

    #[test]
    fn respuestas() {
        assert_eq!(parse("ok:org.kde.image\n"), Ok("org.kde.image".into()));
        assert_eq!(parse("ok:"), Ok(String::new()));
        assert_eq!(parse("no_desktop"), Err("kde_no_desktop".into()));
        assert_eq!(parse("TypeError: x"), Err("kde_script_failed".into()));
    }

    #[test]
    fn estado_del_complemento() {
        let js = read_status("DP-1", "net.x.Y");
        assert!(js.contains(r#"screenForConnector("DP-1")"#));
        assert!(js.contains(r#"d.wallpaperPlugin != "net.x.Y""#));
        assert!(js.contains(r#"d.readConfig("Status")"#));
        assert_eq!(
            parse_status("status:video_no_decoder\n"),
            Some("video_no_decoder".into())
        );
        assert_eq!(
            parse_status("status:video_too_slow"),
            Some("video_too_slow".into())
        );
        for nada in [
            "status:playing",
            "status:loading",
            "status:",
            "status:undefined",
            "none",
            "",
            "status:video_x; rm",
            "status:video_ÑO",
            "TypeError: x",
        ] {
            assert_eq!(parse_status(nada), None, "{nada}");
        }
    }

    #[test]
    fn ventana_encima() {
        let js = read_covered("DP-1", "net.x.Y");
        assert!(js.contains(r#"d.readConfig("Covered")"#));
        for reason in [
            PauseReason::Fullscreen,
            PauseReason::Maximized,
            PauseReason::Covering,
            PauseReason::ActiveWindow,
        ] {
            let reply = format!("covered:{}\n", reason.as_str());
            assert_eq!(parse_covered(&reply), Some(reason));
        }
        for nada in [
            "covered:",
            "covered:battery",
            "none",
            "covered:x",
            "",
            "TypeError",
        ] {
            assert_eq!(parse_covered(nada), None, "{nada}");
        }
    }

    #[test]
    fn url_de_archivo() {
        let p = std::path::Path::new("/home/ana maría/.var/app/x/a-1.png");
        assert_eq!(
            file_url(p),
            "file:///home/ana%20mar%C3%ADa/.var/app/x/a-1.png"
        );
    }
}
