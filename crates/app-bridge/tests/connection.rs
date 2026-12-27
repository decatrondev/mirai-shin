//! El puente contra un daemon de mentira que usa el mismo servidor IPC que el de verdad.

use miraishin_app_bridge::{
    Bridge, Notice, State, Timing, DAEMON_OFF, DAEMON_TIMEOUT, NOT_ALLOWED,
};
use miraishin_ipc::{
    codes, events, methods, serve, Endpoint, Event, Handler, HandlerFuture, Listener, RpcError,
};
use serde_json::{json, Value};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::{broadcast, mpsc, oneshot};

struct Fake {
    protocol: u32,
}

impl Handler for Fake {
    fn handle(&self, method: String, _: Value) -> HandlerFuture<'_> {
        Box::pin(async move {
            match method.as_str() {
                methods::HELLO => {
                    Ok(json!({ "protocol": self.protocol, "daemon_version": "9.9.9" }))
                }
                methods::STATUS => Ok(json!({ "version": "9.9.9" })),
                methods::LIBRARY_RESCAN => Err(RpcError::new(codes::WALLPAPERS_DIR_MISSING)),
                // Nunca responde.
                methods::OUTPUTS_LIST => std::future::pending().await,
                _ => Err(RpcError::new(codes::UNKNOWN_METHOD)),
            }
        })
    }
}

struct Daemon {
    events: broadcast::Sender<Event>,
    stop: oneshot::Sender<()>,
    task: tokio::task::JoinHandle<()>,
}

async fn daemon(endpoint: &Endpoint, protocol: u32) -> Daemon {
    let listener = Listener::bind(endpoint).await.expect("bind");
    let (events, _) = broadcast::channel(8);
    let (stop, stopped) = oneshot::channel::<()>();
    let tx = events.clone();
    let task = tokio::spawn(async move {
        serve(listener, Arc::new(Fake { protocol }), tx, async {
            let _ = stopped.await;
        })
        .await
    });
    Daemon { events, stop, task }
}

fn endpoint(dir: &tempfile::TempDir, name: &str) -> Endpoint {
    #[cfg(unix)]
    {
        Endpoint::Unix(dir.path().join(format!("{name}.sock")))
    }
    #[cfg(windows)]
    {
        let _ = dir;
        Endpoint::Pipe(format!(
            r"\\.\pipe\miraishin-bridge-{}-{name}",
            std::process::id()
        ))
    }
}

fn start(endpoint: Endpoint) -> (Bridge, mpsc::UnboundedReceiver<Notice>) {
    let timing = Timing {
        retry_min: Duration::from_millis(30),
        retry_max: Duration::from_millis(60),
        answer: Duration::from_millis(400),
    };
    let (tx, rx) = mpsc::unbounded_channel();
    let (bridge, task) = Bridge::new(endpoint, timing, move |n| {
        let _ = tx.send(n);
    });
    tokio::spawn(task);
    (bridge, rx)
}

async fn next(rx: &mut mpsc::UnboundedReceiver<Notice>) -> Notice {
    tokio::time::timeout(Duration::from_secs(5), rx.recv())
        .await
        .expect("sin aviso a tiempo")
        .expect("el puente se cerró")
}

fn on() -> Notice {
    Notice::State(State::On {
        version: "9.9.9".into(),
    })
}

#[tokio::test]
async fn se_conecta_pasa_pedidos_errores_y_avisos() {
    let dir = tempfile::tempdir().unwrap();
    let ep = endpoint(&dir, "pedidos");
    let d = daemon(&ep, 1).await;
    let (bridge, mut rx) = start(ep);
    assert_eq!(next(&mut rx).await, on());

    let status = bridge.call(methods::STATUS, Value::Null).await.unwrap();
    assert_eq!(status["version"], "9.9.9");
    assert_eq!(
        bridge.call(methods::LIBRARY_RESCAN, Value::Null).await,
        Err(codes::WALLPAPERS_DIR_MISSING.to_string())
    );
    // Apagar el daemon no es algo que la interfaz pueda pedir en este paso.
    assert_eq!(
        bridge.call(methods::SHUTDOWN, Value::Null).await,
        Err(NOT_ALLOWED.to_string())
    );

    let ev = Event::new(events::LIBRARY_CHANGED, Value::Null);
    d.events.send(ev.clone()).unwrap();
    assert_eq!(next(&mut rx).await, Notice::Event(ev));
}

#[tokio::test]
async fn apagado_lo_dice_y_se_conecta_solo_cuando_aparece() {
    let dir = tempfile::tempdir().unwrap();
    let ep = endpoint(&dir, "apagado");
    let (bridge, mut rx) = start(ep.clone());
    assert_eq!(next(&mut rx).await, Notice::State(State::Off));
    assert_eq!(
        bridge.call(methods::STATUS, Value::Null).await,
        Err(DAEMON_OFF.to_string())
    );

    let d = daemon(&ep, 1).await;
    assert_eq!(next(&mut rx).await, on());

    // Se cierra y vuelve: lo dice las dos veces, una sola vez cada una.
    d.stop.send(()).unwrap();
    d.task.await.unwrap();
    drop(d.events);
    assert_eq!(next(&mut rx).await, Notice::State(State::Off));
    let _again = daemon(&ep, 1).await;
    assert_eq!(next(&mut rx).await, on());
    assert_eq!(
        bridge.state(),
        State::On {
            version: "9.9.9".into()
        }
    );
}

#[tokio::test]
async fn otra_version_del_protocolo() {
    let dir = tempfile::tempdir().unwrap();
    let ep = endpoint(&dir, "version");
    let _d = daemon(&ep, 2).await;
    let (_bridge, mut rx) = start(ep);
    assert_eq!(
        next(&mut rx).await,
        Notice::State(State::Incompatible {
            version: "9.9.9".into()
        })
    );
}

#[tokio::test]
async fn si_el_daemon_no_responde_no_se_queda_esperando() {
    let dir = tempfile::tempdir().unwrap();
    let ep = endpoint(&dir, "colgado");
    let _d = daemon(&ep, 1).await;
    let (bridge, mut rx) = start(ep);
    assert_eq!(next(&mut rx).await, on());
    assert_eq!(
        bridge.call(methods::OUTPUTS_LIST, Value::Null).await,
        Err(DAEMON_TIMEOUT.to_string())
    );
    // Corta esa conexión y abre otra limpia.
    assert_eq!(next(&mut rx).await, Notice::State(State::Off));
    assert_eq!(next(&mut rx).await, on());
    assert!(bridge.call(methods::STATUS, Value::Null).await.is_ok());
}

#[tokio::test]
async fn al_pedirlo_vuelve_a_insistir_seguido() {
    let dir = tempfile::tempdir().unwrap();
    let ep = endpoint(&dir, "insistir");
    let timing = Timing {
        retry_min: Duration::from_millis(100),
        retry_max: Duration::from_secs(60),
        answer: Duration::from_secs(5),
    };
    let (tx, mut rx) = mpsc::unbounded_channel();
    let (bridge, task) = Bridge::new(ep.clone(), timing, move |n| {
        let _ = tx.send(n);
    });
    tokio::spawn(task);
    assert_eq!(next(&mut rx).await, Notice::State(State::Off));
    // Ya espera más de 6 s entre intentos (100, 200, … 6400 ms).
    tokio::time::sleep(Duration::from_millis(6_500)).await;
    bridge.retry().await;
    let _d = daemon(&ep, 1).await;
    let t = std::time::Instant::now();
    assert_eq!(next(&mut rx).await, on());
    assert!(t.elapsed() < Duration::from_secs(2));
}
