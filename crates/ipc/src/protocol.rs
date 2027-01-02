//! Mensajes del protocolo v1.

use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const PROTOCOL_VERSION: u32 = 1;

/// Largo máximo de una línea; una más larga corta la conexión.
pub const MAX_LINE: usize = 1 << 20;

pub mod methods {
    pub const HELLO: &str = "hello";
    pub const PING: &str = "ping";
    pub const STATUS: &str = "status";
    pub const LIBRARY_LIST: &str = "library.list";
    pub const LIBRARY_RESCAN: &str = "library.rescan";
    /// Copia archivos, o los de una carpeta, a la biblioteca (fases 4.2 y 4.13). Responde
    /// enseguida; el avance va por `import_changed`.
    pub const LIBRARY_IMPORT: &str = "library.import";
    /// Mira qué es lo que se quiere importar, sin copiar nada: separa los archivos de las
    /// carpetas y cuenta lo que hay en la primera (fase 4.13).
    pub const LIBRARY_LOOK: &str = "library.look";
    /// Las importaciones que esperan o se están copiando (fase 4.13).
    pub const LIBRARY_IMPORTS: &str = "library.imports";
    /// Corta las importaciones en marcha. Lo ya copiado se queda (fase 4.13).
    pub const LIBRARY_CANCEL: &str = "library.cancel";
    /// Cambia si un fondo es favorito, o sus etiquetas (fase 4.13).
    pub const LIBRARY_MARK: &str = "library.mark";
    /// Borra un fondo de la biblioteca, con su carpeta (fase 4.2).
    pub const LIBRARY_REMOVE: &str = "library.remove";
    /// La miniatura de un fondo (fase 4.2). Si todavía no está, se prepara y avisa
    /// `thumbnail_ready`.
    pub const LIBRARY_THUMBNAIL: &str = "library.thumbnail";
    pub const SHUTDOWN: &str = "shutdown";
    pub const OUTPUTS_LIST: &str = "outputs.list";
    pub const WALLPAPER_SET: &str = "wallpaper.set";
    pub const WALLPAPER_CLEAR: &str = "wallpaper.clear";
    /// Cambia cómo se acomoda el fondo elegido, sin tocar el fondo ni la lista (fase 4.5).
    pub const WALLPAPER_MODE: &str = "wallpaper.mode";
    /// Vuelve a poner lo que mostraba un monitor (o todos) antes de que pusieran otro fondo desde
    /// el escritorio.
    pub const WALLPAPER_RESTORE: &str = "wallpaper.restore";
    /// Pausa a mano el video (fase 3): de todos los monitores o de uno.
    pub const PLAYBACK_PAUSE: &str = "playback.pause";
    pub const PLAYBACK_RESUME: &str = "playback.resume";
    /// Velocidad, brillo y límite de cuadros (fase 3.5), para todos los monitores. Se guarda
    /// en los ajustes.
    pub const PLAYBACK_SET: &str = "playback.set";
    /// Cuándo se pausa el video solo (fase 4.3), para todos los monitores. Se guarda en los
    /// ajustes.
    pub const PAUSE_SET: &str = "pause.set";
    /// Las apps abiertas, para elegir una en una regla (fase 4.11). Se leen al pedirlas y no se
    /// guardan.
    pub const APPS_LIST: &str = "apps.list";
    /// Idioma, copia de ahorro y nivel del registro (fase 4.6). Se guarda en los ajustes.
    pub const SETTINGS_SET: &str = "settings.set";
    /// Usa otra carpeta de fondos (fase 4.6). No mueve ni borra nada de la anterior.
    pub const FOLDER_SET: &str = "folder.set";
    /// Que el daemon arranque solo al iniciar sesión (fase 4.6), o que deje de hacerlo.
    pub const AUTOSTART_SET: &str = "autostart.set";
    /// Qué tiene este equipo para los videos, para la bienvenida (fase 4.15). Se mira al pedirlo.
    pub const SYSTEM_LOOK: &str = "system.look";
    /// Copia el fondo de ejemplo a la biblioteca (fase 4.15). No lo pone en ningún monitor.
    pub const LIBRARY_EXAMPLE: &str = "library.example";
    /// Abre la carpeta de los registros en el administrador de archivos (fase 4.6).
    pub const LOGS_OPEN: &str = "logs.open";
    /// Las listas de fondos que cambian solas (fase 4.4), y dónde se usa cada una.
    pub const PLAYLISTS_LIST: &str = "playlists.list";
    pub const PLAYLISTS_CREATE: &str = "playlists.create";
    /// Cambia el nombre, los fondos y su orden, cada cuánto cambia, o si va al azar.
    pub const PLAYLISTS_UPDATE: &str = "playlists.update";
    /// Suma un fondo al final. Si ya está, no cambia nada.
    pub const PLAYLISTS_ADD: &str = "playlists.add";
    /// Borra la lista (los fondos no). Donde se usaba queda el fondo que se veía.
    pub const PLAYLISTS_DELETE: &str = "playlists.delete";
    /// Usa una lista en un monitor o en todos.
    pub const PLAYLISTS_PLAY: &str = "playlists.play";
    /// Deja de cambiar el fondo de un monitor o de todos; queda el que se ve.
    pub const PLAYLISTS_STOP: &str = "playlists.stop";
    /// Pasa al fondo siguiente donde haya una lista en uso, sin esperar su turno (fase 4.10).
    pub const PLAYLISTS_NEXT: &str = "playlists.next";
    /// Lo manda el icono de la bandeja que abrió el daemon (fase 4.10): si se ve o no.
    pub const TRAY_REPORT: &str = "tray.report";
    /// Le pide a la ventana abierta que pase al frente (fase 4.10). Lo contesta la app, no el
    /// daemon.
    pub const WINDOW_SHOW: &str = "window.show";
    /// Empieza o deja de medir el consumo (fase 4.7), con avisos `stats`. Vale para esta
    /// conexión: al cortarse, se deja de medir.
    pub const STATS_WATCH: &str = "stats.watch";
}

