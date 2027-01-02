//! `PlasmaSurface`: cumple el contrato `Surface` pasándole los cuadros a Plasma.

use std::collections::{HashMap, HashSet};
use std::io::BufWriter;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use image::codecs::png::{CompressionType, FilterType, PngEncoder};
use image::{ExtendedColorType, ImageEncoder};
use miraishin_core::fit::FitMode;
use miraishin_core::pause::{PauseReason, PauseSettings};
use miraishin_core::playback::PlaybackSettings;
use miraishin_core::rules::AppWindow;
use miraishin_core::surface::{
    check_frame, EventSink, Frame, OutputInfo, Surface, SurfaceError, SurfaceEvent, WindowSupport,
};
use miraishin_surface_wayland::OutputWatcher;
use zbus::blocking::fdo::DBusProxy;
use zbus::blocking::Connection;
use zbus::fdo::RequestNameFlags;

use crate::desks::{Desks, View};
use crate::report::{self, Drawings, Reports};
use crate::{package, script};

const STATE_FILE: &str = "state.json";
const PLASMA: &str = "org.kde.plasmashell";
/// Dónde escucha el servicio a `Rules.qml` y a `Presence.qml`.
const RULES_PATH: &str = "/Windows";

/// Lo que comparten la superficie y quien escucha al complemento.
struct Rules {
    events: Mutex<EventSink>,
    /// Mientras se miran las ventanas: lo que ya se sabe y el valor de `Rules`.
    watch: Mutex<Option<(String, Reports)>>,
    /// Qué pausó solo el complemento en cada monitor (fase 4.14), y si puede avisarlo.
    drawings: Mutex<Drawings>,
    told: AtomicBool,
}

impl Rules {
    fn emit(&self, event: SurfaceEvent) {
        let mut events = lock(&self.events);
        events(event);
    }

    /// Cambia lo que se sabe de las ventanas y avisa si hay lista nueva. Avisa antes de soltar
    /// `watch`: si no, dos avisos a la vez podrían salir al revés.
    fn update(&self, change: impl FnOnce(&str, &mut Reports) -> Option<Vec<AppWindow>>) {
        let mut watch = lock(&self.watch);
        if let Some(windows) = watch.as_mut().and_then(|(t, r)| change(t, r)) {
            self.emit(SurfaceEvent::Windows(windows));
        }
    }

    /// Anota lo que dice el complemento de sus pausas. Avisa antes de soltar `drawings`, igual que
    /// `update`.
    fn draw(&self, drawing: report::Drawing) {
        let mut drawings = lock(&self.drawings);
        for (output, state) in drawings.take(drawing) {
            self.emit(match state {
                Some(reason) => SurfaceEvent::WindowPause { output, reason },
                None => SurfaceEvent::Away {
                    output: Some(output),
                    away: true,
                },
            });
        }
    }

    /// Plasma se fue o volvió. Si se cae, el complemento no alcanza a despedirse: sin esto, una
    /// pausa quedaría abierta sumando tiempo.
    fn plasma_changed(&self, left: bool, came: bool) {
        let mut drawings = lock(&self.drawings);
        if left {
            drawings.close();
            self.emit(SurfaceEvent::Away {
                output: None,
                away: true,
            });
        }
        // Donde el complemento sabe avisar, se espera a que lo haga: Plasma tarda en abrir.
        if came && !self.told.load(Ordering::Relaxed) {
            self.emit(SurfaceEvent::Away {
                output: None,
                away: false,
            });
        }
    }

    fn expect(&self, output: &str) {
        self.update(|_, r| {
            r.expect(output);
            None
        });
    }

    fn forget(&self, output: &str) {
        self.update(|_, r| r.forget(output));
    }
}

/// Lo que el complemento llama por D-Bus. Solo se le hace caso a Plasma.
struct RulesInterface(Arc<Rules>);

