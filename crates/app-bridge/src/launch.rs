//! Encender el daemon desde la app. Es otro proceso: sigue aunque la app se cierre.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const DAEMON: &str = "miraishin-daemon";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LaunchError {
    /// No está junto a la app: instalación incompleta.
    Missing,
    /// Está, pero el sistema no lo dejó arrancar.
    Failed,
}

impl LaunchError {
    pub fn code(self) -> &'static str {
        match self {
            Self::Missing => "daemon_missing",
            Self::Failed => "daemon_start_failed",
        }
    }
}

/// El daemon va en la misma carpeta que la app, en el paquete de Windows y en el Flatpak.
/// No se busca en `PATH`: solo se abre el que vino con esta app.
pub fn daemon_path(app_exe: &Path) -> Option<PathBuf> {
    let path = app_exe
        .parent()?
        .join(format!("{DAEMON}{}", std::env::consts::EXE_SUFFIX));
    path.is_file().then_some(path)
}

pub fn start_daemon(app_exe: &Path) -> Result<(), LaunchError> {
    let path = daemon_path(app_exe).ok_or(LaunchError::Missing)?;
    let mut cmd = Command::new(path);
    cmd.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    detach(&mut cmd);
    let mut child = cmd.spawn().map_err(|_| LaunchError::Failed)?;
    // Si termina antes que la app, se recoge su salida para no dejar un proceso zombi.
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

/// Abre una dirección en el navegador de la persona. Espera a que la orden termine, que en Linux
/// puede ser al cerrar el navegador: no llamarla desde la interfaz.
pub fn open_url(url: &str) -> std::io::Result<()> {
    // En el Flatpak, `xdg-open` se lo pide al portal del escritorio.
    let mut cmd = if cfg!(windows) {
        let mut cmd = Command::new("rundll32.exe");
        cmd.arg("url.dll,FileProtocolHandler");
        cmd
    } else {
        Command::new("xdg-open")
    };
    cmd.arg(url)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    detach(&mut cmd);
    let status = cmd.status()?;
    if status.success() {
        Ok(())
    } else {
        Err(std::io::Error::other(status.to_string()))
    }
}

/// Grupo propio: cerrar la app o su terminal no se lleva al daemon.
#[cfg(unix)]
fn detach(cmd: &mut Command) {
    use std::os::unix::process::CommandExt;
    cmd.process_group(0);
}

/// Sin ventana de consola y en su propio grupo.
#[cfg(windows)]
fn detach(cmd: &mut Command) {
    use std::os::windows::process::CommandExt;
    const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    cmd.creation_flags(CREATE_NEW_PROCESS_GROUP | CREATE_NO_WINDOW);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn solo_el_daemon_que_esta_junto_a_la_app() {
        let dir = tempfile::tempdir().unwrap();
        let app = dir.path().join("app");
        assert_eq!(daemon_path(&app), None);
        assert_eq!(start_daemon(&app), Err(LaunchError::Missing));
        let daemon = dir
            .path()
            .join(format!("{DAEMON}{}", std::env::consts::EXE_SUFFIX));
        std::fs::write(&daemon, "").unwrap();
        assert_eq!(daemon_path(&app), Some(daemon));
    }
}
