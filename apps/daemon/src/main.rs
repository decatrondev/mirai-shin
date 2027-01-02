// Sin ventana de consola: con el autoarranque la abre Windows y se vería. Los registros van a
// su archivo.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use miraishin_daemon::{autostart, run, thumbs, welcome, RunConfig, RunError};
use std::process::ExitCode;
use std::time::Duration;

/// Cuánto se espera a que el escritorio esté listo al arrancar con la sesión.
const DESKTOP_PATIENCE: Duration = Duration::from_secs(60);

fn main() -> ExitCode {
    let mut args = std::env::args_os().skip(1);
    let first = args.next();
    if first.as_ref().is_some_and(|a| a == thumbs::STILL_ARG) {
        let file = args.next().unwrap_or_default();
        return match thumbs::still_command(file.as_ref()) {
            Ok(()) => ExitCode::SUCCESS,
            Err(_) => ExitCode::FAILURE,
        };
    }
    if first.as_ref().is_some_and(|a| a == welcome::FIND_MPV_ARG) {
        return if miraishin_render_video::available() {
            ExitCode::SUCCESS
        } else {
            ExitCode::FAILURE
        };
    }
    let Some(paths) = miraishin_store::Paths::system() else {
        eprintln!("no user data directory available (HOME is not set)");
        return ExitCode::FAILURE;
    };
    let endpoint = match miraishin_ipc::Endpoint::default_for_user() {
        Ok(e) => e,
        Err(e) => {
            eprintln!("no runtime directory for the ipc socket: {e}");
            return ExitCode::FAILURE;
        }
    };
    let runtime = match tokio::runtime::Runtime::new() {
        Ok(r) => r,
        Err(e) => {
            eprintln!("could not start the async runtime: {e}");
            return ExitCode::FAILURE;
        }
    };
    let with_session = first.is_some_and(|a| a == autostart::ARG);
    let config = RunConfig {
        surface: None,
        desktop_patience: if with_session {
            DESKTOP_PATIENCE
        } else {
            std::time::Duration::ZERO
        },
        paths,
        endpoint,
        init_logging: true,
        console_logs: true,
        video_env: None,
        power: None,
        session: None,
        program: thumbs::own_program(),
        autostart: autostart::system(),
        stats: None,
        tray: miraishin_daemon::tray::own_program(),
        example: welcome::example_dir(),
    };
    match runtime.block_on(run(config)) {
        Ok(()) => ExitCode::SUCCESS,
        // Código propio para que el autoarranque sepa que no es una falla.
        Err(RunError::AlreadyRunning) => ExitCode::from(3),
        Err(RunError::Other(e)) => {
            tracing::error!(error = %format!("{e:#}"), "daemon failed");
            eprintln!("{e:#}");
            ExitCode::FAILURE
        }
    }
}