pub mod events {
    pub const LIBRARY_CHANGED: &str = "library_changed";
    /// Cambiaron los favoritos o las etiquetas, pero no los fondos (fase 4.13).
    pub const MARKS_CHANGED: &str = "marks_changed";
    /// Se conectó, desconectó o cambió un monitor, o cambió lo que muestra.
    pub const OUTPUTS_CHANGED: &str = "outputs_changed";
    /// Avance o final de una importación (`ImportStatus`).
    pub const IMPORT_CHANGED: &str = "import_changed";
    /// Ya se puede pedir la miniatura de ese fondo (`FolderParams`), o se sabe por qué no.
    pub const THUMBNAIL_READY: &str = "thumbnail_ready";
    /// Cambió algún ajuste (reproducción, pausas, idioma, carpeta, autoarranque…): están en
    /// `status`.
    pub const SETTINGS_CHANGED: &str = "settings_changed";
    /// Cambió una lista, dónde se usa, o le tocó el turno a otro fondo.
    pub const PLAYLISTS_CHANGED: &str = "playlists_changed";
    /// El consumo de este rato (`StatsInfo`). Solo mientras alguien lo pidió con `stats.watch`.
    pub const STATS: &str = "stats";
    /// El daemon se apaga (fase 4.10). Sin este aviso, la conexión se cortó por otra cosa.
    pub const STOPPING: &str = "stopping";
}

