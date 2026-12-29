//! Que el daemon arranque solo al iniciar sesión (fase 4.6). Arranca el daemon, no la app.
//!
//! - **Linux:** un `.desktop` en `~/.config/autostart` (Autostart 0.5 de freedesktop). La verdad
//!   es ese archivo: si la persona lo apaga desde su escritorio, aquí también se ve apagado.
//! - **Flatpak:** se le pide al portal `Background`, que puede preguntarle a la persona. El
//!   portal no dice cómo está ahora, así que se recuerda lo último que contestó.
//! - **Windows:** la clave `Run` de `HKCU`.

use miraishin_ipc::{codes, AutostartInfo};
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

/// Con este argumento, el daemon sabe que arrancó con la sesión: el escritorio puede no estar
/// listo todavía y hay que esperarlo.
pub const ARG: &str = "--autostart";

/// Dónde se anota. En las pruebas, nunca en el equipo de verdad.
pub enum Place {
    /// `.desktop` en esta carpeta, que abre este programa.
    File { dir: PathBuf, program: PathBuf },
    /// El portal de Flatpak. `address`: el bus (`None` = el de la sesión).
    #[cfg(target_os = "linux")]
    Portal { address: Option<String> },
    #[cfg(windows)]
    RunKey { program: PathBuf },
    /// Este sistema no tiene cómo.
    Nowhere,
}

/// El de este equipo.
pub fn system() -> Place {
    #[cfg(target_os = "linux")]
    {
        if Path::new("/.flatpak-info").exists() {
            return Place::Portal { address: None };
        }
        match (dirs_autostart(), std::env::current_exe()) {
            (Some(dir), Ok(program)) => Place::File { dir, program },
            _ => Place::Nowhere,
        }
    }
    #[cfg(windows)]
    {
        std::env::current_exe().map_or(Place::Nowhere, |program| Place::RunKey { program })
    }
    #[cfg(not(any(target_os = "linux", windows)))]
    Place::Nowhere
}

/// `$XDG_CONFIG_HOME/autostart`, o `~/.config/autostart`.
#[cfg(target_os = "linux")]
fn dirs_autostart() -> Option<PathBuf> {
    let config = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| Some(PathBuf::from(std::env::var_os("HOME")?).join(".config")))?;
    Some(config.join("autostart"))
}

/// Lo que se llama cuando el escritorio contesta: `Some` si hay que recordar la respuesta.
pub type Answered = Box<dyn FnOnce(Option<bool>) + Send>;

struct Memory {
    /// Lo último que contestó el portal.
    #[cfg(target_os = "linux")]
    on: bool,
    asking: bool,
    problem: Option<&'static str>,
    /// Para descartar la respuesta a un pedido viejo.
    #[cfg(target_os = "linux")]
    turn: u64,
}

pub struct Autostart {
    place: Place,
    /// Escritorio (`XDG_CURRENT_DESKTOP`).
    desktop: String,
    memory: Arc<Mutex<Memory>>,
}

impl Autostart {
    /// `remembered`: lo último que contestó el portal (`Settings::autostart`).
    pub fn new(place: Place, desktop: String, remembered: Option<bool>) -> Self {
        #[cfg(not(target_os = "linux"))]
        let _ = remembered;
        Self {
            place,
            desktop,
            memory: Arc::new(Mutex::new(Memory {
                #[cfg(target_os = "linux")]
                on: remembered.unwrap_or(false),
                asking: false,
                problem: None,
                #[cfg(target_os = "linux")]
                turn: 0,
            })),
        }
    }

    pub fn info(&self) -> AutostartInfo {
        let m = lock(&self.memory);
        let on = match &self.place {
            Place::Nowhere => {
                return AutostartInfo {
                    state: "unavailable".into(),
                    problem: Some(codes::AUTOSTART_UNAVAILABLE.into()),
                    command: None,
                }
            }
            Place::File { dir, .. } => file_is_on(&dir.join(file_name())),
            #[cfg(target_os = "linux")]
            Place::Portal { .. } => m.on,
            #[cfg(windows)]
            Place::RunKey { .. } => miraishin_surface_windows::autostart::get(run_name())
                .is_some_and(|line| run_is_on(&line, |p| p.is_file())),
        };
        let by_hand = on && !m.asking && ignores_autostart(&self.desktop);
        AutostartInfo {
            state: match (m.asking, on) {
                (true, _) => "asking",
                (_, true) => "on",
                _ => "off",
            }
            .into(),
            problem: m
                .problem
                .or(by_hand.then_some(codes::AUTOSTART_BY_HAND))
                .map(Into::into),
            command: by_hand.then(|| self.command()).flatten(),
        }
    }

