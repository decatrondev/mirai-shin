//! Contrato de superficie (fase 1.2): lo que cualquier forma de poner un fondo debe cumplir.
//!
//! Hay una implementación por plataforma: layer-shell en Sway/Hyprland, el complemento de
//! fondo de Plasma en KDE y, al final de la fase, Windows. El daemon solo habla con este
//! contrato, así que no sabe cuál está detrás.
//!
//! Aquí no hay hilos, disco ni Wayland: solo tipos y reglas.

use std::path::Path;

use serde::Serialize;

use crate::fit::FitMode;

/// Escala de un monitor en 1/120 (la misma unidad que `wp_fractional_scale` de Wayland).
/// 120 = 100 %, 150 = 125 %, 240 = 200 %. Entero para que se pueda comparar sin errores de
/// redondeo.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(transparent)]
pub struct Scale(pub u32);

impl Scale {
    pub const ONE: Self = Self(120);

    /// Desde una escala entera (la que da un compositor sin escala fraccionaria).
    pub fn from_integer(n: u32) -> Self {
        Self(n.max(1).saturating_mul(120))
    }

    /// Porcentaje para mostrar: 120 → 100.
    pub fn percent(self) -> u32 {
        (self.0 * 100 + 60) / 120
    }

    /// Pasa una medida lógica a píxeles reales, redondeando al más cercano.
    pub fn to_pixels(self, logical: u32) -> u32 {
        ((u64::from(logical) * u64::from(self.0) + 60) / 120) as u32
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
pub struct Size {
    pub width: u32,
    pub height: u32,
}

impl Size {
    pub const fn new(width: u32, height: u32) -> Self {
        Self { width, height }
    }

    pub fn is_empty(self) -> bool {
        self.width == 0 || self.height == 0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
pub struct Rect {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

impl Rect {
    pub const fn new(x: u32, y: u32, width: u32, height: u32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    fn full(size: Size) -> Self {
        Self::new(0, 0, size.width, size.height)
    }
}

/// Dónde está un monitor respecto de los demás. La unidad depende del sistema (lógica en
/// Linux, píxeles reales en Windows), pero es la misma para todos: sirve para dibujarlos.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Place {
    /// Puede ser negativo: a la izquierda o arriba del principal.
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

/// Un monitor tal como lo ve el daemon.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct OutputInfo {
    /// Nombre estable que da el sistema (`DP-1`, `HDMI-A-1`, `Virtual-1`). Es la clave para
    /// guardar qué fondo va en cada monitor.
    pub name: String,
    /// Marca y modelo, para mostrar. Puede venir vacío.
    pub description: String,
    /// Tamaño lógico (el que usa el escritorio, antes de la escala).
    pub logical: Size,
    pub scale: Scale,
    /// `None` si el sistema no lo dice.
    pub place: Option<Place>,
}

impl OutputInfo {
    /// Tamaño en píxeles reales: el de la imagen que hay que dibujar para que se vea nítida.
    pub fn pixel_size(&self) -> Size {
        Size::new(
            self.scale.to_pixels(self.logical.width),
            self.scale.to_pixels(self.logical.height),
        )
    }
}

/// Un cuadro listo para mostrar: píxeles RGBA de 8 bits, fila por fila, sin relleno.
/// Cada implementación lo pasa a su formato (por ejemplo XRGB de `wl_shm`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Frame {
    pub size: Size,
    pub rgba: Vec<u8>,
}

impl Frame {
    /// Arma un cuadro comprobando que el tamaño y los bytes cuadran.
    pub fn new(size: Size, rgba: Vec<u8>) -> Result<Self, SurfaceError> {
        let expected = u64::from(size.width) * u64::from(size.height) * 4;
        if size.is_empty() || rgba.len() as u64 != expected {
            return Err(SurfaceError::InvalidFrame);
        }
        Ok(Self { size, rgba })
    }

    /// Cuadro de un solo color (el respaldo del 1.7 usa esto).
    pub fn solid(size: Size, rgba: [u8; 4]) -> Result<Self, SurfaceError> {
        let n = u64::from(size.width) * u64::from(size.height);
        if size.is_empty() || n > usize::MAX as u64 / 4 {
            return Err(SurfaceError::InvalidFrame);
        }
        Ok(Self {
            size,
            rgba: rgba.repeat(n as usize),
        })
    }
}

/// Lo que avisa una superficie cuando cambian los monitores.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum SurfaceEvent {
    OutputAdded(OutputInfo),
    /// Cambió el tamaño o la escala: hay que volver a dibujar ese monitor.
    OutputChanged(OutputInfo),
    OutputRemoved {
        name: String,
    },
    /// Cambió lo que hay encima del fondo de un monitor (fase 3.3; ver `pause::covered`). Solo
    /// las superficies que lo saben por su cuenta (Windows, Sway/Hyprland); en KDE el complemento
    /// pausa solo (ver `Surface::window_pause`).
    Covered {
        output: String,
        cover: crate::pause::Cover,
    },
    /// El fondo de un monitor apareció o se fue sin que se le pidiera a la superficie: hay que
    /// preguntarle si sigue siendo el nuestro (KDE; ver `Surface::still_ours`).
    Touched,
    /// La superficie pausó sola el video de un monitor por una ventana encima, o lo siguió (KDE,
    /// fase 4.14). Llega también al aparecer el fondo.
    #[serde(skip)]
    WindowPause {
        output: String,
        reason: Option<crate::pause::PauseReason>,
    },
    /// El programa que dibuja el video se fue (`true`) o volvió, de un monitor o de todos (KDE: Plasma
    /// se cerró). `WindowPause` también dice que volvió.
    Away {
        output: Option<String>,
        away: bool,
    },
    /// Las ventanas abiertas, para las reglas por app (fase 4.11). Llega una vez al pedirlas con
    /// `Surface::watch_apps`, y después cada vez que cambian.
    #[serde(skip)]
    Windows(Vec<crate::rules::AppWindow>),
    /// La pantalla de un monitor se apagó (`off`) o se encendió (fase 3.4). Solo las
    /// superficies que lo saben (Sway/Hyprland, `wlr-output-power-management`).
    ScreenPower {
        output: String,
        off: bool,
    },
}

/// Por dónde una superficie entrega sus avisos. Se le da al crearla; la llama desde su
/// propio hilo.
pub type EventSink = Box<dyn FnMut(SurfaceEvent) + Send>;

/// Errores con código estable (la app los traduce; aquí no hay texto para la persona).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SurfaceError {
    /// No hay un monitor con ese nombre (se desconectó, o el nombre está mal).
    UnknownOutput,
    /// El tamaño y los bytes del cuadro no cuadran.
    InvalidFrame,
    /// El cuadro no tiene el tamaño en píxeles del monitor.
    SizeMismatch,
    /// El sistema de ventanas dejó de responder; la superficie hay que crearla de nuevo.
    Disconnected,
    /// Esta superficie todavía no reproduce video (fase 2): el daemon pone el respaldo.
    VideoUnsupported,
    /// El video no se pudo reproducir; el código dice por qué (`mpv_unavailable`,
    /// `video_no_gpu`, `video_no_decoder`, `video_unplayable`, `video_gl_failed`).
    Video(&'static str),
    /// Esta superficie todavía no sabe pausar un video (fase 3): se sigue reproduciendo.
    PauseUnsupported,
    /// Esta superficie todavía no sabe cambiar velocidad, brillo ni límite (fase 3.5).
    PlaybackUnsupported,
}

impl SurfaceError {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::UnknownOutput => "unknown_output",
            Self::InvalidFrame => "invalid_frame",
            Self::SizeMismatch => "size_mismatch",
            Self::Disconnected => "disconnected",
            Self::VideoUnsupported => "video_unsupported",
            Self::Video(code) => code,
            Self::PauseUnsupported => "pause_unsupported",
            Self::PlaybackUnsupported => "playback_unsupported",
        }
    }
}

impl std::fmt::Display for SurfaceError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

impl std::error::Error for SurfaceError {}

/// Qué puede saber una superficie de las ventanas de los demás programas (fase 4.11).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WindowSupport {
    /// Por qué no puede haber reglas por app. `None` = sí puede.
    pub rules: Option<&'static str>,
    /// Sabe qué ventana se está usando.
    pub active: bool,
    /// Sabe cuánto tapa cada ventana.
    pub covering: bool,
    /// Una ventana en otro escritorio virtual cuenta como si se viera (Sway, Hyprland).
    pub hidden_counts: bool,
}