/// Códigos de error. Nunca se manda el mensaje interno, solo el código.
pub mod codes {
    pub const UNKNOWN_METHOD: &str = "unknown_method";
    pub const INVALID_REQUEST: &str = "invalid_request";
    pub const INVALID_PARAMS: &str = "invalid_params";
    pub const LINE_TOO_LONG: &str = "line_too_long";
    pub const INTERNAL: &str = "internal";
    pub const WALLPAPERS_DIR_MISSING: &str = "wallpapers_dir_missing";
    /// No hay un fondo con esa carpeta en la biblioteca.
    pub const WALLPAPER_NOT_FOUND: &str = "wallpaper_not_found";
    /// El fondo tiene problemas (ver `library.list`).
    pub const WALLPAPER_INVALID: &str = "wallpaper_invalid";
    /// Ese tipo de fondo todavía no se puede mostrar (video llega en la fase 2).
    pub const WALLPAPER_KIND_UNSUPPORTED: &str = "wallpaper_kind_unsupported";
    pub const UNKNOWN_OUTPUT: &str = "unknown_output";
    pub const INVALID_MODE: &str = "invalid_mode";
    /// Un valor fuera de su rango (velocidad, brillo o límite de cuadros).
    pub const OUT_OF_RANGE: &str = "out_of_range";
    /// Al importar: el archivo no existe o no se puede leer.
    pub const IMPORT_NOT_FOUND: &str = "import_not_found";
    /// Al importar: es una carpeta, no un archivo.
    pub const IMPORT_IS_FOLDER: &str = "import_is_folder";
    /// Al importar: no es uno de los formatos de imagen o video que se usan como fondo.
    pub const IMPORT_UNSUPPORTED: &str = "import_unsupported";
    /// Al importar una carpeta: es la de los fondos, o está dentro.
    pub const IMPORT_OWN_FOLDER: &str = "import_own_folder";
    /// Al importar una carpeta: tiene más archivos de los que se importan por vez.
    pub const IMPORT_TOO_MANY: &str = "import_too_many";
    /// El archivo del fondo de ejemplo no está junto al daemon.
    pub const EXAMPLE_MISSING: &str = "example_missing";
    /// Al importar una carpeta: no entra en el disco.
    pub const NO_SPACE: &str = "no_space";
    /// Al quitar: la carpeta no tiene `manifest.json`, así que puede no ser un fondo sino
    /// archivos de la persona. No se borra.
    pub const REMOVE_NOT_A_WALLPAPER: &str = "remove_not_a_wallpaper";
    /// Al quitar: el sistema no dejó borrar la carpeta (otro programa la está usando).
    pub const REMOVE_FAILED: &str = "remove_failed";
    /// Al elegir la carpeta de fondos: no existe, o es un archivo.
    pub const FOLDER_NOT_FOUND: &str = "folder_not_found";
    /// Al elegir la carpeta de fondos: el sistema no deja leerla.
    pub const FOLDER_UNREADABLE: &str = "folder_unreadable";
    /// Al elegir la carpeta de fondos: se está importando un archivo a la de ahora.
    pub const FOLDER_BUSY: &str = "folder_busy";
    /// Autoarranque: el sistema no dejó guardarlo.
    pub const AUTOSTART_FAILED: &str = "autostart_failed";
    /// Windows no deja cambiar los programas de inicio de esta persona.
    pub const AUTOSTART_BLOCKED: &str = "autostart_blocked";
    /// Autoarranque: la ruta del daemon tiene algo que el sistema no acepta, o es muy larga.
    pub const AUTOSTART_BAD_PATH: &str = "autostart_bad_path";
    /// Autoarranque: el escritorio dijo que no (Flatpak).
    pub const AUTOSTART_DENIED: &str = "autostart_denied";
    /// Autoarranque: este sistema no tiene cómo hacerlo.
    pub const AUTOSTART_UNAVAILABLE: &str = "autostart_unavailable";
    /// Autoarranque: queda puesto, pero este escritorio puede no hacerle caso (Sway, Hyprland).
    pub const AUTOSTART_BY_HAND: &str = "autostart_by_hand";
    /// Consumo: el video lo dibuja el escritorio y el Flatpak no puede ver sus programas.
    pub const USAGE_SANDBOX: &str = "usage_sandbox";
    /// Consumo: no se encontró el programa del escritorio, o el sistema no deja leerlo.
    pub const USAGE_NOT_FOUND: &str = "usage_not_found";
    /// No se pudo abrir la carpeta.
    pub const OPEN_FAILED: &str = "open_failed";
    /// No hay una lista con ese número.
    pub const PLAYLIST_NOT_FOUND: &str = "playlist_not_found";
    /// Al usar una lista: no tiene ningún fondo que se pueda mostrar.
    pub const PLAYLIST_EMPTY: &str = "playlist_empty";
    /// Al pasar al siguiente: ningún monitor usa una lista.
    pub const PLAYLIST_NOT_IN_USE: &str = "playlist_not_in_use";
    /// Al pasar al siguiente: las listas en uso no tienen otro fondo que mostrar.
    pub const PLAYLIST_NO_OTHER: &str = "playlist_no_other";
    /// Icono de la bandeja: su programa no está junto al daemon.
    pub const TRAY_MISSING: &str = "tray_missing";
    /// Icono de la bandeja: su programa no abrió o se cerró solo.
    pub const TRAY_FAILED: &str = "tray_failed";
    /// Icono de la bandeja: este escritorio no tiene dónde mostrarlo (falta la bandeja).
    pub const TRAY_NO_HOST: &str = "tray_no_host";
    /// Reglas por app: este escritorio no informa qué ventanas hay.
    pub const RULES_NO_WINDOW_LIST: &str = "rules_no_window_list";
    /// Reglas por app: hace falta Plasma 6.2 o más nuevo.
    pub const RULES_OLD_PLASMA: &str = "rules_old_plasma";
    /// Reglas por app: otro programa ya usa nuestro nombre en D-Bus, o el sistema no lo dio (KDE).
    pub const RULES_DBUS_NAME: &str = "rules_dbus_name";
    /// Apps abiertas: en KDE solo se saben con un fondo nuestro puesto.
    pub const APPS_NEED_WALLPAPER: &str = "apps_need_wallpaper";
    /// Apps abiertas: el escritorio no contestó (en KDE, el complemento viejo sigue cargado).
    pub const APPS_NO_ANSWER: &str = "apps_no_answer";
    /// El nombre de la lista está vacío o es demasiado largo.
    pub const PLAYLIST_BAD_NAME: &str = "playlist_bad_name";
    /// Demasiadas listas, o demasiados fondos en una.
    pub const PLAYLIST_LIMIT: &str = "playlist_limit";
    /// Dos franjas de la lista empiezan a la misma hora.
    pub const PLAYLIST_SAME_HOUR: &str = "playlist_same_hour";
    /// Tiene que haber de 1 a 24 franjas.
    pub const PLAYLIST_SLOTS: &str = "playlist_slots";
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Request {
    pub v: u32,
    pub id: u64,
    pub method: String,
    #[serde(default)]
    pub params: Value,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RpcError {
    pub code: String,
}

impl RpcError {
    pub fn new(code: &str) -> Self {
        Self {
            code: code.to_string(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Response {
    pub v: u32,
    /// `None` cuando el pedido era tan malo que no se pudo leer su id.
    pub id: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<RpcError>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Event {
    pub v: u32,
    pub event: String,
    #[serde(default)]
    pub data: Value,
}

impl Event {
    pub fn new(event: &str, data: Value) -> Self {
        Self {
            v: PROTOCOL_VERSION,
            event: event.to_string(),
            data,
        }
    }
}

// ---- parámetros y resultados de cada método (todo opcional tiene valor por defecto)

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct StatsWatchParams {
    pub on: bool,
}

/// El consumo de un programa. Lo que no se pudo leer es `None`, nunca cero.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Default)]
pub struct UsageInfo {
    /// Porcentaje de todo el procesador, de 0 a 100.
    #[serde(default)]
    pub cpu: Option<f64>,
    /// Porcentaje del motor más ocupado de la tarjeta gráfica, de 0 a 100.
    #[serde(default)]
    pub gpu: Option<f64>,
    /// Bytes.
    #[serde(default)]
    pub memory: Option<u64>,
}

/// Consumo de Mirai Shin (fase 4.7).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct StatsInfo {
    /// El daemon y los programas que abre para trabajar.
    #[serde(default)]
    pub service: UsageInfo,
    /// Donde el video lo dibuja el escritorio (KDE), lo que gasta su programa. Incluye el
    /// escritorio entero.
    #[serde(default)]
    pub desktop: Option<DesktopUsage>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct DesktopUsage {
    #[serde(default)]
    pub usage: UsageInfo,
    /// Código de por qué no se puede leer nada.
    #[serde(default)]
    pub problem: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct HelloParams {
    #[serde(default)]
    pub protocol: u32,
    #[serde(default)]
    pub client: String,
    #[serde(default)]
    pub methods: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct HelloResult {
    pub protocol: u32,
    #[serde(default)]
    pub daemon_version: String,
    #[serde(default)]
    pub methods: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct StatusResult {
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub protocol: u32,
    #[serde(default)]
    pub uptime_secs: u64,
    /// Ruta sin la carpeta personal (`~/…`).
    #[serde(default)]
    pub wallpapers_dir: String,
    #[serde(default)]
    pub wallpapers_dir_exists: bool,
    #[serde(default)]
    pub valid: u64,
    #[serde(default)]
    pub invalid: u64,
    #[serde(default)]
    pub license: String,
    /// Cómo se pone el fondo (`layer_shell`, …) o el código de por qué no se puede.
    #[serde(default)]
    pub surface: String,
    #[serde(default)]
    pub surface_available: bool,
    /// Escritorio detectado (`XDG_CURRENT_DESKTOP`, por ejemplo `KDE`), vacío si no hay.
    #[serde(default)]
    pub desktop: String,
    /// Tipo de sesión (`wayland`, `x11`), vacío si no se sabe.
    #[serde(default)]
    pub session: String,
    /// Energía del equipo (fase 3.2): `ac`, `battery` o `unavailable` (sin UPower o sin
    /// permiso). Vacío con un daemon anterior.
    #[serde(default)]
    pub power: String,
    /// Bloqueo de la sesión (fase 3.4): `locked`, `unlocked` o `unavailable` (sin logind o
    /// sin permiso). Vacío con un daemon anterior.
    #[serde(default)]
    pub lock: String,
    /// Velocidad, brillo y límite de cuadros (fase 3.5). `None` con un daemon anterior.
    #[serde(default)]
    pub playback: Option<PlaybackInfo>,
    /// Cuándo se pausa el video solo (fase 4.3). `None` con un daemon anterior.
    #[serde(default)]
    pub pause: Option<PauseInfo>,
    /// Los demás ajustes (fase 4.6). `None` con un daemon anterior.
    #[serde(default)]
    pub settings: Option<SettingsInfo>,
}

/// Idioma, copia de ahorro, registro, carpeta y autoarranque (fase 4.6): en `status` y como
/// respuesta de `settings.set`, `folder.set` y `autostart.set`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct SettingsInfo {
    /// `system`, `es` o `en`.
    #[serde(default)]
    pub language: String,
    /// `auto`, `on` u `off`.
    #[serde(default)]
    pub video_saver: String,
    /// `error`, `warn`, `info`, `debug` o `trace`.
    #[serde(default)]
    pub log_level: String,
    /// `RUST_LOG` manda sobre `log_level` mientras corra este daemon.
    #[serde(default)]
    pub log_level_forced: bool,
    /// Ruta sin la carpeta personal (`~/…`).
    #[serde(default)]
    pub logs_dir: String,
    /// Se usa la carpeta de fondos de siempre, no una elegida.
    #[serde(default)]
    pub default_folder: bool,
    #[serde(default)]
    pub autostart: AutostartInfo,
    /// El icono de la bandeja (fase 4.10). `None` con un daemon anterior.
    #[serde(default)]
    pub tray: Option<TrayInfo>,
    /// Falta mostrar la bienvenida de la primera vez (fase 4.15).
    #[serde(default)]
    pub welcome: bool,
    /// Solo en las respuestas: no se pudo guardar en los ajustes (vale hasta reiniciar).
    #[serde(default)]
    pub not_saved: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct AutostartInfo {
    /// `on`, `off`, `asking` (el escritorio todavía no contestó) o `unavailable`.
    #[serde(default)]
    pub state: String,
    /// Código de lo que hay que saber: por qué no se pudo, o qué falta hacer.
    #[serde(default)]
    pub problem: Option<String>,
    /// Con `autostart_by_hand`: la orden para poner en la configuración del escritorio.
    #[serde(default)]
    pub command: Option<String>,
}

/// El icono de la bandeja del sistema (fase 4.10).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct TrayInfo {
    /// El ajuste: si se quiere el icono.
    #[serde(default)]
    pub on: bool,
    /// Código de por qué no se ve, con el ajuste encendido.
    #[serde(default)]
    pub problem: Option<String>,
}

/// Para `tray.report`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct TrayReportParams {
    /// Lo que el daemon le dio al abrirlo: así reconoce al suyo.
    pub token: String,
    /// El escritorio lo muestra.
    pub visible: bool,
}

/// Respuesta de `tray.report`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct TrayReportResult {
    /// `false`: es de otro daemon, o ya no se quiere el icono. Se tiene que cerrar.
    #[serde(default)]
    pub stay: bool,
}

/// Para `shutdown`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ShutdownParams {
    /// También quita los fondos (fase 4.10): en KDE, Plasma vuelve a mostrar el suyo. Lo
    /// elegido no se pierde. Sin esto, en KDE queda el último fondo.
    #[serde(default)]
    pub clear: bool,
}

/// Para `window.show`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct WindowShowParams {
    /// El permiso para pasar al frente que da Wayland (`XDG_ACTIVATION_TOKEN`).
    #[serde(default)]
    pub activation: Option<String>,
}

/// Para `settings.set`: lo que no viene no cambia.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct SettingsSetParams {
    #[serde(default)]
    pub language: Option<String>,
    #[serde(default)]
    pub video_saver: Option<String>,
    #[serde(default)]
    pub log_level: Option<String>,
    /// Mostrar el icono de la bandeja (fase 4.10).
    #[serde(default)]
    pub tray: Option<bool>,
    /// La bienvenida (fase 4.15): `false` = ya se vio, o se saltó.
    #[serde(default)]
    pub welcome: Option<bool>,
}

/// Respuesta de `system.look`. Lo que falta se buscó una vez al arrancar el daemon: después de
/// instalarlo hay que reiniciarlo.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct SystemLook {
    /// Tarjeta gráfica virtual o ninguna: los videos usan la copia liviana.
    #[serde(default)]
    pub no_real_gpu: bool,
    #[serde(default)]
    pub flatpak: bool,
    /// Está libmpv.
    #[serde(default)]
    pub mpv: bool,
    /// Está el programa `ffmpeg`.
    #[serde(default)]
    pub ffmpeg: bool,
    /// Si `ffmpeg` lee HEVC. `None`: no se sabe.
    #[serde(default)]
    pub hevc: Option<bool>,
    /// `nobara`, `fedora`, `opensuse`, `arch` u `other`.
    #[serde(default)]
    pub distro: String,
    /// El fondo de ejemplo vino con la app.
    #[serde(default)]
    pub example: bool,
}

/// Para `library.example`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ExampleParams {
    /// Su título, en el idioma de la ventana.
    pub title: String,
}

/// Para `folder.set`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct FolderSetParams {
    /// Ruta completa. Sin ella, la carpeta de siempre.
    #[serde(default)]
    pub path: Option<String>,
}

/// Para `autostart.set`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct AutostartSetParams {
    pub on: bool,
}

