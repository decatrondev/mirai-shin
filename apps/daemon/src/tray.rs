//! El icono de la bandeja (fase 4.10) es otro programa, `miraishin-tray`: lo abre el daemon y se
//! cierra con él. Aquí se abre, se sabe si se ve y se le dice cuándo sobra.

use miraishin_ipc::{codes, events, Event, TrayInfo, TrayReportParams};
use serde_json::json;
use std::path::PathBuf;
use std::process::{Child, Stdio};
use std::sync::{Arc, Mutex};
use tokio::sync::broadcast;

/// El icono que está en la misma carpeta que el daemon. No se busca en `PATH`.
pub fn own_program() -> PathBuf {
    let dir = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(PathBuf::from))
        .unwrap_or_default();
    dir.join(format!("miraishin-tray{}", std::env::consts::EXE_SUFFIX))
}

#[derive(Default)]
struct State {
    wanted: bool,
    running: bool,
    problem: Option<&'static str>,
}

#[derive(Clone)]
pub struct Tray {
    program: PathBuf,
    /// Distinto en cada daemon: si uno se cae y se abre otro, el icono del primero se cierra.
    token: String,
    state: Arc<Mutex<State>>,
    events: broadcast::Sender<Event>,
}

impl Tray {
    pub fn new(program: PathBuf, events: broadcast::Sender<Event>) -> Self {
        let started = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or_default();
        Self {
            program,
            token: format!("{}-{started}", std::process::id()),
            state: Arc::default(),
            events,
        }
    }

    pub fn info(&self) -> TrayInfo {
        let s = self.lock();
        TrayInfo {
            on: s.wanted,
            problem: s.problem.filter(|_| s.wanted).map(Into::into),
        }
    }

    /// Lo muestra o lo quita. Al quitarlo no se corta el programa: lee el ajuste y se cierra
    /// solo, porque en Windows, si se lo corta, el icono queda pintado.
    pub fn set(&self, on: bool) {
        let mut s = self.lock();
        s.wanted = on;
        if on && !s.running {
            self.open(&mut s);
        }
    }

    /// El daemon se apaga: el icono se cierra con el aviso `stopping` y no se abre otro.
    pub fn stop(&self) {
        self.lock().wanted = false;
    }

    /// Lo que dice el icono. Devuelve si se tiene que quedar.
    pub fn report(&self, p: &TrayReportParams) -> bool {
        let changed = {
            let mut s = self.lock();
            if p.token != self.token || !s.wanted {
                return false;
            }
            let problem = (!p.visible).then_some(codes::TRAY_NO_HOST);
            std::mem::replace(&mut s.problem, problem) != problem
        };
        if changed {
            self.announce();
        }
        true
    }

    fn open(&self, s: &mut State) {
        s.problem = None;
        if !self.program.is_file() {
            tracing::warn!("the tray icon program is not next to the daemon");
            s.problem = Some(codes::TRAY_MISSING);
            return;
        }
        let child = crate::quiet_command(&self.program)
            .arg(&self.token)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn();
        match child {
            Ok(child) => {
                s.running = true;
                let tray = self.clone();
                std::thread::spawn(move || tray.wait(child));
            }
            Err(e) => {
                tracing::warn!(error = %e, "could not open the tray icon");
                s.problem = Some(codes::TRAY_FAILED);
            }
        }
    }

    fn wait(&self, mut child: Child) {
        let clean = child.wait().is_ok_and(|status| status.success());
        {
            let mut s = self.lock();
            s.running = false;
            if !s.wanted {
                return;
            }
            if clean {
                // Se estaba cerrando porque se había quitado, y se volvió a pedir.
                self.open(&mut s);
            } else {
                tracing::warn!("the tray icon closed by itself");
                s.problem = Some(codes::TRAY_FAILED);
            }
        }
        self.announce();
    }

    fn announce(&self) {
        let _ = self
            .events
            .send(Event::new(events::SETTINGS_CHANGED, json!({})));
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|p| p.into_inner())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sin_el_programa_se_dice() {
        let dir = tempfile::tempdir().unwrap();
        let (events, _) = broadcast::channel(4);
        let tray = Tray::new(dir.path().join("no-está"), events);
        assert_eq!(tray.info(), TrayInfo::default());
        tray.set(true);
        let info = tray.info();
        assert!(info.on);
        assert_eq!(info.problem.as_deref(), Some(codes::TRAY_MISSING));
        tray.set(false);
        assert_eq!(tray.info(), TrayInfo::default());
    }

    /// Un icono que se cierra bien se vuelve a abrir si hace falta, pero no al apagar.
    #[test]
    fn al_apagar_no_se_abre_otro() {
        let (events, _) = broadcast::channel(4);
        // Cualquier programa que termine bien y sin mostrar nada: este mismo, sin pruebas.
        let done = || {
            crate::quiet_command(&std::env::current_exe().unwrap())
                .args(["--exact", "ninguna"])
                .stdout(Stdio::null())
                .spawn()
                .unwrap()
        };
        let tray = Tray::new(PathBuf::from("no-está"), events);
        tray.lock().wanted = true;
        tray.wait(done());
        assert_eq!(tray.lock().problem, Some(codes::TRAY_MISSING), "se intentó");
        tray.lock().problem = None;
        tray.stop();
        tray.wait(done());
        assert_eq!(tray.lock().problem, None);
    }

    #[test]
    fn solo_se_queda_el_icono_de_este_daemon() {
        let (events, mut heard) = broadcast::channel(4);
        let tray = Tray::new(PathBuf::from("no-está"), events);
        let report = |token: &str, visible| {
            tray.report(&TrayReportParams {
                token: token.into(),
                visible,
            })
        };
        assert!(!report(&tray.token, true));
        tray.lock().wanted = true;
        assert!(!report("otro", true));
        assert!(report(&tray.token, false));
        assert_eq!(tray.info().problem.as_deref(), Some(codes::TRAY_NO_HOST));
        assert_eq!(heard.try_recv().unwrap().event, events::SETTINGS_CHANGED);
        // Decir lo mismo no vuelve a avisar.
        assert!(report(&tray.token, false));
        assert!(heard.try_recv().is_err());
        assert!(report(&tray.token, true));
        assert_eq!(tray.info().problem, None);
        tray.stop();
        assert!(!report(&tray.token, true));
    }
}
