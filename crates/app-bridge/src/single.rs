//! Una sola ventana (fase 4.10). La primera escucha en su propia conexión local; la segunda que se
//! abre le pide que pase al frente y se cierra. Va aparte de Tauri para poder probarlo.

use miraishin_ipc::{
    codes, methods, serve, BindError, Client, Endpoint, Handler, HandlerFuture, Listener, RpcError,
    WindowShowParams,
};
use serde_json::{json, Value};
use std::sync::Arc;
use std::time::Duration;

/// Cuánto se espera a la ventana que ya está abierta.
pub const PATIENCE: Duration = Duration::from_secs(2);

pub enum Claim {
    /// No hay otra: esta escucha a las que vengan (`listen`).
    First(Listener),
    /// La que ya estaba pasó al frente: esta se cierra.
    Shown,
    /// Hay otra y no contesta, o no se pudo averiguar. Se abre igual: nunca se queda la persona
    /// sin ventana.
    Alone,
}

/// `activation`: el permiso de Wayland con que se abrió esta (`XDG_ACTIVATION_TOKEN`).
pub async fn claim(endpoint: &Endpoint, activation: Option<String>, patience: Duration) -> Claim {
    match Listener::bind(endpoint).await {
        Ok(listener) => return Claim::First(listener),
        Err(BindError::Io(_)) => return Claim::Alone,
        Err(BindError::AlreadyRunning) => {}
    }
    let ask = async {
        let mut client = Client::connect(endpoint).await?;
        let params = json!(WindowShowParams { activation });
        client.call(methods::WINDOW_SHOW, params).await
    };
    match tokio::time::timeout(patience, ask).await {
        Ok(Ok(_)) => Claim::Shown,
        _ => Claim::Alone,
    }
}

/// Atiende a las ventanas que se abran después. No termina: vive lo que vive la app.
pub async fn listen(listener: Listener, show: impl Fn(Option<String>) + Send + Sync + 'static) {
    let (events, _) = tokio::sync::broadcast::channel(1);
    serve(
        listener,
        Arc::new(Window(show)),
        events,
        std::future::pending(),
    )
    .await;
}

struct Window<F>(F);

impl<F: Fn(Option<String>) + Send + Sync + 'static> Handler for Window<F> {
    fn handle(&self, method: String, params: Value) -> HandlerFuture<'_> {
        Box::pin(async move {
            if method != methods::WINDOW_SHOW {
                return Err(RpcError::new(codes::UNKNOWN_METHOD));
            }
            let p: WindowShowParams =
                serde_json::from_value(params).map_err(|_| RpcError::new(codes::INVALID_PARAMS))?;
            (self.0)(p.activation);
            Ok(json!({}))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    fn endpoint(dir: &std::path::Path) -> Endpoint {
        #[cfg(unix)]
        return Endpoint::Unix(dir.join("window.sock"));
        #[cfg(windows)]
        return Endpoint::Pipe(format!(
            r"\\.\pipe\miraishin-window-test-{}",
            dir.file_name().unwrap().to_string_lossy()
        ));
    }

    #[tokio::test]
    async fn la_segunda_muestra_la_primera() {
        let dir = tempfile::tempdir().unwrap();
        let ep = endpoint(dir.path());
        let Claim::First(listener) = claim(&ep, None, PATIENCE).await else {
            panic!("no hay otra")
        };
        let shown = Arc::new(Mutex::new(Vec::new()));
        let seen = shown.clone();
        let task = tokio::spawn(listen(listener, move |t| seen.lock().unwrap().push(t)));
        for token in [None, Some("permiso".to_string())] {
            let second = claim(&ep, token, PATIENCE).await;
            assert!(matches!(second, Claim::Shown));
        }
        assert_eq!(*shown.lock().unwrap(), [None, Some("permiso".into())]);
        // Se cerró la primera: la que sigue vuelve a ser la primera.
        task.abort();
        let _ = task.await;
        let mut first = false;
        for _ in 0..50 {
            if let Claim::First(_) = claim(&ep, None, Duration::from_millis(100)).await {
                first = true;
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        assert!(first);
    }

    #[tokio::test]
    async fn si_la_primera_no_contesta_se_abre_igual() {
        let dir = tempfile::tempdir().unwrap();
        let ep = endpoint(dir.path());
        // Colgada: tiene la conexión, pero nadie la atiende.
        let _stuck = Listener::bind(&ep).await.unwrap();
        let second = claim(&ep, None, Duration::from_millis(150)).await;
        assert!(matches!(second, Claim::Alone));
    }
}