/// Velocidad, brillo y límite de cuadros (fase 3.5): en `status` y como respuesta de
/// `playback.set`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct PlaybackInfo {
    #[serde(default)]
    pub speed: f64,
    #[serde(default)]
    pub brightness: i32,
    /// 0 = sin límite.
    #[serde(default)]
    pub fps_limit: u32,
    /// El límite se hace con una copia del video a ese ritmo (KDE).
    #[serde(default)]
    pub fps_by_copy: bool,
    /// `false` si este escritorio todavía no sabe aplicarlos (se guardan igual).
    #[serde(default)]
    pub supported: bool,
    /// Solo en `playback.set`: no se pudo guardar en los ajustes (vale hasta reiniciar).
    #[serde(default)]
    pub not_saved: bool,
}

/// Cuándo se pausa el video solo (fase 4.3): en `status` y como respuesta de `pause.set`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct PauseInfo {
    #[serde(default)]
    pub on_fullscreen: bool,
    #[serde(default)]
    pub on_maximized: bool,
    #[serde(default)]
    pub on_battery: bool,
    #[serde(default)]
    pub on_lock: bool,
    #[serde(default)]
    pub on_screen_off: bool,
    /// Con una sola ventana que tape casi todo el monitor (fase 4.11).
    #[serde(default)]
    pub on_covering: bool,
    /// Con la ventana en uso en ese monitor (fase 4.11).
    #[serde(default)]
    pub on_active_window: bool,
    /// Las reglas por app, en orden (fase 4.11).
    #[serde(default)]
    pub rules: Vec<AppRuleItem>,
    /// Qué permite este escritorio. `None` con un daemon anterior.
    #[serde(default)]
    pub windows: Option<WindowsInfo>,
    /// Solo en `pause.set`: no se pudo guardar en los ajustes (vale hasta reiniciar).
    #[serde(default)]
    pub not_saved: bool,
}

