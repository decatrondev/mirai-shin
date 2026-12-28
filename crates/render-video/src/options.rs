//! Reglas puras: qué opciones de mpv se usan y cómo se traduce cada error. Sin libmpv.

use miraishin_core::fit::FitMode;

/// Grafito del sistema de diseño (bordes de «ajustar» y «centrar»).
pub const BACKGROUND: &str = "#1c1d21";

/// Opciones fijas, antes de `mpv_initialize`. Ninguna lee la configuración del usuario ni
/// abre el sonido.
pub const BASE: &[(&str, &str)] = &[
    ("config", "no"),
    ("load-scripts", "no"),
    ("osc", "no"),
    ("input-default-bindings", "no"),
    ("input-vo-keyboard", "no"),
    ("terminal", "no"),
    ("vo", "libmpv"),
    ("loop-file", "inf"),
    ("audio", "no"),
    ("ao", "null"),
    ("sub-auto", "no"),
    ("idle", "yes"),
    ("keep-open", "yes"),
    // Decodificación por hardware solo con métodos que mpv considera seguros; si no hay,
    // usa la CPU sin error.
    ("hwdec", "auto-safe"),
    // Escalado y dibujo baratos: es un fondo, no una película; prioridad bajo consumo.
    ("profile", "fast"),
    // Scripts que trae mpv dentro (no son archivos: `load-scripts` no los apaga).
    ("ytdl", "no"),
    ("load-stats-overlay", "no"),
    ("load-console", "no"),
    ("load-auto-profiles", "no"),
    // No buscar DVD, Blu-ray ni archivos externos junto al video.
    ("audio-file-auto", "no"),
    ("cover-art-auto", "no"),
];

/// Opciones del encuadre. Se aplican antes de cargar el archivo.
pub fn mode(mode: FitMode) -> Vec<(&'static str, &'static str)> {
    match mode {
        // Cubre todo y recorta lo que sobra.
        FitMode::Fill => vec![
            ("keepaspect", "yes"),
            ("panscan", "1.0"),
            ("video-unscaled", "no"),
        ],
        FitMode::Fit => vec![
            ("keepaspect", "yes"),
            ("panscan", "0.0"),
            ("video-unscaled", "no"),
        ],
        FitMode::Stretch => vec![
            ("keepaspect", "no"),
            ("panscan", "0.0"),
            ("video-unscaled", "no"),
        ],
        // Tamaño real, centrado (recorta si es más grande).
        FitMode::Center => vec![
            ("keepaspect", "yes"),
            ("panscan", "0.0"),
            ("video-unscaled", "yes"),
        ],
    }
}

/// Color de fondo: el nombre de la opción cambió en mpv 0.38 (`background=color` +
/// `background-color`); en 0.37 era `background=<color>`. Se prueban las dos, en orden.
pub fn background() -> Vec<Vec<(&'static str, &'static str)>> {
    vec![
        vec![("background", "color"), ("background-color", BACKGROUND)],
        vec![("background", BACKGROUND)],
    ]
}

/// Para sacar un solo cuadro (miniaturas): se aplican después de `BASE`.
pub const STILL: &[(&str, &str)] = &[
    ("pause", "yes"),
    ("start", "10%"),
    // Por CPU: hay que leer los píxeles, y así no se despierta la tarjeta gráfica.
    ("hwdec", "no"),
    ("keepaspect", "no"),
    // El dibujo por CPU de libmpv no sabe girar: con un video vertical de celular aborta el
    // programa entero. Se pide sin girar y lo gira `Player::still`.
    ("video-rotate", "no"),
];

/// MPV_ERROR_NOTHING_TO_PLAY: el archivo se abrió pero no hay cómo decodificar su video.
pub const ERROR_NOTHING_TO_PLAY: i32 = -16;

/// Lado más largo de una miniatura, para que una panorámica o un video muy alto no pesen de más.
const STILL_MAX: f64 = 1280.0;

