//! Guiones para `org.kde.PlasmaShell.evaluateScript` y la lectura de su respuesta.
//! Puro: se prueba sin Plasma. Todo texto que entra va como literal JSON (válido en JS).

/// Tipo de fondo de Plasma por defecto, para devolver si no se sabe cuál había.
pub const PLASMA_DEFAULT: &str = "org.kde.image";

use std::collections::{BTreeMap, BTreeSet};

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

/// Los escritorios de Plasma: el que se ve en la pantalla de `output`, los de la actividad actual y
/// el tipo de fondo de cada uno (ver `desks::View`). Solo lee. Imprime `no_desktop` si esa pantalla
/// no tiene ninguno.
pub fn view(output: &str) -> String {
    format!(
        "var s = screenForConnector({out});
var d = s >= 0 ? desktopForScreen(s) : undefined;
if (!d) {{ print(\"no_desktop\"); }} else {{
  var here = [];
  try {{ here = desktopsForActivity(currentActivity()).map(d => d.id); }} catch (e) {{}}
  var kinds = {{}};
  desktops().forEach(d => {{ kinds[d.id] = d.wallpaperPlugin; }});
  print(JSON.stringify({{now: d.id, here: here, kinds: kinds}}));
}}",
        out = lit(output),
    )
}

/// Escribe esas claves, en orden (Plasma avisa al complemento de cada una), en los escritorios
/// `ids` donde está el nuestro. En `take` lo pone, haya lo que haya. Imprime `ok:`, o `none` si no
/// quedó nada escrito.
pub fn write(
    ids: &BTreeSet<i64>,
    take: Option<i64>,
    entries: &[(&str, &str)],
    plugin_id: &str,
) -> String {
    let writes: String = entries
        .iter()
        .map(|(k, v)| format!("\n  d.writeConfig({}, {});", lit(k), lit(v)))
        .collect();
    format!(
        "var ids = {ids:?}, take = {take};
var all = desktops().filter(d => d.id === take || (ids.includes(d.id) && d.wallpaperPlugin == {id}));
all.forEach(d => {{
  if (d.id === take) {{ d.wallpaperPlugin = {id}; }}
  d.currentConfigGroup = [\"Wallpaper\", {id}, \"General\"];{writes}
}});
print(all.length ? \"ok:\" : \"none\");",
        ids = ids.iter().collect::<Vec<_>>(),
        take = take.map_or("null".to_string(), |t| t.to_string()),
        id = lit(plugin_id),
    )
}

/// Configuración para mostrar un cuadro fijo (PNG ya encuadrado por el daemon).
/// La imagen primero: el video se quita cuando la imagen ya está. `asks`: ver `asks`.
pub fn image_entries(url: &str, asks: [(&'static str, String); 2]) -> Vec<(&'static str, String)> {
    let [rules, notify] = asks;
    vec![
        rules,
        notify,
        ("Image", url.to_string()),
        ("Video", String::new()),
    ]
}

/// Qué se le pide avisar al complemento por D-Bus (ver `Rules` y `Notify` en `main.qml`). Vacío: nada.
pub fn asks(rules: &str, notify: &str) -> [(&'static str, String); 2] {
    [("Rules", rules.to_string()), ("Notify", notify.to_string())]
}

/// Configuración para reproducir un video. El modo, la pausa, la velocidad y el brillo
/// antes que el video, para que arranque ya así; la imagen anterior la suelta el complemento
/// cuando el video se ve. `pause_when`: ver `pause_when`. `asks`: ver `asks`.
pub fn video_entries(
    url: &str,
    mode: &str,
    paused: bool,
    pause_when: &str,
    asks: [(&'static str, String); 2],
    playback: &PlaybackSettings,
) -> Vec<(&'static str, String)> {
    let mut v = vec![
        ("Mode", mode.to_string()),
        ("Paused", paused_value(paused)),
        ("PauseWhen", pause_when.to_string()),
    ];
    v.extend(asks);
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

/// Devuelve a cada escritorio su tipo de fondo, donde todavía está el nuestro.
pub fn restore(kinds: &BTreeMap<i64, String>, plugin_id: &str) -> String {
    format!(
        "var kinds = {kinds};
desktops().filter(d => d.wallpaperPlugin == {id} && kinds[d.id]).forEach(d => {{ d.wallpaperPlugin = kinds[d.id]; }});
print(\"ok:\");",
        kinds = serde_json::json!(kinds),
        id = lit(plugin_id),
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
    window_reason(reply.trim().strip_prefix("covered:")?)
}

/// El motivo de una pausa que decide el complemento.
pub fn window_reason(value: &str) -> Option<PauseReason> {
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
        let v = view("DP-1\"); evil(); (\"");
        assert!(v.contains(r#"screenForConnector("DP-1\"); evil(); (\"")"#));
        assert!(!v.contains("wallpaperPlugin ="), "solo lee");
        let s = write(
            &[3, 8].into(),
            Some(8),
            &[("Image", "file:///x.png"), ("Video", "\");x(\"")],
            "net.x.Y",
        );
        assert!(s.contains("var ids = [3, 8], take = 8;"));
        assert!(s.contains(r#"d.wallpaperPlugin = "net.x.Y";"#));
        assert!(s.contains(r#"d.writeConfig("Video", "\");x(\"");"#));
        // En orden.
        assert!(s.find("\"Image\"").unwrap() < s.find("\"Video\"").unwrap());
        assert!(write(&[].into(), None, &[], "x").contains("var ids = [], take = null;"));
        let c = restore(&[(3, PLASMA_DEFAULT.to_string())].into(), "net.x.Y");
        assert!(c.contains(r#"var kinds = {"3":"org.kde.image"};"#));
        assert!(probe("Mirai Shin").contains(r#"knownWallpaperPlugins()["Mirai Shin"]"#));
    }

    #[test]
    fn claves_de_imagen_y_video() {
        assert_eq!(
            image_entries("file:///a.png", asks("7", "9")),
            vec![
                ("Rules", "7".into()),
                ("Notify", "9".into()),
                ("Image", "file:///a.png".into()),
                ("Video", String::new())
            ]
        );
        let normal = PlaybackSettings::default();
        let none = || asks("", "");
        let v = video_entries(
            "file:///v.mp4",
            "fit",
            false,
            "fullscreen",
            asks("", "9"),
            &normal,
        );
        assert_eq!(v[0], ("Mode", "fit".into()));
        assert_eq!(v[1], ("Paused", String::new()));
        assert_eq!(v[2], ("PauseWhen", "fullscreen".into()));
        assert_eq!(v[3], ("Rules", String::new()));
        assert_eq!(v[4], ("Notify", "9".into()));
        assert_eq!(v[5], ("Speed", "1".into()));
        assert_eq!(v[6], ("Brightness", "0".into()));
        assert_eq!(v[7], ("Video", "file:///v.mp4".into()));
        assert_eq!(v[8], ("Image", String::new()));
        assert_eq!(
            video_entries("file:///v.mp4", "fill", true, "", none(), &normal)[1],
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
