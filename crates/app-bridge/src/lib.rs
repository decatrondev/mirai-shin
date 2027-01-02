//! Conexión de la app con el daemon (fase 4.1).
//!
//! Una sola tarea es dueña de la conexión: se conecta, saluda, pasa los pedidos de la
//! interfaz y reenvía los avisos del daemon. Si el daemon no está o se cierra, lo dice
//! (`State::Off`) y vuelve a intentar sola. Aquí no hay ventana ni Tauri: así se prueba en el
//! CI de siempre.

mod launch;
pub mod single;

pub use launch::{app_path, daemon_path, open_url, start_app, start_daemon, LaunchError};

use miraishin_ipc::{methods, CallError, Client, Endpoint, Event, HelloResult, PROTOCOL_VERSION};
use serde::Serialize;
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::{mpsc, oneshot};

/// El daemon no está corriendo (o se cortó la conexión a mitad de un pedido).
pub const DAEMON_OFF: &str = "daemon_off";
/// El daemon no respondió a tiempo.
pub const DAEMON_TIMEOUT: &str = "daemon_timeout";
/// La interfaz pidió algo que no está en `ALLOWED`.
pub const NOT_ALLOWED: &str = "not_allowed";

/// La base de la biblioteca: la misma ruta que `miraishin_store::Paths`, sin traer SQLite a la app.
fn library_file() -> Option<std::path::PathBuf> {
    let app = &miraishin_brand::get().app_id;
    Some(dirs::data_dir()?.join(app).join("library.db"))
}

/// Nadie usó la app en este equipo: no hay biblioteca. No se abre, solo se mira si está.
pub fn first_time() -> bool {
    library_file().is_some_and(|f| !f.exists())
}

/// Lo que la interfaz puede pedir. Cada paso de la fase 4 agrega lo suyo.
pub const ALLOWED: &[&str] = &[
    methods::STATUS,
    methods::LIBRARY_LIST,
    methods::LIBRARY_RESCAN,
    methods::LIBRARY_IMPORT,
    methods::LIBRARY_LOOK,
    methods::LIBRARY_IMPORTS,
    methods::LIBRARY_CANCEL,
    methods::LIBRARY_MARK,
    methods::LIBRARY_REMOVE,
    methods::LIBRARY_THUMBNAIL,
    methods::OUTPUTS_LIST,
    methods::WALLPAPER_SET,
    methods::WALLPAPER_CLEAR,
    methods::WALLPAPER_MODE,
    methods::WALLPAPER_RESTORE,
    methods::PLAYBACK_SET,
    methods::PAUSE_SET,
    methods::APPS_LIST,
    methods::SETTINGS_SET,
    methods::FOLDER_SET,
    methods::AUTOSTART_SET,
    methods::LOGS_OPEN,
    methods::SYSTEM_LOOK,
    methods::LIBRARY_EXAMPLE,
    methods::PLAYLISTS_LIST,
    methods::PLAYLISTS_CREATE,
    methods::PLAYLISTS_UPDATE,
    methods::PLAYLISTS_ADD,
    methods::PLAYLISTS_DELETE,
    methods::PLAYLISTS_PLAY,
    methods::PLAYLISTS_STOP,
    methods::PLAYLISTS_NEXT,
    methods::STATS_WATCH,
];

/// Lo que se puede importar: para el filtro del selector de archivos.
pub const IMPORT_EXTENSIONS: &[&str] = &["mp4", "webm", "mkv", "png", "jpg", "jpeg", "webp"];

/// Estado de la conexión, tal como lo lee la interfaz.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum State {
    /// Primer intento, todavía sin respuesta.
    Connecting,
    On {
        version: String,
    },
    /// No está corriendo. No es una falla.
    Off,
    /// Habla otra versión del protocolo: hay que actualizar la app o el daemon.
    Incompatible {
        version: String,
    },
}

/// Lo que el puente le cuenta a la interfaz.
#[derive(Debug, Clone, PartialEq)]
pub enum Notice {
    State(State),
    /// Aviso del daemon (`library_changed`, `outputs_changed`).
    Event(Event),
}

/// Esperas entre intentos y para una respuesta. En las pruebas van más cortas.
#[derive(Debug, Clone, Copy)]
pub struct Timing {
    pub retry_min: Duration,
    pub retry_max: Duration,
    pub answer: Duration,
}

impl Default for Timing {
    fn default() -> Self {
        Self {
            retry_min: Duration::from_millis(500),
            retry_max: Duration::from_secs(5),
            answer: Duration::from_secs(15),
        }
    }
}