/// Para `pause.set`: lo que no viene no cambia.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct PauseSetParams {
    #[serde(default)]
    pub on_fullscreen: Option<bool>,
    #[serde(default)]
    pub on_maximized: Option<bool>,
    #[serde(default)]
    pub on_battery: Option<bool>,
    #[serde(default)]
    pub on_lock: Option<bool>,
    #[serde(default)]
    pub on_screen_off: Option<bool>,
    #[serde(default)]
    pub on_covering: Option<bool>,
    #[serde(default)]
    pub on_active_window: Option<bool>,
    /// Todas las reglas, en orden: reemplaza las que había.
    #[serde(default)]
    pub rules: Option<Vec<AppRuleItem>>,
}

/// Una regla por app (fase 4.11).
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppRuleItem {
    /// El nombre del `.exe` en Windows; en Linux, el identificador que da el escritorio.
    pub app: String,
    #[serde(default)]
    pub name: String,
    /// `open` o `front`.
    pub when: String,
    /// `pause` o `light`.
    pub action: String,
    /// `all` o `app`.
    pub place: String,
    pub on: bool,
}

/// Sin el nombre de la app: esto puede terminar en un registro.
impl std::fmt::Debug for AppRuleItem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "AppRuleItem({} {} {})",
            self.when, self.action, self.place
        )
    }
}

/// Qué se puede saber de las ventanas en este escritorio (fase 4.11).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct WindowsInfo {
    /// Por qué no puede haber reglas por app. `None` = sí puede.
    #[serde(default)]
    pub rules_problem: Option<String>,
    /// Se sabe cuál es la ventana en uso.
    #[serde(default)]
    pub active: bool,
    /// Se sabe cuánto tapa cada ventana.
    #[serde(default)]
    pub covering: bool,
    /// Una ventana en otro escritorio virtual cuenta como si se viera (Sway, Hyprland).
    #[serde(default)]
    pub hidden_counts: bool,
    /// La copia liviana de las reglas: `making` mientras se prepara, o el código de por qué no se
    /// pudo hacer. `None` = lista, o no hace falta.
    #[serde(default)]
    pub light: Option<String>,
}