#[zbus::interface(name = "net.decatron.MiraiShin.Windows")]
impl RulesInterface {
    async fn report(
        &self,
        text: String,
        #[zbus(header)] header: zbus::message::Header<'_>,
        #[zbus(connection)] bus: &zbus::Connection,
    ) -> zbus::fdo::Result<()> {
        let plasma = zbus::fdo::DBusProxy::new(bus)
            .await?
            .get_name_owner(PLASMA.try_into().map_err(zbus::Error::from)?)
            .await?;
        if header.sender() != Some(&*plasma) {
            return Err(zbus::fdo::Error::AccessDenied("only Plasma".into()));
        }
        let drawing = report::drawing(&text);
        let pause = drawing.is_some();
        if let Some(d) = drawing {
            self.0.draw(d);
        }
        if let Some((output, there)) = report::presence(&text) {
            if !there {
                self.0.update(|_, reports| reports.leave(&output));
            }
            self.0.emit(SurfaceEvent::Touched);
        } else if !pause {
            self.0.update(|token, reports| reports.take(&text, token));
        }
        Ok(())
    }
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

pub struct PlasmaSurface {
    watcher: OutputWatcher,
    dbus: Connection,
    frames_dir: PathBuf,
    /// En qué escritorios de Plasma está el nuestro, y qué tenían antes.
    desks: Desks,
    /// Monitores donde se eligió un fondo y se ve otra actividad: ahí también se pone.
    claimed: HashSet<String>,
    /// Archivo del cuadro que muestra cada monitor (se borra al cambiar o quitar).
    current: HashMap<String, PathBuf>,
    /// Monitores donde se pidió un video (solo a esos se les pregunta su estado).
    videos: HashSet<String>,
    /// Monitores con el video en pausa (fase 3).
    paused: HashSet<String>,
    /// Valor de `PauseWhen` (fase 3.3): el complemento pausa solo con esas ventanas encima.
    pause_when: String,
    /// Velocidad y brillo (fase 3.5); el límite de cuadros lo hace el daemon con una copia.
    playback: PlaybackSettings,
    counter: u64,
    /// Monitores donde está puesto nuestro complemento.
    ours: HashSet<String>,
    // ---- Reglas por app (fase 4.11)
    rules: Arc<Rules>,
    /// Por qué no puede haber reglas por app.
    no_rules: Option<&'static str>,
    /// Valor de `Notify`: distinto en cada arranque, para que el complemento avise todo de nuevo.
    notify: String,
}

impl PlasmaSurface {
    /// Instala o actualiza el complemento, comprueba que Plasma responde y lo ve, y empieza
    /// a seguir los monitores. Los cuadros se escriben en `frames_dir`, que Plasma debe
    /// poder leer (la carpeta de datos de la app lo es, también dentro de Flatpak).
    pub fn connect(events: EventSink, frames_dir: PathBuf) -> Result<Self, String> {
        let dbus = Connection::session().map_err(|_| "kde_plasma_unavailable".to_string())?;
        let dir = package::user_wallpapers_dir().ok_or("kde_plugin_install_failed")?;
        match package::install(&dir) {
            Ok(true) => tracing::info!("plasma add-on installed or updated"),
            Ok(false) => {}
            Err(_) => return Err("kde_plugin_install_failed".into()),
        }
        let known = eval(&dbus, &script::probe(package::plugin_name()))?;
        if known.trim() != "known" {
            // Plasma todavía no ve el complemento recién instalado.
            return Err("kde_plugin_needs_restart".into());
        }
        std::fs::create_dir_all(&frames_dir).map_err(|_| "kde_frames_dir_failed".to_string())?;
        let desks = Desks::load(frames_dir.join(STATE_FILE), package::plugin_id());
        let rules = Arc::new(Rules {
            events: Mutex::new(events),
            watch: Mutex::new(None),
            drawings: Mutex::default(),
            told: AtomicBool::new(false),
        });
        let shared = rules.clone();
        let watcher = OutputWatcher::connect(Box::new(move |e| {
            match &e {
                SurfaceEvent::OutputAdded(o) => shared.expect(&o.name),
                SurfaceEvent::OutputRemoved { name } => shared.forget(name),
                _ => {}
            }
            shared.emit(e);
        }))
        .map_err(|e| e.as_str().to_string())?;
        let mut surface = Self {
            watcher,
            dbus,
            frames_dir,
            desks,
            claimed: HashSet::new(),
            current: HashMap::new(),
            videos: HashSet::new(),
            paused: HashSet::new(),
            pause_when: script::pause_when(&PauseSettings::default()),
            playback: PlaybackSettings::default(),
            counter: 0,
            ours: HashSet::new(),
            rules,
            no_rules: None,
            notify: stamp().to_string(),
        };
        surface.forget_old_frames();
        surface.listen();
        surface.follow_plasma();
        Ok(surface)
    }