impl Timing {
    /// Cuánto esperar antes del intento siguiente: el doble cada vez, hasta el tope.
    fn next(&self, wait: Duration) -> Duration {
        (wait * 2).clamp(self.retry_min, self.retry_max)
    }
}

enum Ask {
    Call {
        method: String,
        params: Value,
        reply: oneshot::Sender<Result<Value, String>>,
    },
    /// Intentar ya, sin esperar el turno (al volver a la ventana o al encender el daemon).
    Retry,
}

/// Lado de la interfaz. Se puede clonar; la tarea termina cuando se sueltan todas las copias.
#[derive(Clone)]
pub struct Bridge {
    asks: mpsc::Sender<Ask>,
    state: Arc<Mutex<State>>,
}

impl Bridge {
    /// Arma el puente y la tarea que hay que correr (`tokio::spawn` o la de Tauri).
    pub fn new(
        endpoint: Endpoint,
        timing: Timing,
        notify: impl Fn(Notice) + Send + Sync + 'static,
    ) -> (Self, impl std::future::Future<Output = ()> + Send) {
        let (asks, rx) = mpsc::channel(32);
        let state = Arc::new(Mutex::new(State::Connecting));
        let link = Link {
            endpoint,
            timing,
            state: state.clone(),
            notify: Box::new(notify),
        };
        (Self { asks, state }, link.run(rx))
    }

    pub fn state(&self) -> State {
        lock(&self.state).clone()
    }

    pub async fn retry(&self) {
        let _ = self.asks.send(Ask::Retry).await;
    }

    /// Le pide algo al daemon. El error es un código, nunca un mensaje interno.
    pub async fn call(&self, method: &str, params: Value) -> Result<Value, String> {
        if !ALLOWED.contains(&method) {
            return Err(NOT_ALLOWED.into());
        }
        let (reply, answer) = oneshot::channel();
        let ask = Ask::Call {
            method: method.to_string(),
            params,
            reply,
        };
        self.asks.send(ask).await.map_err(|_| DAEMON_OFF)?;
        answer.await.unwrap_or_else(|_| Err(DAEMON_OFF.into()))
    }
}

fn lock(state: &Mutex<State>) -> std::sync::MutexGuard<'_, State> {
    state.lock().unwrap_or_else(|e| e.into_inner())
}

struct Link {
    endpoint: Endpoint,
    timing: Timing,
    state: Arc<Mutex<State>>,
    notify: Box<dyn Fn(Notice) + Send + Sync>,
}

/// Por qué terminó una espera.
enum Pause {
    Over,
    Retry,
    AppClosed,
}

/// Por qué terminó una conexión.
enum End {
    Lost,
    /// Se soltaron todos los `Bridge`: la app se cierra.
    AppClosed,
}

impl Link {
    /// Guarda el estado y avisa solo si cambió.
    fn set(&self, new: State) {
        {
            let mut current = lock(&self.state);
            if *current == new {
                return;
            }
            *current = new.clone();
        }
        (self.notify)(Notice::State(new));
    }

    async fn run(self, mut asks: mpsc::Receiver<Ask>) {
        let mut wait = Duration::ZERO;
        loop {
            match self.open().await {
                Ok((client, version)) => {
                    wait = Duration::ZERO;
                    self.set(State::On { version });
                    if matches!(self.serve(client, &mut asks).await, End::AppClosed) {
                        return;
                    }
                    self.set(State::Off);
                }
                Err(state) => self.set(state),
            }
            wait = self.timing.next(wait);
            match self.pause(wait, &mut asks).await {
                Pause::Over => {}
                // Se acaba de encender el daemon: se vuelve a insistir seguido.
                Pause::Retry => wait = Duration::ZERO,
                Pause::AppClosed => return,
            }
        }
    }

    async fn open(&self) -> Result<(Client, String), State> {
        let hello = async {
            let mut client = Client::connect(&self.endpoint).await?;
            let params = json!({ "protocol": PROTOCOL_VERSION, "client": "app" });
            let answer = client.call(methods::HELLO, params).await?;
            Ok::<_, CallError>((client, answer))
        };
        let Ok(Ok((client, answer))) = tokio::time::timeout(self.timing.answer, hello).await else {
            return Err(State::Off);
        };
        let hello: HelloResult = serde_json::from_value(answer).unwrap_or_default();
        if hello.protocol != PROTOCOL_VERSION {
            return Err(State::Incompatible {
                version: hello.daemon_version,
            });
        }
        Ok((client, hello.daemon_version))
    }

