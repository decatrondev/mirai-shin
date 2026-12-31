//! La conexión con el daemon. Espera sus avisos: no pregunta cada cierto tiempo.

use crate::menu::{Ask, Known};
use miraishin_ipc::{
    events, methods, CallError, Client, Endpoint, OutputsList, PlaylistsList, StatusResult,
    TrayReportResult, PROTOCOL_VERSION,
};
use serde_json::{json, Value};
use std::time::Duration;
use tokio::sync::{mpsc, watch};
use tokio::time::Instant;

const RETRY: Duration = Duration::from_millis(500);

/// Por qué se cierra el icono.
#[derive(Debug, PartialEq, Eq)]
pub enum End {
    /// Lo pidió la persona o el daemon.
    Asked,
    /// El daemon dejó de contestar.
    Lost,
}

pub struct Link<F> {
    pub endpoint: Endpoint,
    /// Lo que dio el daemon al abrir este icono.
    pub token: String,
    /// Cuánto se insiste si la conexión se corta.
    pub patience: Duration,
    pub asks: mpsc::UnboundedReceiver<Ask>,
    /// Si el escritorio muestra el icono. `None`: todavía no se sabe.
    pub visible: watch::Receiver<Option<bool>>,
    /// Cambió lo que dice el menú.
    pub show: F,
}

impl<F: FnMut(&Known)> Link<F> {
    pub async fn run(mut self, mut known: Known) -> End {
        let mut since = Instant::now();
        loop {
            let mut ready = false;
            if let Ok(end) = self.session(&mut known, &mut ready).await {
                return end;
            }
            if ready {
                since = Instant::now();
                known.outputs = OutputsList::default();
                known.next = false;
                (self.show)(&known);
            }
            if since.elapsed() >= self.patience {
                return End::Lost;
            }
            // Mientras no hay daemon, lo único que se puede pedir es salir.
            let wait = tokio::time::sleep(RETRY);
            tokio::pin!(wait);
            loop {
                tokio::select! {
                    _ = &mut wait => break,
                    ask = self.asks.recv() => match ask {
                        Some(Ask::Quit) | None => return End::Asked,
                        Some(_) => {}
                    },
                }
            }
        }
    }

    /// Una conexión, hasta que se corta. `ready`: llegó a leer cómo está todo.
    async fn session(&mut self, known: &mut Known, ready: &mut bool) -> Result<End, CallError> {
        let client = &mut Client::connect(&self.endpoint).await?;
        let hello = json!({ "protocol": PROTOCOL_VERSION, "client": "tray" });
        client.call(methods::HELLO, hello).await?;
        self.visible.mark_changed();
        if !read_settings(client, known).await? {
            return Ok(End::Asked);
        }
        read_outputs(client, known).await?;
        (self.show)(known);
        *ready = true;
        loop {
            tokio::select! {
                ask = self.asks.recv() => {
                    let Some(ask) = ask else { return Ok(End::Asked) };
                    let quit = ask == Ask::Quit;
                    let done = match ask {
                        Ask::Open(_) => continue,
                        Ask::Pause => client.call(methods::PLAYBACK_PAUSE, Value::Null).await,
                        Ask::Resume => client.call(methods::PLAYBACK_RESUME, Value::Null).await,
                        Ask::Next => client.call(methods::PLAYLISTS_NEXT, Value::Null).await,
                        Ask::Quit => client.call(methods::SHUTDOWN, json!({ "clear": true })).await,
                    };
                    if quit {
                        return Ok(End::Asked);
                    }
                    match done {
                        // No hay otro fondo en la lista, por ejemplo: el menú ya dice cómo está.
                        Ok(_) | Err(CallError::Rpc(_)) => {}
                        Err(e) => return Err(e),
                    }
                }
                changed = self.visible.changed() => {
                    if changed.is_err() {
                        return Ok(End::Asked);
                    }
                    let now = *self.visible.borrow_and_update();
                    if let Some(visible) = now {
                        let report = json!({ "token": self.token, "visible": visible });
                        let answer = client.call(methods::TRAY_REPORT, report).await?;
                        let answer: TrayReportResult = serde_json::from_value(answer).unwrap_or_default();
                        if !answer.stay {
                            return Ok(End::Asked);
                        }
                    }
                }
                event = client.next_event() => {
                    let event = event?;
                    match event.event.as_str() {
                        events::STOPPING => return Ok(End::Asked),
                        events::OUTPUTS_CHANGED => {
                            known.outputs = serde_json::from_value(event.data).unwrap_or_default();
                        }
                        // Empezar o dejar de usar una lista no siempre cambia lo que se ve.
                        events::PLAYLISTS_CHANGED => read_outputs(client, known).await?,
                        events::SETTINGS_CHANGED => {
                            if !read_settings(client, known).await? {
                                return Ok(End::Asked);
                            }
                        }
                        _ => continue,
                    }
                    (self.show)(known);
                }
            }
        }
    }
}