/// Respuesta de `apps.list` (fase 4.11).
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct AppsList {
    #[serde(default)]
    pub items: Vec<AppItem>,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppItem {
    pub app: String,
    pub name: String,
}

/// Para `playback.set`: lo que no viene no cambia.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct PlaybackSetParams {
    #[serde(default)]
    pub speed: Option<f64>,
    #[serde(default)]
    pub brightness: Option<i64>,
    /// 0 = sin límite.
    #[serde(default)]
    pub fps_limit: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct LibraryItem {
    pub folder: String,
    #[serde(default)]
    pub id: Option<String>,
    #[serde(default)]
    pub kind: Option<String>,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub valid: bool,
    #[serde(default)]
    pub newer_schema: bool,
    #[serde(default)]
    pub issues: Vec<String>,
    #[serde(default)]
    pub favorite: bool,
    #[serde(default)]
    pub tags: Vec<String>,
}

/// Para `library.mark`. Lo que falta no cambia.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct MarkParams {
    pub folder: String,
    #[serde(default)]
    pub favorite: Option<bool>,
    /// Todas las que quedan, no solo las nuevas.
    #[serde(default)]
    pub tags: Option<Vec<String>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct LibraryList {
    #[serde(default)]
    pub items: Vec<LibraryItem>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct RescanResult {
    #[serde(default)]
    pub valid: u64,
    #[serde(default)]
    pub invalid: u64,
    #[serde(default)]
    pub removed: u64,
}

/// Para `library.import`: un archivo, varios, o los de una carpeta. Rutas completas. Se copian:
/// los originales no se tocan.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ImportParams {
    #[serde(default)]
    pub path: Option<String>,
    #[serde(default)]
    pub paths: Vec<String>,
    #[serde(default)]
    pub folder: Option<String>,
    /// Con `folder`: también lo que hay en sus subcarpetas.
    #[serde(default)]
    pub subfolders: bool,
    /// Una etiqueta para todos, también para los que ya estaban en la biblioteca.
    #[serde(default)]
    pub tag: Option<String>,
}

/// Para `library.look`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct LookParams {
    pub paths: Vec<String>,
}

/// Respuesta de `library.look`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct LookResult {
    /// De lo pedido, lo que no es una carpeta.
    #[serde(default)]
    pub files: Vec<String>,
    #[serde(default)]
    pub folders: Vec<String>,
    /// Qué hay en la primera carpeta.
    #[serde(default)]
    pub first: Option<FolderLook>,
}

/// Lo que se importaría de una carpeta.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct FolderLook {
    #[serde(default)]
    pub name: String,
    /// El nombre de la carpeta, como etiqueta. `None` si no sirve para eso.
    #[serde(default)]
    pub tag: Option<String>,
    /// Lo que está suelto en la carpeta.
    #[serde(default)]
    pub here: LookGroup,
    /// Lo que suman las subcarpetas.
    #[serde(default)]
    pub below: LookGroup,
    /// Cuántos archivos se importan por vez, como mucho.
    #[serde(default)]
    pub limit: u64,
    /// Bytes libres donde se guardan los fondos, si se sabe.
    #[serde(default)]
    pub free: Option<u64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct LookGroup {
    /// Nuevos.
    #[serde(default)]
    pub images: u64,
    #[serde(default)]
    pub videos: u64,
    /// Lo que pesan los nuevos.
    #[serde(default)]
    pub bytes: u64,
    /// Ya están en la biblioteca, o se repiten en la misma carpeta.
    #[serde(default)]
    pub known: u64,
    /// No son imágenes ni videos que se puedan usar.
    #[serde(default)]
    pub unsupported: u64,
    /// Carpetas que ya son un fondo armado: no se importan por partes.
    #[serde(default)]
    pub ready: u64,
    /// Son más de los que se importan por vez (o hay demasiado que mirar): lo demás no es exacto.
    #[serde(default)]
    pub too_many: bool,
}

/// Para `library.cancel`. Sin `job`, todas.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct CancelParams {
    #[serde(default)]
    pub job: Option<u64>,
}

/// Respuesta de `library.imports`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ImportList {
    #[serde(default)]
    pub items: Vec<ImportStatus>,
}

/// Un archivo que no se pudo importar.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ImportFailure {
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub problem: String,
}

/// Una importación, de uno o varios archivos: respuesta de `library.import` y datos de
/// `import_changed`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ImportStatus {
    pub job: u64,
    /// El archivo que se está copiando.
    #[serde(default)]
    pub title: String,
    /// `waiting`, `copying`, `done`, `cancelled` o `failed` (no se pudo ninguno).
    #[serde(default)]
    pub state: String,
    /// De toda la importación.
    #[serde(default)]
    pub percent: u8,
    /// Cuántos archivos son, y cuántos ya se vieron.
    #[serde(default)]
    pub total: u64,
    #[serde(default)]
    pub finished: u64,
    /// Cuántos no se copiaron porque ya estaban.
    #[serde(default)]
    pub known: u64,
    /// Al terminar: las carpetas de los fondos nuevos.
    #[serde(default)]
    pub folders: Vec<String>,
    /// Al terminar: los que no se pudieron.
    #[serde(default)]
    pub failures: Vec<ImportFailure>,
    /// Con `done`: la carpeta del fondo nuevo (del primero, si son varios), o la del que ya
    /// estaba.
    #[serde(default)]
    pub folder: Option<String>,
    /// Con `failed`, el motivo del primero: `file_damaged`, `image_too_large`, `no_space`,
    /// `copy_failed`, o uno de los códigos `import_…`.
    #[serde(default)]
    pub problem: Option<String>,
}

