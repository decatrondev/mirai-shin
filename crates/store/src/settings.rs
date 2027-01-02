//! Ajustes en `settings.toml`. Cada campo tiene valor por defecto; un valor malo usa el
//! suyo y se avisa, sin caerse. Al guardar se conservan las claves que esta versión no
//! conoce (si una versión nueva agregó ajustes, una vieja no los borra).

use miraishin_core::copies::VideoSaver;
use miraishin_core::pause::PauseSettings;
use miraishin_core::playback::{self, PlaybackSettings};
use miraishin_core::rules::{Action, AppRule, Place, When, MAX_RULES};
use std::path::{Path, PathBuf};
use toml_edit::{value, ArrayOfTables, DocumentMut, Item, Table};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Language {
    #[default]
    System,
    Es,
    En,
}

impl Language {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::Es => "es",
            Self::En => "en",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "system" => Some(Self::System),
            "es" => Some(Self::Es),
            "en" => Some(Self::En),
            _ => None,
        }
    }

    /// Idioma efectivo: el elegido, o el del sistema (`miraishin-locale`) si es `system`.
    /// Cualquier idioma sin traducción cae a inglés.
    pub fn resolve(self, system_locale: Option<&str>) -> Self {
        match self {
            Self::System => match system_locale {
                Some(l) if l.to_ascii_lowercase().starts_with("es") => Self::Es,
                _ => Self::En,
            },
            other => other,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LogLevel {
    Error,
    Warn,
    #[default]
    Info,
    Debug,
    Trace,
}

impl LogLevel {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Error => "error",
            Self::Warn => "warn",
            Self::Info => "info",
            Self::Debug => "debug",
            Self::Trace => "trace",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "error" => Some(Self::Error),
            "warn" => Some(Self::Warn),
            "info" => Some(Self::Info),
            "debug" => Some(Self::Debug),
            "trace" => Some(Self::Trace),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Settings {
    /// `None` = la carpeta por defecto (`<datos>/wallpapers`).
    pub wallpapers_dir: Option<PathBuf>,
    pub language: Language,
    pub log_level: LogLevel,
    /// Copias de ahorro de los videos (fase 2.9): `auto`, `on` u `off`.
    pub video_saver: VideoSaver,
    /// Cuándo se pausa el video solo (fase 3): `pause_on_fullscreen`, `pause_on_maximized`,
    /// `pause_on_battery`, `pause_on_lock`, `pause_on_screen_off`, `pause_on_covering`,
    /// `pause_on_active_window` (sí o no).
    pub pause: PauseSettings,
    /// Reglas por app (fase 4.11), una tabla `[[app_rules]]` cada una: `app`, `name`, `when`
    /// (`open`, `front`), `action` (`pause`, `light`), `place` (`all`, `app`) y `on`.
    pub app_rules: Vec<AppRule>,
    /// Velocidad, brillo y límite de cuadros (fase 3.5): `speed` (0,25–4), `brightness`
    /// (−100–100) y `fps_limit` (0 = sin límite, hasta 240).
    pub playback: PlaybackSettings,
    /// Solo en Flatpak: lo último que contestó el escritorio al pedirle que el daemon arranque
    /// solo (no hay cómo preguntárselo). `None` = nunca se le pidió. Fuera de Flatpak se mira
    /// el sistema y esta clave no se usa.
    pub autostart: Option<bool>,
    /// Mostrar el icono de la bandeja del sistema (fase 4.10).
    pub tray: bool,
    /// La bienvenida de la primera vez (fase 4.15): `pending` o `done`. `None` = esta persona ya
    /// usaba la app antes de que existiera: no se le muestra.
    pub welcome: Option<Welcome>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Welcome {
    Pending,
    Done,
}

impl Welcome {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Done => "done",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "pending" => Some(Self::Pending),
            "done" => Some(Self::Done),
            _ => None,
        }
    }
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            wallpapers_dir: None,
            language: Language::default(),
            log_level: LogLevel::default(),
            video_saver: VideoSaver::default(),
            pause: PauseSettings::default(),
            app_rules: Vec::new(),
            playback: PlaybackSettings::default(),
            autostart: None,
            tray: true,
            welcome: None,
        }
    }
}

