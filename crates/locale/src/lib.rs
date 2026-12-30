//! Idioma del sistema, para los textos que no dibuja la ventana: `miraishin-ctl` y el aviso de
//! que falta WebView2.

/// `LC_ALL`, si no `LANG`, y si no, en Windows (que no las tiene), el idioma de sus menús.
pub fn system() -> Option<String> {
    let var = |name| std::env::var(name).ok();
    choose(var("LC_ALL"), var("LANG"), menus())
}

fn choose(lc_all: Option<String>, lang: Option<String>, menus: Option<&str>) -> Option<String> {
    let set = |v: Option<String>| v.filter(|v| !v.is_empty());
    set(lc_all).or(set(lang)).or(menus.map(str::to_owned))
}

/// El idioma en que Windows muestra sus menús: `es`, o `en` para cualquier otro.
#[cfg(windows)]
pub fn menus() -> Option<&'static str> {
    #[link(name = "kernel32")]
    extern "system" {
        fn GetUserDefaultUILanguage() -> u16;
    }
    // SAFETY: no recibe nada y solo devuelve un número.
    Some(from_windows(unsafe { GetUserDefaultUILanguage() }))
}

/// Fuera de Windows el idioma sale solo de las variables.
#[cfg(not(windows))]
pub fn menus() -> Option<&'static str> {
    None
}

#[cfg(any(windows, test))]
fn from_windows(language: u16) -> &'static str {
    // Los 10 bits bajos son el idioma, sin el país.
    const SPANISH: u16 = 0x0a;
    if language & 0x3ff == SPANISH {
        "es"
    } else {
        "en"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn el_numero_de_windows_dice_el_idioma_sin_el_pais() {
        // España (tradicional y moderno), México, Argentina y Perú.
        for spanish in [0x040a, 0x0c0a, 0x080a, 0x2c0a, 0x280a] {
            assert_eq!(from_windows(spanish), "es", "{spanish:#06x}");
        }
        // Inglés, portugués de Brasil, catalán y japonés.
        for other in [0x0409, 0x0416, 0x0403, 0x0411] {
            assert_eq!(from_windows(other), "en", "{other:#06x}");
        }
    }

    #[test]
    fn mandan_las_variables_y_despues_windows() {
        let s = |v: &str| Some(v.to_owned());
        assert_eq!(choose(s("en_US"), s("es_PE"), Some("es")), s("en_US"));
        assert_eq!(choose(None, s("en_US"), Some("es")), s("en_US"));
        assert_eq!(choose(s(""), s(""), Some("es")), s("es"));
        assert_eq!(choose(None, None, Some("es")), s("es"));
        // Linux sin variables: sin idioma, que `miraishin-store` toma como inglés.
        assert_eq!(choose(None, None, None), None);
    }

    #[test]
    fn solo_windows_dice_el_idioma_de_sus_menus() {
        assert_eq!(menus().is_some(), cfg!(windows));
    }
}