    /// Toma nuestro nombre en D-Bus, donde el complemento avisa las ventanas. Si no se puede, el
    /// resto sigue igual: solo faltan las reglas por app.
    fn listen(&mut self) {
        let version = eval(&self.dbus, script::VERSION)
            .ok()
            .and_then(|t| report::version(&t));
        // Si no se sabe la versión, se intenta: con una vieja, el complemento no contesta.
        if version.is_some_and(|v| v < report::RULES_SINCE) {
            self.no_rules = Some("rules_old_plasma");
            return;
        }
        let name = package::plugin_id();
        let taken = self
            .dbus
            .object_server()
            .at(RULES_PATH, RulesInterface(self.rules.clone()))
            .and_then(|_| {
                self.dbus
                    .request_name_with_flags(name, RequestNameFlags::DoNotQueue.into())
            });
        self.no_rules = match taken {
            Ok(_) => None,
            Err(e) => {
                tracing::warn!(error = %e, "could not take our name on D-Bus; no app rules");
                Some("rules_dbus_name")
            }
        };
        let told = self.no_rules.is_none();
        self.rules.told.store(told, Ordering::Relaxed);
    }

    /// Escucha cuándo Plasma se cierra y cuándo vuelve. No pregunta nunca: duerme hasta el aviso.
    fn follow_plasma(&self) {
        let bus = self.dbus.clone();
        let rules = self.rules.clone();
        let follow = move || -> zbus::Result<()> {
            let dbus = DBusProxy::new(&bus)?;
            for change in dbus.receive_name_owner_changed_with_args(&[(0, PLASMA)])? {
                let change = change.args()?;
                rules.plasma_changed(change.old_owner.is_some(), change.new_owner.is_some());
            }
            Ok(())
        };
        let started = std::thread::Builder::new()
            .name("plasma".into())
            .spawn(move || {
                if let Err(e) = follow() {
                    tracing::warn!(error = %e, "cannot tell when plasma closes");
                }
            });
        if started.is_err() {
            tracing::warn!("could not start the plasma thread");
        }
    }

    /// Lo que se le pide avisar al complemento ahora.
    fn asks(&self) -> [(&'static str, String); 2] {
        let notify = self.no_rules.map_or(self.notify.as_str(), |_| "");
        script::asks(&self.token(), notify)
    }

    /// Lo que va en `Rules` ahora.
    fn token(&self) -> String {
        lock(&self.rules.watch)
            .as_ref()
            .map(|(token, _)| token.clone())
            .unwrap_or_default()
    }

    fn output(&self, name: &str) -> Result<OutputInfo, SurfaceError> {
        self.watcher
            .outputs()
            .into_iter()
            .find(|o| o.name == name)
            .ok_or(SurfaceError::UnknownOutput)
    }

    /// Al arrancar, los PNG de una sesión anterior ya no se usan (se escriben nuevos).
    /// El que Plasma esté mostrando se borra recién cuando llegue el nuevo cuadro.
    fn forget_old_frames(&mut self) {
        let Ok(entries) = std::fs::read_dir(&self.frames_dir) else {
            return;
        };
        for e in entries.flatten() {
            let p = e.path();
            if p.extension().is_some_and(|x| x == "png") {
                let output = frame_output(&p);
                if let Some(o) = output {
                    // Se recuerda para borrarlo después de poner el siguiente.
                    if let Some(old) = self.current.insert(o, p.clone()) {
                        let _ = std::fs::remove_file(old);
                    }
                }
            }
        }
    }

    fn write_png(&mut self, output: &str, frame: &Frame) -> Result<PathBuf, SurfaceError> {
        self.counter += 1;
        let stamp = stamp();
        let path = self
            .frames_dir
            .join(format!("{}~{stamp}-{}.png", safe(output), self.counter));
        let tmp = path.with_extension("tmp");
        let file = std::fs::File::create(&tmp).map_err(|_| SurfaceError::Disconnected)?;
        let enc = PngEncoder::new_with_quality(
            BufWriter::new(file),
            CompressionType::Fast,
            FilterType::Adaptive,
        );
        enc.write_image(
            &frame.rgba,
            frame.size.width,
            frame.size.height,
            ExtendedColorType::Rgba8,
        )
        .map_err(|_| SurfaceError::Disconnected)?;
        std::fs::rename(&tmp, &path).map_err(|_| SurfaceError::Disconnected)?;
        Ok(path)
    }
}

impl Surface for PlasmaSurface {
    fn outputs(&self) -> Vec<OutputInfo> {
        self.watcher.outputs()
    }