/// Aviso al leer los ajustes: clave con valor no válido (se usó el valor por defecto),
/// o archivo ilegible entero.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SettingsWarning {
    UnreadableFile,
    InvalidValue(&'static str),
}

impl Settings {
    /// Lee el archivo. Si no existe, valores por defecto sin avisos.
    pub fn load(path: &Path) -> (Self, Vec<SettingsWarning>) {
        match std::fs::read_to_string(path) {
            Ok(text) => Self::parse(&text),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => (Self::default(), Vec::new()),
            Err(_) => (Self::default(), vec![SettingsWarning::UnreadableFile]),
        }
    }

    pub fn parse(text: &str) -> (Self, Vec<SettingsWarning>) {
        let Ok(doc) = text.parse::<DocumentMut>() else {
            return (Self::default(), vec![SettingsWarning::UnreadableFile]);
        };
        let mut warnings = Vec::new();
        let mut s = Self::default();

        if let Some(item) = doc.get("wallpapers_dir") {
            match item.as_str() {
                Some(p) if !p.trim().is_empty() => s.wallpapers_dir = Some(PathBuf::from(p)),
                _ => warnings.push(SettingsWarning::InvalidValue("wallpapers_dir")),
            }
        }
        if let Some(item) = doc.get("language") {
            match item.as_str().and_then(Language::parse) {
                Some(l) => s.language = l,
                None => warnings.push(SettingsWarning::InvalidValue("language")),
            }
        }
        if let Some(item) = doc.get("log_level") {
            match item.as_str().and_then(LogLevel::parse) {
                Some(l) => s.log_level = l,
                None => warnings.push(SettingsWarning::InvalidValue("log_level")),
            }
        }
        if let Some(item) = doc.get("video_saver") {
            match item.as_str().and_then(VideoSaver::parse) {
                Some(v) => s.video_saver = v,
                None => warnings.push(SettingsWarning::InvalidValue("video_saver")),
            }
        }
        if let Some(item) = doc.get("autostart") {
            match item.as_bool() {
                Some(b) => s.autostart = Some(b),
                None => warnings.push(SettingsWarning::InvalidValue("autostart")),
            }
        }
        if let Some(item) = doc.get("tray") {
            match item.as_bool() {
                Some(b) => s.tray = b,
                None => warnings.push(SettingsWarning::InvalidValue("tray")),
            }
        }
        if let Some(item) = doc.get("welcome") {
            match item.as_str().and_then(Welcome::parse) {
                Some(w) => s.welcome = Some(w),
                None => warnings.push(SettingsWarning::InvalidValue("welcome")),
            }
        }
        let p = &mut s.pause;
        for (key, field) in [
            ("pause_on_fullscreen", &mut p.on_fullscreen),
            ("pause_on_maximized", &mut p.on_maximized),
            ("pause_on_battery", &mut p.on_battery),
            ("pause_on_lock", &mut p.on_lock),
            ("pause_on_screen_off", &mut p.on_screen_off),
            ("pause_on_covering", &mut p.on_covering),
            ("pause_on_active_window", &mut p.on_active_window),
        ] {
            if let Some(item) = doc.get(key) {
                match item.as_bool() {
                    Some(b) => *field = b,
                    None => warnings.push(SettingsWarning::InvalidValue(key)),
                }
            }
        }
        if let Some(item) = doc.get("app_rules") {
            // Una regla mal escrita se salta; las demás valen.
            let tables: Vec<&Table> = item
                .as_array_of_tables()
                .map(|t| t.iter().collect())
                .unwrap_or_default();
            s.app_rules = tables
                .iter()
                .filter_map(|t| read_rule(t))
                .take(MAX_RULES)
                .collect();
            if s.app_rules.len() < tables.len() || item.as_array_of_tables().is_none() {
                warnings.push(SettingsWarning::InvalidValue("app_rules"));
            }
        }
        if let Some(item) = doc.get("speed") {
            let v = item
                .as_float()
                .or_else(|| item.as_integer().map(|i| i as f64));
            match v.and_then(playback::check_speed) {
                Some(v) => s.playback.speed = v,
                None => warnings.push(SettingsWarning::InvalidValue("speed")),
            }
        }
        if let Some(item) = doc.get("brightness") {
            match item.as_integer().and_then(playback::check_brightness) {
                Some(v) => s.playback.brightness = v,
                None => warnings.push(SettingsWarning::InvalidValue("brightness")),
            }
        }
        if let Some(item) = doc.get("fps_limit") {
            match item.as_integer().and_then(playback::check_fps_limit) {
                Some(v) => s.playback.fps_limit = v,
                None => warnings.push(SettingsWarning::InvalidValue("fps_limit")),
            }
        }
        (s, warnings)
    }

