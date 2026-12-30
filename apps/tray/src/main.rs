//! El icono de la bandeja (fase 4.10). Un programa aparte y sin ventana, para que gaste poco: lo
//! abre el daemon, y se cierra con él o cuando se quita desde los ajustes.
#![cfg_attr(windows, windows_subsystem = "windows")]

mod link;
mod menu;
#[cfg(target_os = "linux")]
#[path = "linux.rs"]
mod system;
#[cfg(windows)]
#[path = "windows.rs"]
mod system;
#[cfg(not(any(windows, target_os = "linux")))]
mod system {
    pub fn run(_: super::Start) -> super::link::End {
        super::link::End::Lost
    }
}

use link::End;
use menu::{Ask, Known};
use miraishin_ipc::Endpoint;
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Duration;

/// Cuánto se busca al daemon si la conexión se corta sin que avise.
const PATIENCE: Duration = Duration::from_secs(10);

/// Lo que hace falta para empezar.
pub struct Start {
    endpoint: Endpoint,
    token: String,
    known: Known,
    exe: PathBuf,
}

impl Start {
    /// Abre la app, o trae al frente la que ya está abierta (lo decide ella).
    fn open(exe: &std::path::Path, activation: Option<String>) {
        let _ = miraishin_app_bridge::start_app(exe, activation.as_deref());
    }
}

fn main() -> ExitCode {
    let (Ok(endpoint), Ok(exe)) = (Endpoint::default_for_user(), std::env::current_exe()) else {
        return ExitCode::FAILURE;
    };
    let start = Start {
        endpoint,
        // Sin él (abierto a mano), el daemon le dice que se cierre: ya tiene el suyo.
        token: std::env::args().nth(1).unwrap_or_default(),
        known: Known {
            app: miraishin_app_bridge::app_path(&exe).is_some(),
            ..Known::default()
        },
        exe,
    };
    match system::run(start) {
        End::Asked => ExitCode::SUCCESS,
        End::Lost => ExitCode::FAILURE,
    }
}

/// Lo que se pide desde el menú: abrir la app se hace aquí, lo demás va al daemon.
fn ask(what: Ask, exe: &std::path::Path, to: &tokio::sync::mpsc::UnboundedSender<Ask>) {
    match what {
        Ask::Open(activation) => Start::open(exe, activation),
        other => {
            let _ = to.send(other);
        }
    }
}