    fn show(&mut self, output: &str, frame: Frame) -> Result<(), SurfaceError> {
        check_frame(&self.output(output)?, &frame)?;
        let path = self.write_png(output, &frame)?;
        drop(frame);
        let entries = script::image_entries(&script::file_url(&path), self.asks());
        match self.put(output, &entries) {
            Ok(()) => {
                self.videos.remove(output);
                self.paused.remove(output);
                if let Some(old) = self.current.insert(output.to_string(), path) {
                    let _ = std::fs::remove_file(old);
                }
                Ok(())
            }
            Err(e) => {
                let _ = std::fs::remove_file(&path);
                Err(e)
            }
        }
    }

    /// El video lo reproduce Plasma en el complemento (prueba 2.0): aquí solo se le pasa
    /// el archivo y el encuadre.
    fn show_video(
        &mut self,
        output: &str,
        video: &Path,
        mode: FitMode,
    ) -> Result<(), SurfaceError> {
        self.output(output)?;
        let entries = script::video_entries(
            &script::file_url(video),
            mode.as_str(),
            self.paused.contains(output),
            &self.pause_when,
            self.asks(),
            &self.playback,
        );
        self.put(output, &entries)?;
        self.videos.insert(output.to_string());
        // El PNG anterior ya no hace falta: el complemento suelta la imagen al ver el video.
        if let Some(old) = self.current.remove(output) {
            let _ = std::fs::remove_file(old);
        }
        Ok(())
    }

    /// El complemento deja su estado en la configuración (`Status`); se lee por D-Bus solo
    /// cuando alguien lo pide (`outputs`), no a cada rato.
    fn video_problem(&self, output: &str) -> Option<String> {
        if !self.videos.contains(output) {
            return None;
        }
        let reply = eval(
            &self.dbus,
            &script::read_status(output, package::plugin_id()),
        )
        .ok()?;
        script::parse_status(&reply)
    }

    /// El complemento pausa su reproductor al ver `Paused` (y deja de medir los cuadros).
    fn set_paused(&mut self, output: &str, paused: bool) -> Result<(), SurfaceError> {
        self.output(output)?;
        if !self.videos.contains(output) {
            return Ok(());
        }
        let value = script::paused_value(paused);
        let reply = eval(
            &self.dbus,
            &script::write(
                &self.desks.of([&output.to_string()]),
                None,
                &[("Paused", &value)],
                package::plugin_id(),
            ),
        );
        match reply.as_deref().map(str::trim) {
            Ok("ok:") => {
                if paused {
                    self.paused.insert(output.to_string());
                } else {
                    self.paused.remove(output);
                }
                Ok(())
            }
            other => {
                tracing::warn!(output = %output, reply = ?other, "plasma did not take the pause");
                Err(SurfaceError::UnknownOutput)
            }
        }
    }

    /// Velocidad y brillo en todos los monitores con video (el complemento los aplica al
    /// reproductor y al efecto de brillo). Los videos que se pongan después los traen.
    fn set_playback(&mut self, playback: &PlaybackSettings) -> Result<(), SurfaceError> {
        self.playback = *playback;
        self.write_all(&script::playback_entries(playback));
        Ok(())
    }

    fn fps_limit_by_copy(&self) -> bool {
        true
    }

    /// El complemento vuelve a decidir en el momento, también con el video ya puesto.
    fn set_window_rules(&mut self, settings: &PauseSettings) {
        self.pause_when = script::pause_when(settings);
        self.write_all(&[("PauseWhen", self.pause_when.clone())]);
    }