    /// Escribe los ajustes sobre el contenido actual del archivo (conserva claves
    /// desconocidas y comentarios). Escritura atómica: archivo temporal y renombrar.
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        let current = std::fs::read_to_string(path).unwrap_or_default();
        let text = self.merge_into(&current);
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let tmp = path.with_extension("toml.tmp");
        std::fs::write(&tmp, text)?;
        std::fs::rename(tmp, path)
    }

    fn merge_into(&self, current: &str) -> String {
        // Si el archivo actual está roto se empieza de cero (ya se avisó al leerlo).
        let mut doc = current.parse::<DocumentMut>().unwrap_or_default();
        match &self.wallpapers_dir {
            Some(p) => doc["wallpapers_dir"] = value(p.display().to_string()),
            None => {
                doc.remove("wallpapers_dir");
            }
        }
        doc["language"] = value(self.language.as_str());
        doc["log_level"] = value(self.log_level.as_str());
        doc["video_saver"] = value(self.video_saver.as_str());
        if let Some(b) = self.autostart {
            doc["autostart"] = value(b);
        }
        doc["tray"] = value(self.tray);
        if let Some(w) = self.welcome {
            doc["welcome"] = value(w.as_str());
        }
        let p = &self.pause;
        for (key, v) in [
            ("pause_on_fullscreen", p.on_fullscreen),
            ("pause_on_maximized", p.on_maximized),
            ("pause_on_battery", p.on_battery),
            ("pause_on_lock", p.on_lock),
            ("pause_on_screen_off", p.on_screen_off),
            ("pause_on_covering", p.on_covering),
            ("pause_on_active_window", p.on_active_window),
        ] {
            doc[key] = value(v);
        }
        if self.app_rules.is_empty() {
            doc.remove("app_rules");
        } else {
            let mut tables = ArrayOfTables::new();
            for r in &self.app_rules {
                let mut t = Table::new();
                t["app"] = value(&r.app);
                t["name"] = value(&r.name);
                t["when"] = value(r.when.as_str());
                t["action"] = value(r.action.as_str());
                t["place"] = value(r.place.as_str());
                t["on"] = value(r.on);
                tables.push(t);
            }
            doc["app_rules"] = Item::ArrayOfTables(tables);
        }
        let pb = &self.playback;
        // `1` y no `1.0` en el archivo cuando es entero: se lee igual y se ve más simple.
        if pb.speed.fract() == 0.0 {
            doc["speed"] = value(pb.speed as i64);
        } else {
            doc["speed"] = value(pb.speed);
        }
        doc["brightness"] = value(i64::from(pb.brightness));
        doc["fps_limit"] = value(i64::from(pb.fps_limit));
        doc.to_string()
    }
}