impl Default for WindowSupport {
    fn default() -> Self {
        Self {
            rules: Some("rules_no_window_list"),
            active: false,
            covering: false,
            hidden_counts: false,
        }
    }
}

/// Lo que cumple cada forma de poner el fondo.
pub trait Surface: Send {
    /// Monitores conectados ahora.
    fn outputs(&self) -> Vec<OutputInfo>;

    /// Muestra un cuadro en un monitor. El cuadro debe medir `pixel_size()` de ese monitor.
    /// Para una imagen fija se llama una vez: la superficie la conserva sin volver a dibujar.
    fn show(&mut self, output: &str, frame: Frame) -> Result<(), SurfaceError>;

    /// Reproduce un video en bucle y sin sonido en un monitor (fase 2). La superficie lo
    /// encuadra con `mode` y lo decodifica a su manera (en KDE lo hace Plasma). Las que
    /// todavía no saben responden `VideoUnsupported`.
    fn show_video(
        &mut self,
        output: &str,
        video: &Path,
        mode: FitMode,
    ) -> Result<(), SurfaceError> {
        let _ = (output, video, mode);
        Err(SurfaceError::VideoUnsupported)
    }

    /// Si el video que se pidió en `output` no se está viendo bien, el código de por qué
    /// (`video_no_decoder`, `video_no_frames`, `video_too_slow`…). Sirve para las superficies
    /// donde el video lo reproduce otro programa y el problema se sabe después de
    /// `show_video` (KDE: Plasma). `None` = se ve, o la superficie no lo puede saber.
    fn video_problem(&self, output: &str) -> Option<String> {
        let _ = output;
        None
    }