    fn window_support(&self) -> WindowSupport {
        WindowSupport {
            rules: self.no_rules,
            active: true,
            covering: true,
            hidden_counts: false,
        }
    }

    /// El complemento mira las ventanas solo mientras `Rules` tiene algo.
    fn watch_apps(&mut self, on: bool) -> Result<(), &'static str> {
        if self.no_rules == Some("rules_dbus_name") {
            // Pudo quedar libre: por ejemplo, era del servicio anterior, que se estaba cerrando.
            self.listen();
            if self.no_rules.is_none() {
                self.write_to(&self.ours, &self.asks());
            }
        }
        let on = on && self.no_rules.is_none();
        let watching = lock(&self.rules.watch).is_some();
        if on != watching {
            // Distinto cada vez: así el complemento manda todo de nuevo, también si el servicio
            // se cayó y volvió.
            let token = on.then(|| stamp().to_string());
            *lock(&self.rules.watch) = token.map(|t| (t, Reports::default()));
            self.write_to(&self.ours, &[("Rules", self.token())]);
        }
        match self.no_rules {
            Some(code) => Err(code),
            None if on && !self.on_screen() => Err("apps_need_wallpaper"),
            None => Ok(()),
        }
    }

    /// `Paused` queda guardado en Plasma: sin quitarlo, el video seguiría congelado sin nadie que
    /// lo reanude.
    fn release(&mut self) {
        if !self.plasma_is_open() {
            return;
        }
        let _ = self.watch_apps(false);
        self.write_to(&self.ours, &[("Notify", String::new())]);
        for output in self.paused.clone() {
            let _ = self.set_paused(&output, false);
        }
    }

    /// Lo decide el complemento (Windows.qml) y lo deja en `Covered`.
    fn window_pause(&self, output: &str) -> Option<PauseReason> {
        let reply = eval(
            &self.dbus,
            &script::read_covered(output, package::plugin_id()),
        )
        .ok()?;
        script::parse_covered(&reply)
    }

    fn window_time_problem(&self, output: &str) -> Option<&'static str> {
        match self.no_rules {
            Some("rules_old_plasma") => Some("time_old_plasma"),
            Some(_) => Some("time_dbus_name"),
            // Plasma sigue usando el complemento de antes hasta que se vuelve a abrir.
            None if !lock(&self.rules.drawings).knows(output) => Some("time_old_addon"),
            None => None,
        }
    }

    /// El complemento avisa al irse, pero también se va al cerrar la sesión o pasar a otra actividad:
    /// decide lo que diga Plasma, y si no contesta no se sabe.
    fn still_ours(&mut self, output: &str) -> Option<bool> {
        if !self.plasma_is_open() {
            return None;
        }
        let view = self.view(output)?;
        Some(!self.desks.see(output, &view)?.is_empty())
    }

    fn claim(&mut self, output: &str) -> bool {
        let hidden = self
            .view(output)
            .is_some_and(|v| !v.shows(package::plugin_id()));
        if hidden {
            self.claimed.insert(output.to_string());
        }
        hidden
    }

    fn let_go(&mut self, output: &str) {
        self.videos.remove(output);
        self.paused.remove(output);
        self.ours.remove(output);
        self.desks.forget(output);
        self.rules.forget(output);
        if let Some(old) = self.current.remove(output) {
            let _ = std::fs::remove_file(old);
        }
    }

    fn clear(&mut self, output: &str) -> Result<(), SurfaceError> {
        self.videos.remove(output);
        self.paused.remove(output);
        self.ours.remove(output);
        if let Some(view) = self.view(output) {
            let kinds = self.desks.restore(output, &view);
            let reply = eval(&self.dbus, &script::restore(&kinds, package::plugin_id()));
            if reply.as_deref().map(str::trim) == Ok("ok:") {
                self.desks.forget(output);
            }
        }
        self.rules.forget(output);
        if let Some(old) = self.current.remove(output) {
            let _ = std::fs::remove_file(old);
        }
        Ok(())
    }
}