/// Una tabla `[[app_rules]]`. Solo `app` es obligatoria; lo demás tiene el valor de una regla
/// nueva. `None` si algo está mal.
fn read_rule(t: &Table) -> Option<AppRule> {
    fn choice<T>(t: &Table, key: &str, usual: T, parse: fn(&str) -> Option<T>) -> Option<T> {
        match t.get(key) {
            Some(v) => parse(v.as_str()?),
            None => Some(usual),
        }
    }
    AppRule {
        app: t.get("app")?.as_str()?.to_string(),
        name: match t.get("name") {
            Some(n) => n.as_str()?.to_string(),
            None => String::new(),
        },
        when: choice(t, "when", When::Open, When::parse)?,
        action: choice(t, "action", Action::Pause, Action::parse)?,
        place: choice(t, "place", Place::All, Place::parse)?,
        on: match t.get("on") {
            Some(v) => v.as_bool()?,
            None => true,
        },
    }
    .checked()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reglas_por_app() {
        let (s, w) = Settings::parse(
            "futura = 1\n[[app_rules]]\napp = \"juego.exe\"\n\n[[app_rules]]\napp = \"b\"\nname = \"B\"\nwhen = \"front\"\naction = \"light\"\nplace = \"app\"\non = false\n\n[[app_rules]]\napp = \"c\"\nwhen = \"a veces\"\n\n[[app_rules]]\nname = \"sin app\"\n",
        );
        assert_eq!(w, vec![SettingsWarning::InvalidValue("app_rules")]);
        assert_eq!(s.app_rules.len(), 2);
        let first = &s.app_rules[0];
        assert_eq!((first.name.as_str(), first.on), ("juego.exe", true));
        assert_eq!(
            (first.when, first.action, first.place),
            (When::Open, Action::Pause, Place::All)
        );
        assert_eq!(s.app_rules[1].place, Place::App);
        // Ida y vuelta, sin perder lo que no se conoce.
        let text = s.merge_into("futura = 1\n");
        let (again, w) = Settings::parse(&text);
        assert!(w.is_empty() && text.contains("futura = 1"), "{text}");
        assert_eq!(again.app_rules, s.app_rules);
        // Sin reglas no queda nada en el archivo.
        let none = Settings::default().merge_into(&text);
        assert!(
            !none.contains("app_rules") && !none.contains("juego"),
            "{none}"
        );
        let (s, w) = Settings::parse("app_rules = 3\n");
        assert!(s.app_rules.is_empty() && w.len() == 1);
    }

    #[test]
    fn sin_archivo_usa_valores_por_defecto() {
        let dir = tempfile::tempdir().unwrap();
        let (s, w) = Settings::load(&dir.path().join("no-existe.toml"));
        assert_eq!(s, Settings::default());
        assert!(w.is_empty());
    }

    #[test]
    fn valor_malo_usa_su_defecto_y_avisa() {
        let (s, w) =
            Settings::parse("language = \"fr\"\nlog_level = \"debug\"\nwallpapers_dir = 3\n");
        assert_eq!(s.language, Language::System);
        assert_eq!(s.log_level, LogLevel::Debug);
        assert_eq!(s.wallpapers_dir, None);
        assert_eq!(
            w,
            vec![
                SettingsWarning::InvalidValue("wallpapers_dir"),
                SettingsWarning::InvalidValue("language")
            ]
        );
        let (s, w) = Settings::parse("video_saver = \"on\"\n");
        assert_eq!(s.video_saver, VideoSaver::On);
        assert!(w.is_empty());
        let (s, w) = Settings::parse("video_saver = \"siempre\"\n");
        assert_eq!(s.video_saver, VideoSaver::Auto);
        assert_eq!(w, vec![SettingsWarning::InvalidValue("video_saver")]);
        let (s, w) = Settings::parse(
            "pause_on_battery = false\npause_on_maximized = true\npause_on_lock = \"no\"\n",
        );
        assert!(!s.pause.on_battery && s.pause.on_maximized && s.pause.on_lock);
        assert!(s.pause.on_fullscreen && s.pause.on_screen_off);
        assert_eq!(w, vec![SettingsWarning::InvalidValue("pause_on_lock")]);
        let (s, w) = Settings::parse("speed = 1.5\nbrightness = -30\nfps_limit = 30\n");
        assert_eq!(s.playback.speed, 1.5);
        assert_eq!((s.playback.brightness, s.playback.fps_limit), (-30, 30));
        assert!(w.is_empty());
        let (s, w) = Settings::parse("speed = 2\nbrightness = 300\nfps_limit = -5\n");
        assert_eq!(s.playback.speed, 2.0);
        assert_eq!((s.playback.brightness, s.playback.fps_limit), (0, 0));
        assert_eq!(
            w,
            vec![
                SettingsWarning::InvalidValue("brightness"),
                SettingsWarning::InvalidValue("fps_limit")
            ]
        );
        let (s, w) = Settings::parse("tray = false\n");
        assert!(!s.tray && w.is_empty());
        let (s, w) = Settings::parse("tray = 1\n");
        assert!(s.tray);
        assert_eq!(w, vec![SettingsWarning::InvalidValue("tray")]);
        let (s, w) = Settings::parse("welcome = \"pending\"\n");
        assert!(s.welcome == Some(Welcome::Pending) && w.is_empty());
        assert!(s.merge_into("").contains("welcome = \"pending\""));
        // Quien ya usaba la app no tiene la clave, y guardar otra cosa no la agrega.
        assert!(!Settings::default().merge_into("").contains("welcome"));
        let (s, w) = Settings::parse("welcome = true\n");
        assert_eq!(s.welcome, None);
        assert_eq!(w, vec![SettingsWarning::InvalidValue("welcome")]);
        let (s, w) = Settings::parse("speed = 9.0\n");
        assert_eq!(s.playback.speed, 1.0);
        assert_eq!(w, vec![SettingsWarning::InvalidValue("speed")]);
        let (s, w) = Settings::parse("esto no es toml = = =");
        assert_eq!(s, Settings::default());
        assert_eq!(w, vec![SettingsWarning::UnreadableFile]);
    }

    #[test]
    fn guardar_conserva_claves_desconocidas_y_comentarios() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("cfg/settings.toml");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(
            &path,
            "# mío\nfutura = 30 # de una versión nueva\nlanguage = \"en\"\n",
        )
        .unwrap();

        let (mut s, _) = Settings::load(&path);
        assert_eq!(s.language, Language::En);
        s.language = Language::Es;
        s.wallpapers_dir = Some(PathBuf::from("/fondos"));
        s.save(&path).unwrap();

        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("# mío"));
        assert!(text.contains("futura = 30 # de una versión nueva"));
        let (again, w) = Settings::load(&path);
        assert!(w.is_empty());
        assert_eq!(again.language, Language::Es);
        assert_eq!(again.wallpapers_dir, Some(PathBuf::from("/fondos")));

        assert!(!text.contains("autostart"), "sin pedirlo no se escribe");

        let mut s = again;
        s.autostart = Some(true);
        s.save(&path).unwrap();
        assert_eq!(Settings::load(&path).0.autostart, Some(true));
        s.playback.speed = 0.5;
        s.playback.fps_limit = 24;
        s.save(&path).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(
            text.contains("speed = 0.5") && text.contains("fps_limit = 24"),
            "{text}"
        );
        s.playback.speed = 2.0;
        s.save(&path).unwrap();
        assert!(std::fs::read_to_string(&path)
            .unwrap()
            .contains("speed = 2\n"));
        assert_eq!(Settings::load(&path).0.playback.speed, 2.0);
    }

    #[test]
    fn idioma_del_sistema() {
        assert_eq!(Language::System.resolve(Some("es_PE.UTF-8")), Language::Es);
        assert_eq!(Language::System.resolve(Some("fr_FR.UTF-8")), Language::En);
        assert_eq!(Language::System.resolve(None), Language::En);
        assert_eq!(Language::Es.resolve(Some("en_US")), Language::Es);
    }
}