/// Gira un cuadro RGBA a la derecha los grados que dice el video (90, 180 o 270; otro valor lo
/// deja igual). Devuelve también su tamaño nuevo.
pub fn rotate(rgba: Vec<u8>, (w, h): (u32, u32), degrees: u32) -> (Vec<u8>, (u32, u32)) {
    let size = match degrees {
        90 | 270 => (h, w),
        180 => (w, h),
        _ => return (rgba, (w, h)),
    };
    let mut out = Vec::with_capacity(rgba.len());
    for y in 0..size.1 {
        for x in 0..size.0 {
            let (sx, sy) = match degrees {
                90 => (y, h - 1 - x),
                180 => (w - 1 - x, h - 1 - y),
                _ => (w - 1 - y, x),
            };
            let i = ((sy * w + sx) * 4) as usize;
            out.extend_from_slice(&rgba[i..i + 4]);
        }
    }
    (out, size)
}

/// Tamaño del cuadro para que cubra `cover` sin deformarse. Nunca agranda.
pub fn still_size(source: (u32, u32), cover: (u32, u32)) -> (u32, u32) {
    let (w, h) = (f64::from(source.0), f64::from(source.1));
    let scale = (f64::from(cover.0) / w)
        .max(f64::from(cover.1) / h)
        .min(STILL_MAX / w.max(h))
        .min(1.0);
    let side = |n: f64| (n * scale).round().max(1.0) as u32;
    (side(w), side(h))
}

/// Código estable del final de un archivo, o `None` si no fue un error.
/// `reason` y `error` son los de `mpv_event_end_file`.
pub fn end_file_code(reason: i32, error: i32) -> Option<&'static str> {
    const REASON_ERROR: i32 = 4;
    // MPV_ERROR_LOADING_FAILED = -13, MPV_ERROR_UNKNOWN_FORMAT = -17,
    // MPV_ERROR_NOTHING_TO_PLAY = -16.
    if reason != REASON_ERROR {
        return None;
    }
    Some(match error {
        -17 | -16 => "video_no_decoder",
        _ => "video_unplayable",
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sin_sonido_ni_configuracion_del_usuario() {
        let get = |k: &str| BASE.iter().find(|(n, _)| *n == k).map(|(_, v)| *v);
        assert_eq!(get("audio"), Some("no"));
        assert_eq!(get("config"), Some("no"));
        assert_eq!(get("vo"), Some("libmpv"));
        assert_eq!(get("loop-file"), Some("inf"));
    }

    #[test]
    fn modos() {
        assert!(mode(FitMode::Fill).contains(&("panscan", "1.0")));
        assert!(mode(FitMode::Stretch).contains(&("keepaspect", "no")));
        assert!(mode(FitMode::Center).contains(&("video-unscaled", "yes")));
        // Cada modo deja las tres opciones en un valor conocido (al cambiar de modo no queda
        // nada del anterior).
        for m in FitMode::ALL {
            let names: Vec<_> = mode(m).iter().map(|(n, _)| *n).collect();
            assert_eq!(names, ["keepaspect", "panscan", "video-unscaled"]);
        }
    }

    #[test]
    fn girar() {
        // Dos píxeles, uno al lado del otro: A B.
        let ab = [[1u8; 4], [2; 4]].concat();
        let first = |d| {
            let (px, size) = rotate(ab.clone(), (2, 1), d);
            (px[0], size)
        };
        assert_eq!(first(0), (1, (2, 1)));
        assert_eq!(first(90), (1, (1, 2))); // A queda arriba
        assert_eq!(first(180), (2, (2, 1)));
        assert_eq!(first(270), (2, (1, 2))); // B queda arriba
    }

    #[test]
    fn tamano_de_la_miniatura() {
        let cover = (640, 360);
        assert_eq!(still_size((3840, 2160), cover), (640, 360));
        // Vertical: cubre el ancho.
        assert_eq!(still_size((1080, 1920), cover), (640, 1138));
        // Ultra ancho: cubre el alto.
        assert_eq!(still_size((3440, 1440), cover), (860, 360));
        // Chico: no se agranda. Muy alargado: tiene tope.
        assert_eq!(still_size((320, 180), cover), (320, 180));
        assert_eq!(still_size((10000, 100), cover), (1280, 13));
    }

    #[test]
    fn errores_de_fin_de_archivo() {
        assert_eq!(end_file_code(0, 0), None); // fin normal
        assert_eq!(end_file_code(2, 0), None); // detenido
        assert_eq!(end_file_code(4, -17), Some("video_no_decoder"));
        assert_eq!(end_file_code(4, -13), Some("video_unplayable"));
    }
}