/// Para `library.remove` y `library.thumbnail`, y datos de `thumbnail_ready`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct FolderParams {
    pub folder: String,
}

/// Respuesta de `library.thumbnail`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ThumbnailResult {
    /// `ready`, `pending` (avisa `thumbnail_ready`) o `failed`.
    #[serde(default)]
    pub state: String,
    /// La imagen, en JPEG y base64.
    #[serde(default)]
    pub jpeg: Option<String>,
    /// Tamaño del fondo original, si se sabe.
    #[serde(default)]
    pub width: Option<u32>,
    #[serde(default)]
    pub height: Option<u32>,
    /// Lo que pesa el archivo del fondo (fase 4.3), también sin miniatura.
    #[serde(default)]
    pub bytes: Option<u64>,
    /// Por qué no se pudo leer el fondo (`file_damaged`, `mpv_unavailable`…).
    #[serde(default)]
    pub problem: Option<String>,
}

/// Dónde está un monitor respecto de los demás (todos en la misma unidad).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct OutputPlace {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

/// Un monitor y lo que muestra.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct OutputItem {
    pub name: String,
    #[serde(default)]
    pub description: String,
    /// Tamaño lógico.
    #[serde(default)]
    pub width: u32,
    #[serde(default)]
    pub height: u32,
    #[serde(default)]
    pub scale_percent: u32,
    #[serde(default)]
    pub pixel_width: u32,
    #[serde(default)]
    pub pixel_height: u32,
    /// Carpeta del fondo que muestra, si muestra uno.
    #[serde(default)]
    pub wallpaper: Option<String>,
    #[serde(default)]
    pub mode: Option<String>,
    /// Código si no pudo mostrar lo elegido (se ve el color de respaldo).
    #[serde(default)]
    pub problem: Option<String>,
    /// Si el video se ve con una copia compatible, su tamaño máximo (`1280x720`).
    #[serde(default)]
    pub copy: Option<String>,
    /// Se ve el original porque no se pudo hacer la copia liviana (fase 4.10): el código.
    #[serde(default)]
    pub copy_problem: Option<String>,
    /// Tiene un video puesto (fase 4.10): se puede pausar.
    #[serde(default)]
    pub video: bool,
    /// Mientras se crea esa copia, cuánto va (0–100). Se sigue viendo el fondo anterior.
    #[serde(default)]
    pub copy_progress: Option<u8>,
    /// Si el video está en pausa, por qué (`manual`, `locked`, `screen_off`, `battery`,
    /// `app`, `fullscreen`, `maximized`, `covering`, `active_window`). Solo con un video puesto.
    #[serde(default)]
    pub paused: Option<String>,
    /// Con `paused` = `app`: el nombre de la app de la regla (fase 4.11).
    #[serde(default)]
    pub paused_app: Option<String>,
    /// Se ve la copia liviana por una regla: el nombre de su app (fase 4.11).
    #[serde(default)]
    pub light_app: Option<String>,
    /// Se pidió una pausa pero este escritorio todavía no sabe pausar (`paused` vacío).
    #[serde(default)]
    pub pause_unsupported: bool,
    /// La copia (o la que se está creando) es por el límite de cuadros: a cuántos (KDE).
    #[serde(default)]
    pub fps_copy: Option<u32>,
    /// La lista que cambia su fondo (fase 4.4): la suya o la de todos.
    #[serde(default)]
    pub playlist: Option<i64>,
    /// Tiene un fondo puesto desde el escritorio (KDE): no es de los nuestros y no se toca.
    #[serde(default)]
    pub released: Option<ReleasedInfo>,
    /// `None` si el sistema no lo dice.
    #[serde(default)]
    pub place: Option<OutputPlace>,
    /// Por qué no se sabe cuánto duran sus pausas por ventana (fase 4.14, KDE): el código.
    #[serde(default)]
    pub pause_time_problem: Option<String>,
}

/// Cuánto estuvieron en pausa los videos desde que arrancó el servicio (fase 4.14). En ningún
/// tiempo cuenta el equipo suspendido.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct PausesInfo {
    /// Hace cuánto arrancó.
    #[serde(default)]
    pub since_ms: u64,
    /// Solo los monitores que tuvieron alguna pausa, también los que ya no están.
    #[serde(default)]
    pub items: Vec<OutputPauses>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct OutputPauses {
    pub output: String,
    /// Cuánto lleva la pausa de ahora, si hay.
    #[serde(default)]
    pub now_ms: Option<u64>,
    /// El total por motivo (los de `OutputItem::paused`), con la de ahora, del mayor al menor.
    #[serde(default)]
    pub reasons: Vec<PauseTotal>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct PauseTotal {
    pub reason: String,
    pub ms: u64,
}

/// Lo que `wallpaper.restore` volvería a poner. Los dos vacíos: ya no está.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ReleasedInfo {
    #[serde(default)]
    pub wallpaper: Option<String>,
    #[serde(default)]
    pub playlist: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct OutputsList {
    #[serde(default)]
    pub items: Vec<OutputItem>,
    #[serde(default)]
    pub surface: String,
    #[serde(default)]
    pub surface_available: bool,
    /// Lo elegido para todos los monitores, si hay.
    #[serde(default)]
    pub all: Option<String>,
    #[serde(default)]
    pub all_mode: Option<String>,
    /// La lista que se usa en todos los monitores (fase 4.4), si hay.
    #[serde(default)]
    pub all_playlist: Option<i64>,
    /// `None` con un servicio anterior al 4.14.
    #[serde(default)]
    pub pauses: Option<PausesInfo>,
}

/// Una lista de fondos (fase 4.4).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct PlaylistInfo {
    pub id: i64,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub every_secs: u64,
    #[serde(default)]
    pub shuffle: bool,
    /// Carpetas, en orden. Puede haber alguna que ya no esté en la biblioteca: se salta.
    #[serde(default)]
    pub folders: Vec<String>,
    #[serde(default)]
    pub uses: Vec<PlaylistUseInfo>,
    /// Cambia por hora del día (fase 4.12). `folders` trae entonces los de todas las franjas.
    #[serde(default)]
    pub by_hour: bool,
    /// Las franjas, por hora de inicio. También las recordadas, si ahora cambia cada cierto tiempo.
    #[serde(default)]
    pub slots: Vec<PlaylistSlot>,
    /// La franja de ahora y cuándo termina (RFC 3339; vacío si es una sola). Solo por hora.
    #[serde(default)]
    pub slot_now: Option<i64>,
    #[serde(default)]
    pub slot_ends_at: Option<String>,
}