    /// Lo enciende o lo apaga. En Flatpak vuelve enseguida y la respuesta llega por `answered`,
    /// que en los demás casos no se llama. El error es un código.
    pub fn set(&self, on: bool, answered: Answered) -> Result<(), &'static str> {
        #[cfg(not(target_os = "linux"))]
        drop(answered);
        let done = match &self.place {
            Place::Nowhere => Err(codes::AUTOSTART_UNAVAILABLE),
            Place::File { dir, program } => {
                let file = dir.join(file_name());
                if on {
                    turn_on(&file, program)
                } else {
                    turn_off(&file)
                }
            }
            #[cfg(target_os = "linux")]
            Place::Portal { address } => {
                let turn = {
                    let mut m = lock(&self.memory);
                    (m.asking, m.problem) = (true, None);
                    m.turn += 1;
                    m.turn
                };
                let (address, memory) = (address.clone(), self.memory.clone());
                std::thread::spawn(move || {
                    let result = portal::request(address.as_deref(), on);
                    let remember = {
                        let mut m = lock(&memory);
                        if m.turn != turn {
                            return;
                        }
                        m.asking = false;
                        match result {
                            Ok(now) => {
                                m.on = now;
                                m.problem = (on && !now).then_some(codes::AUTOSTART_DENIED);
                                Some(now)
                            }
                            Err(e) => {
                                tracing::warn!(error = %e, "the background portal did not answer");
                                m.problem = Some(codes::AUTOSTART_UNAVAILABLE);
                                None
                            }
                        }
                    };
                    answered(remember);
                });
                Ok(())
            }
            #[cfg(windows)]
            Place::RunKey { program } => run_key(on, program),
        };
        tracing::info!(on, result = ?done, "autostart");
        done
    }

    /// La orden para quien la tiene que poner a mano.
    fn command(&self) -> Option<String> {
        match &self.place {
            Place::File { program, .. } => Some(format!("\"{}\" {ARG}", program.display())),
            #[cfg(target_os = "linux")]
            Place::Portal { .. } => Some(format!(
                "flatpak run --command={DAEMON} {} {ARG}",
                miraishin_brand::get().app_id
            )),
            _ => None,
        }
    }
}

fn lock(m: &Mutex<Memory>) -> std::sync::MutexGuard<'_, Memory> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

/// El programa dentro del Flatpak.
#[cfg(target_os = "linux")]
const DAEMON: &str = "miraishin-daemon";

/// No es `<app_id>.desktop`: ese nombre lo usa el portal, y quien tenga las dos versiones
/// (Flatpak y la otra) no debe perder una al tocar la otra.
fn file_name() -> String {
    format!("{}.Daemon.desktop", miraishin_brand::get().app_id)
}

#[cfg(windows)]
fn run_name() -> &'static str {
    &miraishin_brand::get().app_id
}

/// Compositores que no abren solos los programas de `autostart` (hace falta `dex`, systemd o
/// una línea en su configuración).
fn ignores_autostart(desktop: &str) -> bool {
    desktop.split(':').any(|d| {
        ["sway", "hyprland", "river", "wayfire", "labwc"]
            .iter()
            .any(|w| d.eq_ignore_ascii_case(w))
    })
}

fn file_is_on(file: &Path) -> bool {
    std::fs::read_to_string(file).is_ok_and(|t| entry_is_on(&t, |p| p.is_file()))
}

/// Un `.desktop` escondido, o cuyo programa ya no está, no arranca nada.
fn entry_is_on(text: &str, exists: impl Fn(&Path) -> bool) -> bool {
    let value = |key: &str| {
        text.lines()
            .take_while(|l| !l.starts_with('[') || l.trim() == "[Desktop Entry]")
            .filter_map(|l| l.split_once('='))
            .find(|(k, _)| k.trim() == key)
            .map(|(_, v)| v.trim())
    };
    let is = |key: &str, what: &str| value(key).is_some_and(|v| v.eq_ignore_ascii_case(what));
    !is("Hidden", "true")
        && !is("X-GNOME-Autostart-enabled", "false")
        && value("TryExec").is_none_or(|p| exists(Path::new(&p.replace("\\\\", "\\"))))
}