/// Lee el idioma. Devuelve si todavía se quiere el icono.
async fn read_settings(client: &mut Client, known: &mut Known) -> Result<bool, CallError> {
    let status = client.call(methods::STATUS, Value::Null).await?;
    let status: StatusResult = serde_json::from_value(status).unwrap_or_default();
    known.read_language(&status);
    let tray = status.settings.and_then(|s| s.tray);
    Ok(tray.is_some_and(|t| t.on))
}

async fn read_outputs(client: &mut Client, known: &mut Known) -> Result<(), CallError> {
    let list = client.call(methods::OUTPUTS_LIST, Value::Null).await?;
    known.outputs = serde_json::from_value(list).unwrap_or_default();
    let lists = client.call(methods::PLAYLISTS_LIST, Value::Null).await?;
    let lists: PlaylistsList = serde_json::from_value(lists).unwrap_or_default();
    known.next = lists.items.iter().flat_map(|l| &l.uses).any(|u| u.can_next);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use miraishin_ipc::{serve, Event, Handler, HandlerFuture, Listener};
    use std::sync::{Arc, Mutex};
    use tokio::sync::broadcast;

    /// Un daemon de mentira: anota lo que le piden.
    struct Fake {
        calls: Arc<Mutex<Vec<String>>>,
        tray_on: Arc<Mutex<bool>>,
    }

    impl Handler for Fake {
        fn handle(&self, method: String, params: Value) -> HandlerFuture<'_> {
            Box::pin(async move {
                let extra = match method.as_str() {
                    methods::SHUTDOWN => format!(" {params}"),
                    _ => String::new(),
                };
                self.calls.lock().unwrap().push(format!("{method}{extra}"));
                Ok(match method.as_str() {
                    methods::STATUS => json!({ "settings": {
                        "language": "es", "tray": { "on": *self.tray_on.lock().unwrap() } } }),
                    methods::OUTPUTS_LIST => json!({ "items": [{ "name": "A", "video": true }] }),
                    methods::PLAYLISTS_LIST => {
                        json!({ "items": [{ "id": 1, "uses": [{ "can_next": true }] }] })
                    }
                    methods::TRAY_REPORT => json!({ "stay": params["token"] == "bueno" }),
                    _ => Value::Null,
                })
            })
        }
    }

    struct Setup {
        _dir: tempfile::TempDir,
        calls: Arc<Mutex<Vec<String>>>,
        tray_on: Arc<Mutex<bool>>,
        events: broadcast::Sender<Event>,
        asks: mpsc::UnboundedSender<Ask>,
        _visible: watch::Sender<Option<bool>>,
        shown: Arc<Mutex<Vec<Known>>>,
        icon: tokio::task::JoinHandle<End>,
    }

    async fn start(token: &str) -> Setup {
        let dir = tempfile::tempdir().unwrap();
        #[cfg(unix)]
        let endpoint = Endpoint::Unix(dir.path().join("d.sock"));
        #[cfg(windows)]
        let endpoint = Endpoint::Pipe(format!(
            r"\\.\pipe\miraishin-tray-test-{}",
            dir.path().file_name().unwrap().to_string_lossy()
        ));
        let (calls, tray_on) = (Arc::default(), Arc::new(Mutex::new(true)));
        let fake = Fake {
            calls: Arc::clone(&calls),
            tray_on: tray_on.clone(),
        };
        let listener = Listener::bind(&endpoint).await.unwrap();
        let (events, _) = broadcast::channel(8);
        tokio::spawn(serve(
            listener,
            Arc::new(fake),
            events.clone(),
            std::future::pending(),
        ));
        let (asks, asked) = mpsc::unbounded_channel();
        let (_visible, visible) = watch::channel(Some(true));
        let shown = Arc::new(Mutex::new(Vec::new()));
        let seen = shown.clone();
        let link = Link {
            endpoint,
            token: token.into(),
            patience: Duration::from_millis(600),
            asks: asked,
            visible,
            show: move |k: &Known| seen.lock().unwrap().push(k.clone()),
        };
        Setup {
            _dir: dir,
            calls,
            tray_on,
            events,
            asks,
            _visible,
            shown,
            icon: tokio::spawn(link.run(Known::default())),
        }
    }

    impl Setup {
        async fn until(&self, what: impl Fn(&Self) -> bool) {
            for _ in 0..200 {
                if what(self) {
                    return;
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
            panic!("no pasó a tiempo: {:?}", self.calls.lock().unwrap());
        }

        fn called(&self, what: &str) -> bool {
            self.calls.lock().unwrap().iter().any(|c| c == what)
        }

        async fn end(self) -> End {
            let end = tokio::time::timeout(Duration::from_secs(5), self.icon).await;
            end.expect("no se cerró").unwrap()
        }
    }

    #[tokio::test]
    async fn pide_lo_que_se_elige_y_sale() {
        let s = start("bueno").await;
        s.until(|s| s.called(methods::TRAY_REPORT)).await;
        s.asks.send(Ask::Pause).unwrap();
        s.asks.send(Ask::Next).unwrap();
        s.until(|s| s.called(methods::PLAYBACK_PAUSE) && s.called(methods::PLAYLISTS_NEXT))
            .await;
        let changed = json!({ "items": [{ "name": "A", "video": true, "paused": "manual" }] });
        s.events
            .send(Event::new(events::OUTPUTS_CHANGED, changed))
            .unwrap();
        s.until(|s| {
            let shown = s.shown.lock().unwrap();
            shown.last().is_some_and(|k| {
                k.spanish && k.next && k.menu().iter().any(|i| i.ask == Some(Ask::Resume))
            })
        })
        .await;
        s.asks.send(Ask::Quit).unwrap();
        s.until(|s| s.called("shutdown {\"clear\":true}")).await;
        assert_eq!(s.end().await, End::Asked);
    }

    #[tokio::test]
    async fn se_cierra_si_sobra() {
        // De otro daemon.
        assert_eq!(start("viejo").await.end().await, End::Asked);
        // Se quitó en los ajustes.
        let s = start("bueno").await;
        s.until(|s| s.called(methods::TRAY_REPORT)).await;
        *s.tray_on.lock().unwrap() = false;
        s.events
            .send(Event::new(events::SETTINGS_CHANGED, json!({})))
            .unwrap();
        assert_eq!(s.end().await, End::Asked);
        // El daemon se apaga.
        let s = start("bueno").await;
        s.until(|s| s.called(methods::TRAY_REPORT)).await;
        s.events
            .send(Event::new(events::STOPPING, json!({})))
            .unwrap();
        assert_eq!(s.end().await, End::Asked);
    }

    #[tokio::test]
    async fn sin_daemon_insiste_un_rato_y_se_cierra() {
        let (_asks, asked) = mpsc::unbounded_channel();
        let (_visible, visible) = watch::channel(None);
        let dir = tempfile::tempdir().unwrap();
        #[cfg(unix)]
        let endpoint = Endpoint::Unix(dir.path().join("nadie.sock"));
        #[cfg(windows)]
        let endpoint = Endpoint::Pipe(format!(
            r"\\.\pipe\miraishin-tray-nadie-{}",
            dir.path().file_name().unwrap().to_string_lossy()
        ));
        let link = Link {
            endpoint,
            token: String::new(),
            patience: Duration::from_millis(600),
            asks: asked,
            visible,
            show: |_: &Known| {},
        };
        let started = Instant::now();
        assert_eq!(link.run(Known::default()).await, End::Lost);
        assert!(started.elapsed() >= Duration::from_millis(600));
    }
}
