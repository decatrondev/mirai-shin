//! Abrir una carpeta en el administrador de archivos (fase 4.6).

use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// Cuánto se espera por si la orden falla enseguida. Si sigue andando, es que abrió.
const LOOK: Duration = Duration::from_secs(2);

/// Bloquea hasta `LOOK`.
pub fn folder(dir: &Path) -> std::io::Result<()> {
    // En el Flatpak, `xdg-open` se lo pide al portal del escritorio.
    let opener = if cfg!(windows) {
        "explorer.exe"
    } else {
        "xdg-open"
    };
    run(Command::new(opener).arg(dir), LOOK)
}

fn run(cmd: &mut Command, look: Duration) -> std::io::Result<()> {
    let mut child = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    let start = Instant::now();
    while start.elapsed() < look {
        match child.try_wait()? {
            // El Explorador de Windows sale con error aunque haya abierto la carpeta.
            Some(code) if code.success() || cfg!(windows) => return Ok(()),
            Some(code) => return Err(std::io::Error::other(code.to_string())),
            None => std::thread::sleep(Duration::from_millis(50)),
        }
    }
    // Se recoge su salida cuando termine, para no dejar un proceso zombi.
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn dice_si_no_se_pudo() {
        let look = Duration::from_millis(400);
        assert!(run(&mut Command::new("true"), look).is_ok());
        assert!(run(&mut Command::new("false"), look).is_err());
        assert!(run(&mut Command::new("/no/existe"), look).is_err());
        assert!(run(Command::new("sleep").arg("1"), look).is_ok());
    }
}