    /// Pausa (`true`) o vuelve a reproducir el video de un monitor (fase 3). Se queda el
    /// último cuadro en pantalla. Se puede llamar varias veces con lo mismo. Sin video en ese
    /// monitor no hace nada. Las que todavía no saben responden `PauseUnsupported`.
    fn set_paused(&mut self, output: &str, paused: bool) -> Result<(), SurfaceError> {
        let _ = (output, paused);
        Err(SurfaceError::PauseUnsupported)
    }

    /// Ajustes de pausa por ventanas (fase 3.3), para las superficies que pausan solas al
    /// ver una ventana encima (KDE: lo decide el complemento, sin esperar al daemon). Se llama
    /// al empezar y cada vez que cambian (fase 4.3). Las demás no hacen nada: avisan con `SurfaceEvent::Covered`.
    fn set_window_rules(&mut self, settings: &crate::pause::PauseSettings) {
        let _ = settings;
    }

    /// Qué sabe de las ventanas de los demás programas (fase 4.11).
    fn window_support(&self) -> WindowSupport {
        WindowSupport::default()
    }

    /// Empieza o deja de avisar las ventanas abiertas (`SurfaceEvent::Windows`). Repetirlo con lo
    /// mismo no hace nada. `Err` con el código si ahora no se puede.
    fn watch_apps(&mut self, on: bool) -> Result<(), &'static str> {
        if on {
            Err("rules_no_window_list")
        } else {
            Ok(())
        }
    }

    /// ¿El fondo de `output` sigue siendo el nuestro? `Some(false)` si alguien puso otro desde el
    /// escritorio. `None` si no se sabe, o si aquí no puede pasar porque lo dibuja el daemon.
    fn still_ours(&mut self, output: &str) -> Option<bool> {
        let _ = output;
        None
    }

    /// La persona eligió un fondo para `output`: tiene que quedar en lo que se ve ahora, aunque
    /// sea otra actividad de KDE. `true` si para eso hay que ponerlo otra vez.
    fn claim(&mut self, output: &str) -> bool {
        let _ = output;
        false
    }

    /// Alguien puso otro fondo en `output`: se olvida lo que había ahí, sin tocar la pantalla.
    fn let_go(&mut self, output: &str) {
        let _ = output;
    }

    /// El daemon se apaga y los fondos quedan. Donde los dibuja otro programa (KDE), quita las
    /// pausas que puso: si no, el video quedaría congelado sin nadie que lo reanude.
    fn release(&mut self) {}

    /// Velocidad, brillo y límite de cuadros de los videos (fase 3.5), para todos los
    /// monitores, los de ahora y los que se pongan después. Se llama al empezar y cada vez que
    /// cambian. Si `fps_limit_by_copy` es `true`, la superficie no hace el límite (lo hace el
    /// daemon con una copia del video). Las que no saben responden `PlaybackUnsupported`.
    fn set_playback(
        &mut self,
        playback: &crate::playback::PlaybackSettings,
    ) -> Result<(), SurfaceError> {
        let _ = playback;
        Err(SurfaceError::PlaybackUnsupported)
    }

    /// `true` si esta superficie no sabe limitar los cuadros y el daemon tiene que hacer una
    /// copia del video a ese ritmo (KDE: el reproductor de Plasma no lo trae).
    fn fps_limit_by_copy(&self) -> bool {
        false
    }

    /// Si el video de `output` está en pausa porque la superficie lo decidió sola (una
    /// ventana encima, en KDE), el motivo. Se pregunta solo para `outputs`.
    fn window_pause(&self, output: &str) -> Option<crate::pause::PauseReason> {
        let _ = output;
        None
    }

    /// Por qué no se sabe cuánto duran las pausas por ventana de `output` (fase 4.14). `None` = se
    /// sabe: las hace el daemon, o la superficie avisa con `SurfaceEvent::WindowPause`.
    fn window_time_problem(&self, output: &str) -> Option<&'static str> {
        let _ = output;
        None
    }

    /// Quita el fondo de un monitor (vuelve a verse el del sistema).
    fn clear(&mut self, output: &str) -> Result<(), SurfaceError>;
}