/// Una franja del día de una lista. Termina donde empieza la siguiente.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct PlaylistSlot {
    /// Sin número (o 0) al guardar: es nueva.
    #[serde(default)]
    pub id: i64,
    /// Minuto del día en que empieza, de 0 a 1439.
    pub start: i64,
    /// Puede ir vacío.
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub folders: Vec<String>,
}

/// Dónde se usa una lista.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct PlaylistUseInfo {
    /// `None` = en todos los monitores.
    #[serde(default)]
    pub output: Option<String>,
    /// Cuándo es el próximo cambio (RFC 3339). `None` si no va a cambiar por ahora.
    #[serde(default)]
    pub next_at: Option<String>,
    /// El cambio espera porque nadie ve la pantalla (bloqueada, apagada, desconectada).
    #[serde(default)]
    pub waiting: bool,
    /// Hay otro fondo al que pasar con `playlists.next` (por hora: en la franja de ahora).
    #[serde(default)]
    pub can_next: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct PlaylistsList {
    #[serde(default)]
    pub items: Vec<PlaylistInfo>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct PlaylistCreateParams {
    pub name: String,
    #[serde(default)]
    pub folders: Vec<String>,
}

/// Para `playlists.update`: lo que no viene no cambia.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct PlaylistUpdateParams {
    pub id: i64,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub every_secs: Option<i64>,
    #[serde(default)]
    pub shuffle: Option<bool>,
    /// Todos los fondos de la lista, en su orden nuevo.
    #[serde(default)]
    pub folders: Option<Vec<String>>,
    /// Por hora del día o cada cierto tiempo. Al pasar a horas, los fondos que no estén en
    /// ninguna franja van a la primera.
    #[serde(default)]
    pub by_hour: Option<bool>,
    /// Todas las franjas, con sus fondos.
    #[serde(default)]
    pub slots: Option<Vec<PlaylistSlot>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct PlaylistAddParams {
    pub id: i64,
    pub folder: String,
    /// Por hora del día: en qué franja. Sin decirlo, en la primera.
    #[serde(default)]
    pub slot: Option<i64>,
}

/// Para `playlists.next`. Sin nada: todas las listas en uso.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct PlaylistNextParams {
    /// Solo la lista de ese monitor. Si sigue la de todos, avanzan todos: es una sola.
    #[serde(default)]
    pub output: Option<String>,
    /// Solo donde se use esa lista.
    #[serde(default)]
    pub id: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct PlaylistIdParams {
    pub id: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct PlaylistPlayParams {
    pub id: i64,
    /// Sin monitor: en todos.
    #[serde(default)]
    pub output: Option<String>,
    /// Como en `wallpaper.set`.
    #[serde(default)]
    pub mode: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct PlaylistStopParams {
    /// Sin monitor: en todos.
    #[serde(default)]
    pub output: Option<String>,
    /// Sin monitor, solo donde se use esta lista.
    #[serde(default)]
    pub id: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct WallpaperSetParams {
    pub folder: String,
    /// Sin monitor: el mismo en todos.
    #[serde(default)]
    pub output: Option<String>,
    /// `fill` (por defecto), `fit`, `stretch`, `center`.
    #[serde(default)]
    pub mode: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct WallpaperModeParams {
    /// `fill`, `fit`, `stretch`, `center`.
    pub mode: String,
    /// Sin monitor: en todos.
    #[serde(default)]
    pub output: Option<String>,
}

/// Para `playback.pause` y `playback.resume`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct PlaybackParams {
    /// Sin monitor: todos.
    #[serde(default)]
    pub output: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct WallpaperClearParams {
    /// Sin monitor: se quita de todos.
    #[serde(default)]
    pub output: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn campos_desconocidos_se_ignoran() {
        let r: Request =
            serde_json::from_str(r#"{"v":1,"id":3,"method":"ping","futuro":true}"#).unwrap();
        assert_eq!(r.params, Value::Null);
        let s: StatusResult = serde_json::from_str(r#"{"version":"9","gpu":"x"}"#).unwrap();
        assert_eq!(s.version, "9");
    }

    #[test]
    fn respuesta_sin_campos_vacios() {
        let r = Response {
            v: 1,
            id: Some(1),
            result: Some(Value::Bool(true)),
            error: None,
        };
        assert_eq!(
            serde_json::to_string(&r).unwrap(),
            r#"{"v":1,"id":1,"result":true}"#
        );
    }
}