    async fn serve(&self, mut client: Client, asks: &mut mpsc::Receiver<Ask>) -> End {
        loop {
            tokio::select! {
                ask = asks.recv() => match ask {
                    None => return End::AppClosed,
                    Some(Ask::Retry) => {}
                    Some(Ask::Call { method, params, reply }) => {
                        let answer =
                            tokio::time::timeout(self.timing.answer, client.call(&method, params)).await;
                        let (result, lost) = match answer {
                            Ok(Ok(v)) => (Ok(v), false),
                            Ok(Err(CallError::Rpc(e))) => (Err(e.code), false),
                            Ok(Err(_)) => (Err(DAEMON_OFF.to_string()), true),
                            // La respuesta tardía se mezclaría con la siguiente: se corta.
                            Err(_) => (Err(DAEMON_TIMEOUT.to_string()), true),
                        };
                        let _ = reply.send(result);
                        if lost {
                            return End::Lost;
                        }
                    }
                },
                event = client.next_event() => match event {
                    Ok(e) => (self.notify)(Notice::Event(e)),
                    Err(_) => return End::Lost,
                },
            }
        }
    }

    /// Espera antes de reintentar. Lo que se pida mientras tanto se responde enseguida con
    /// `daemon_off`.
    async fn pause(&self, wait: Duration, asks: &mut mpsc::Receiver<Ask>) -> Pause {
        let sleep = tokio::time::sleep(wait);
        tokio::pin!(sleep);
        loop {
            tokio::select! {
                _ = &mut sleep => return Pause::Over,
                ask = asks.recv() => match ask {
                    None => return Pause::AppClosed,
                    Some(Ask::Retry) => return Pause::Retry,
                    Some(Ask::Call { reply, .. }) => {
                        let _ = reply.send(Err(DAEMON_OFF.into()));
                    }
                },
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mira_la_misma_biblioteca_que_el_daemon() {
        let theirs = miraishin_store::Paths::system().map(|p| p.library_db());
        assert_eq!(library_file(), theirs);
    }

    #[test]
    fn se_puede_importar_lo_mismo_que_acepta_el_daemon() {
        use miraishin_core::manifest;
        let mut known = [manifest::VIDEO_EXTENSIONS, manifest::IMAGE_EXTENSIONS].concat();
        let mut ours = IMPORT_EXTENSIONS.to_vec();
        known.sort();
        ours.sort();
        assert_eq!(ours, known);
    }

    /// Todo el código de la interfaz, menos los datos de ejemplo, que no pasan por aquí.
    fn app_code(dir: &std::path::Path, out: &mut String) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            let ext = path.extension().and_then(|e| e.to_str());
            if path.is_dir() {
                app_code(&path, out);
            } else if matches!(ext, Some("ts" | "tsx")) && !path.ends_with("demo.ts") {
                out.push_str(&std::fs::read_to_string(&path).unwrap());
            }
        }
    }

    /// Un botón que pide algo sin permiso da error en la app real, y en la de ejemplo no se nota.
    #[test]
    fn la_interfaz_tiene_permiso_para_todo_lo_que_pide() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let mut app = String::new();
        app_code(&root.join("apps/app/src"), &mut app);
        let protocol = std::fs::read_to_string(root.join("crates/ipc/src/protocol.rs")).unwrap();
        let methods = protocol.split_once("pub mod methods {").unwrap().1;
        let asked: Vec<&str> = methods
            .split_once("\n}")
            .unwrap()
            .0
            .lines()
            .filter_map(|l| l.trim().strip_prefix("pub const ")?.split('"').nth(1))
            .filter(|m| app.contains(&format!("'{m}'")))
            .collect();
        assert!(asked.contains(&methods::PLAYLISTS_NEXT), "{asked:?}");
        assert!(asked.len() > 20, "{asked:?}");
        let missing: Vec<_> = asked.iter().filter(|m| !ALLOWED.contains(m)).collect();
        assert!(missing.is_empty(), "falta en ALLOWED: {missing:?}");
    }

    #[test]
    fn la_espera_crece_hasta_el_tope() {
        let t = Timing::default();
        let mut wait = Duration::ZERO;
        let mut seen = Vec::new();
        for _ in 0..6 {
            wait = t.next(wait);
            seen.push(wait.as_millis());
        }
        assert_eq!(seen, [500, 1000, 2000, 4000, 5000, 5000]);
    }

    #[test]
    fn el_estado_viaja_como_lo_lee_la_interfaz() {
        let on = State::On {
            version: "0.1.0".into(),
        };
        assert_eq!(
            serde_json::to_value(on).unwrap(),
            json!({ "state": "on", "version": "0.1.0" })
        );
        assert_eq!(
            serde_json::to_value(State::Off).unwrap(),
            json!({ "state": "off" })
        );
    }
}