/// Comprueba que un cuadro sirve para un monitor. Las implementaciones la usan en `show`.
pub fn check_frame(output: &OutputInfo, frame: &Frame) -> Result<(), SurfaceError> {
    if frame.size != output.pixel_size() {
        return Err(SurfaceError::SizeMismatch);
    }
    Ok(())
}

pub(crate) fn full_rect(size: Size) -> Rect {
    Rect::full(size)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn output(w: u32, h: u32, scale: u32) -> OutputInfo {
        OutputInfo {
            name: "DP-1".into(),
            description: String::new(),
            logical: Size::new(w, h),
            scale: Scale(scale),
            place: None,
        }
    }

    #[test]
    fn escala_entera_y_fraccionaria() {
        assert_eq!(Scale::from_integer(1), Scale::ONE);
        assert_eq!(Scale::from_integer(2).percent(), 200);
        assert_eq!(Scale::from_integer(0), Scale::ONE);
        assert_eq!(Scale(150).percent(), 125);
        assert_eq!(Scale(180).percent(), 150);
    }

    #[test]
    fn tamano_en_pixeles() {
        assert_eq!(output(1918, 920, 120).pixel_size(), Size::new(1918, 920));
        assert_eq!(output(1280, 720, 240).pixel_size(), Size::new(2560, 1440));
        // 125 %: 1536×864 lógicos = 1920×1080 reales.
        assert_eq!(output(1536, 864, 150).pixel_size(), Size::new(1920, 1080));
        // 150 % con número impar: se redondea al más cercano.
        assert_eq!(Scale(180).to_pixels(1001), 1502);
    }

    #[test]
    fn cuadro_valido_e_invalido() {
        assert!(Frame::new(Size::new(2, 2), vec![0; 16]).is_ok());
        assert_eq!(
            Frame::new(Size::new(2, 2), vec![0; 15]),
            Err(SurfaceError::InvalidFrame)
        );
        assert_eq!(
            Frame::new(Size::new(0, 2), vec![]),
            Err(SurfaceError::InvalidFrame)
        );
        let s = Frame::solid(Size::new(3, 1), [1, 2, 3, 4]).unwrap();
        assert_eq!(s.rgba, vec![1, 2, 3, 4, 1, 2, 3, 4, 1, 2, 3, 4]);
    }

    #[test]
    fn cuadro_del_tamano_del_monitor() {
        let o = output(4, 2, 240);
        let ok = Frame::solid(Size::new(8, 4), [0; 4]).unwrap();
        let mal = Frame::solid(Size::new(4, 2), [0; 4]).unwrap();
        assert_eq!(check_frame(&o, &ok), Ok(()));
        assert_eq!(check_frame(&o, &mal), Err(SurfaceError::SizeMismatch));
    }

    #[test]
    fn eventos_en_json() {
        let e = SurfaceEvent::OutputRemoved {
            name: "HDMI-A-1".into(),
        };
        assert_eq!(
            serde_json::to_string(&e).unwrap(),
            r#"{"event":"output_removed","name":"HDMI-A-1"}"#
        );
    }
}