impl PlasmaSurface {
    /// Si Plasma ya se cerró (al salir de la sesión), llamarlo lo volvería a abrir.
    fn plasma_is_open(&self) -> bool {
        DBusProxy::new(&self.dbus)
            .and_then(|d| Ok(d.name_has_owner(PLASMA.try_into()?)?))
            .unwrap_or(false)
    }

    fn view(&self, output: &str) -> Option<View> {
        View::parse(&eval(&self.dbus, &script::view(output)).ok()?)
    }

    /// ¿Algún monitor conectado tiene nuestro fondo? Si no, nadie avisa las ventanas.
    fn on_screen(&self) -> bool {
        let outputs = self.watcher.outputs();
        outputs.iter().any(|o| self.ours.contains(&o.name))
    }

    /// Escribe esas claves en todos los monitores con video.
    fn write_all(&self, entries: &[(&str, String)]) {
        self.write_to(&self.videos, entries);
    }

    fn write_to(&self, outputs: &HashSet<String>, entries: &[(&str, String)]) {
        let entries: Vec<(&str, &str)> = entries.iter().map(|(k, v)| (*k, v.as_str())).collect();
        let ids = self.desks.of(outputs);
        if ids.is_empty() {
            return;
        }
        let reply = eval(
            &self.dbus,
            &script::write(&ids, None, &entries, package::plugin_id()),
        );
        if reply.as_deref().map(str::trim) != Ok("ok:") {
            tracing::warn!(reply = ?reply, "plasma did not take the settings");
        }
    }

    /// Pone esa configuración donde ya está nuestro complemento en `output`, aunque sea en otra
    /// actividad. Si no está, lo pone en el escritorio que se ve.
    fn put(&mut self, output: &str, entries: &[(&str, String)]) -> Result<(), SurfaceError> {
        self.rules.expect(output);
        let Some(view) = self.view(output) else {
            tracing::warn!(output = %output, "plasma has no desktop there");
            return Err(SurfaceError::UnknownOutput);
        };
        let mut ids = self
            .desks
            .see(output, &view)
            .ok_or(SurfaceError::UnknownOutput)?;
        // Donde ya lo pusimos no se vuelve a tomar la pantalla: alguien pudo poner otro.
        let fresh = ids.is_empty() && !self.ours.contains(output);
        let take = (self.claimed.remove(output) || fresh).then(|| view.now());
        ids.extend(take);
        let entries: Vec<(&str, &str)> = entries.iter().map(|(k, v)| (*k, v.as_str())).collect();
        let reply = eval(
            &self.dbus,
            &script::write(&ids, take, &entries, package::plugin_id()),
        );
        if reply.as_deref().map(str::trim) != Ok("ok:") {
            tracing::warn!(output = %output, reply = ?reply, "plasma did not take the wallpaper");
            return Err(SurfaceError::UnknownOutput);
        }
        self.ours.insert(output.to_string());
        self.desks.placed(output, &ids);
        Ok(())
    }
}

/// La hora en milisegundos, para nombres que no se repiten.
fn stamp() -> u128 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or_default()
}

/// Corre un guion en Plasma y devuelve lo que imprimió.
fn eval(dbus: &Connection, js: &str) -> Result<String, String> {
    let reply = dbus
        .call_method(
            Some(PLASMA),
            "/PlasmaShell",
            Some("org.kde.PlasmaShell"),
            "evaluateScript",
            &(js,),
        )
        .map_err(|_| "kde_plasma_unavailable".to_string())?;
    reply
        .body()
        .deserialize::<String>()
        .map_err(|_| "kde_script_failed".to_string())
}

/// Nombre de monitor apto para un archivo.
fn safe(name: &str) -> String {
    name.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect()
}

/// Monitor de un archivo de cuadro (`DP-1~123-4.png` → `DP-1`).
fn frame_output(path: &Path) -> Option<String> {
    let name = path.file_name()?.to_str()?;
    name.split_once('~').map(|(o, _)| o.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nombres_de_archivo() {
        assert_eq!(safe("DP-1"), "DP-1");
        assert_eq!(safe("../x y"), "___x_y");
        assert_eq!(
            frame_output(Path::new("/a/Virtual-1~17-3.png")),
            Some("Virtual-1".into())
        );
        assert_eq!(frame_output(Path::new("/a/state.json")), None);
    }
}