fn turn_on(file: &Path, program: &Path) -> Result<(), &'static str> {
    let text = entry(program.as_os_str()).ok_or(codes::AUTOSTART_BAD_PATH)?;
    let save = || {
        if let Some(dir) = file.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let tmp = file.with_extension("tmp");
        std::fs::write(&tmp, &text)?;
        std::fs::rename(tmp, file)
    };
    save().map_err(|e: std::io::Error| {
        tracing::warn!(error = %e, "could not write the autostart file");
        codes::AUTOSTART_FAILED
    })
}

fn turn_off(file: &Path) -> Result<(), &'static str> {
    match std::fs::remove_file(file) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
            tracing::warn!(error = %e, "could not remove the autostart file");
            Err(codes::AUTOSTART_FAILED)
        }
        _ => Ok(()),
    }
}

/// El `.desktop`. `None` si la ruta no se puede escribir en uno (la especificación prohíbe el
/// signo `=` en el programa).
fn entry(program: &OsStr) -> Option<String> {
    let path = program.to_str()?;
    if path.contains('=') || path.chars().any(char::is_control) {
        return None;
    }
    // Primero las comillas del `Exec`; después, las barras de cualquier texto del archivo.
    let mut quoted = String::new();
    for c in path.chars() {
        match c {
            '"' | '`' | '$' | '\\' => quoted.extend(['\\', c]),
            '%' => quoted.push_str("%%"),
            c => quoted.push(c),
        }
    }
    let (exec, try_exec) = (quoted.replace('\\', "\\\\"), path.replace('\\', "\\\\"));
    let brand = miraishin_brand::get();
    Some(format!(
        "[Desktop Entry]\n\
         Type=Application\n\
         Name={}\n\
         Comment=Shows your wallpapers\n\
         Comment[es]=Muestra tus fondos de pantalla\n\
         Exec=\"{exec}\" {ARG}\n\
         TryExec={try_exec}\n\
         Icon={}\n\
         Terminal=false\n",
        brand.name, brand.app_id
    ))
}

/// Windows no acepta más de 260 caracteres en la clave `Run`.
#[cfg(any(windows, test))]
fn run_line(program: &Path) -> Option<String> {
    let line = format!("\"{}\" {ARG}", program.to_str()?);
    (line.encode_utf16().count() <= 260).then_some(line)
}

/// Si la app se movió de carpeta, la orden guardada ya no abre nada.
#[cfg(any(windows, test))]
fn run_is_on(line: &str, exists: impl Fn(&Path) -> bool) -> bool {
    let program = match line.strip_prefix('"') {
        Some(rest) => rest.split('"').next(),
        None => line.split(' ').next(),
    };
    program.is_some_and(|p| exists(Path::new(p)))
}

#[cfg(windows)]
fn run_key(on: bool, program: &Path) -> Result<(), &'static str> {
    use miraishin_surface_windows::autostart;
    let ok = if on {
        let line = run_line(program).ok_or(codes::AUTOSTART_BAD_PATH)?;
        autostart::set(run_name(), &line)
    } else {
        autostart::remove(run_name())
    };
    ok.then_some(()).ok_or(codes::AUTOSTART_BLOCKED)
}

#[cfg(target_os = "linux")]
mod portal {
    use super::{ARG, DAEMON};
    use std::collections::HashMap;
    use zbus::blocking::{connection, Proxy};
    use zbus::zvariant::{OwnedObjectPath, OwnedValue, Value};

    const NAME: &str = "org.freedesktop.portal.Desktop";
    const PATH: &str = "/org/freedesktop/portal/desktop";

    /// Pide arrancar con la sesión, o dejar de hacerlo. Espera la respuesta (la persona puede
    /// tardar) y devuelve cómo quedó.
    pub fn request(address: Option<&str>, on: bool) -> zbus::Result<bool> {
        let conn = match address {
            Some(a) => connection::Builder::address(a)?.build()?,
            None => connection::Builder::session()?.build()?,
        };
        let failed = |why: &str| zbus::Error::Failure(why.into());
        let token = format!("autostart{}", std::process::id());
        // La respuesta llega por una ruta que se sabe de antes: se escucha primero.
        let me = conn.unique_name().ok_or_else(|| failed("no bus name"))?;
        let me = me.trim_start_matches(':').replace('.', "_");
        let expected = format!("{PATH}/request/{me}/{token}");
        let request = Proxy::new(&conn, NAME, expected, "org.freedesktop.portal.Request")?;
        let mut answers = request.receive_signal("Response")?;

        let background = Proxy::new(&conn, NAME, PATH, "org.freedesktop.portal.Background")?;
        let options: HashMap<&str, Value> = HashMap::from([
            ("handle_token", Value::from(token.as_str())),
            ("autostart", Value::from(on)),
            ("commandline", Value::from(vec![DAEMON, ARG])),
        ]);
        let _: OwnedObjectPath = background.call("RequestBackground", &("", options))?;
        let answer = answers.next().ok_or_else(|| failed("no answer"))?;
        let (code, results): (u32, HashMap<String, OwnedValue>) = answer.body().deserialize()?;
        match code {
            0 => Ok(results
                .get("autostart")
                .and_then(|v| bool::try_from(v).ok())
                .unwrap_or(false)),
            // La persona dijo que no: si se quería encender, queda apagado.
            1 => Ok(!on),
            _ => Err(failed("the request was refused")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(dir: &Path, program: &Path, desktop: &str) -> Autostart {
        let place = Place::File {
            dir: dir.join("autostart"),
            program: program.to_path_buf(),
        };
        Autostart::new(place, desktop.into(), None)
    }

    #[test]
    fn se_enciende_y_se_apaga() {
        let t = tempfile::tempdir().unwrap();
        let program = t.path().join("mi carpeta/miraishin-daemon");
        std::fs::create_dir_all(program.parent().unwrap()).unwrap();
        std::fs::write(&program, "").unwrap();
        let a = at(t.path(), &program, "KDE");
        assert_eq!(a.info().state, "off");
        a.set(true, Box::new(|_| ())).unwrap();
        assert_eq!((a.info().state.as_str(), a.info().problem), ("on", None));

        // La persona lo apaga desde su escritorio.
        let file = t.path().join("autostart").join(file_name());
        let text = std::fs::read_to_string(&file).unwrap();
        std::fs::write(&file, format!("{text}Hidden=true\n")).unwrap();
        assert_eq!(a.info().state, "off");
        a.set(true, Box::new(|_| ())).unwrap();
        assert_eq!(a.info().state, "on");

        a.set(false, Box::new(|_| ())).unwrap();
        assert!(!file.exists());
        a.set(false, Box::new(|_| ())).unwrap();
    }

    #[test]
    fn si_el_programa_ya_no_esta_no_cuenta() {
        let t = tempfile::tempdir().unwrap();
        let a = at(t.path(), &t.path().join("no-esta"), "KDE");
        a.set(true, Box::new(|_| ())).unwrap();
        assert_eq!(a.info().state, "off");
    }

    #[test]
    fn en_sway_se_dice_la_orden() {
        let t = tempfile::tempdir().unwrap();
        let program = t.path().join("miraishin-daemon");
        std::fs::write(&program, "").unwrap();
        let a = at(t.path(), &program, "sway");
        assert_eq!(a.info().problem, None);
        a.set(true, Box::new(|_| ())).unwrap();
        let info = a.info();
        assert_eq!(info.state, "on");
        assert_eq!(info.problem.as_deref(), Some(codes::AUTOSTART_BY_HAND));
        assert_eq!(
            info.command.unwrap(),
            format!("\"{}\" --autostart", program.display())
        );
    }

    #[test]
    fn clave_run_de_una_app_que_se_movio() {
        let here = |p: &Path| p == Path::new(r"C:\Mirai Shin\miraishin-daemon.exe");
        let line = r#""C:\Mirai Shin\miraishin-daemon.exe" --autostart"#;
        assert!(run_is_on(line, here));
        assert!(!run_is_on(line, |_| false));
        assert!(!run_is_on("", here));
        assert!(run_is_on(r"C:\a.exe --autostart", |p| p == Path::new(r"C:\a.exe")));
    }

    #[test]
    fn rutas_raras() {
        let text = entry(OsStr::new(r#"/a b/$x\100%"#)).unwrap();
        assert!(
            text.contains(r#"Exec="/a b/\\$x\\\\100%%" --autostart"#),
            "{text}"
        );
        assert!(text.contains(r"TryExec=/a b/$x\\100%"), "{text}");
        assert!(entry_is_on(&text, |p| p == Path::new(r"/a b/$x\100%")));
        assert_eq!(entry(OsStr::new("/a=b/x")), None);
        assert_eq!(entry(OsStr::new("/a\nb")), None);
        assert!(run_line(Path::new("C:\\corta.exe")).is_some());
        assert!(run_line(Path::new(&"a".repeat(260))).is_none());
    }

    #[test]
    fn sin_como_hacerlo() {
        let a = Autostart::new(Place::Nowhere, String::new(), None);
        assert_eq!(a.info().state, "unavailable");
        assert_eq!(
            a.set(true, Box::new(|_| ())),
            Err(codes::AUTOSTART_UNAVAILABLE)
        );
    }
}
