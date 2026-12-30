//! Sin WebView2 no hay ventana donde avisar: se dice con un cuadro de Windows, en el idioma del
//! sistema. Windows 11 lo trae; en Windows 10 puede faltar.

use miraishin_app_bridge::open_url;
use rfd::{MessageButtons, MessageDialog, MessageDialogResult, MessageLevel};
use serde_json::Value;

/// La página oficial de Microsoft.
const URL: &str = "https://developer.microsoft.com/microsoft-edge/webview2/";

pub fn missing() -> bool {
    tauri::webview_version().is_err()
}

/// Dice qué falta y ofrece abrir la página para instalarlo.
pub fn explain() {
    let answer = MessageDialog::new()
        .set_level(MessageLevel::Warning)
        .set_title(&miraishin_brand::get().name)
        .set_description(text(system_is_spanish()))
        .set_buttons(MessageButtons::YesNo)
        .show();
    if answer == MessageDialogResult::Yes {
        // Si el navegador no abre, la dirección ya se leyó en el cuadro.
        let _ = open_url(URL);
    }
}

fn text(spanish: bool) -> String {
    let file = if spanish {
        include_str!("../../../../packages/i18n/locales/es/native.json")
    } else {
        include_str!("../../../../packages/i18n/locales/en/native.json")
    };
    let texts: Value = serde_json::from_str(file).unwrap_or_default();
    texts["webview2"]["missing"]
        .as_str()
        .unwrap_or("WebView2: {{url}}")
        .replace("{{brand}}", &miraishin_brand::get().name)
        .replace("{{url}}", URL)
}

/// El idioma en que Windows muestra sus menús.
fn system_is_spanish() -> bool {
    #[link(name = "kernel32")]
    extern "system" {
        fn GetUserDefaultUILanguage() -> u16;
    }
    // SAFETY: no recibe nada y solo devuelve un número.
    let language = unsafe { GetUserDefaultUILanguage() };
    // Los 10 bits bajos son el idioma, sin el país.
    const LANG_SPANISH: u16 = 0x0a;
    language & 0x3ff == LANG_SPANISH
}

#[cfg(test)]
mod tests {
    #[test]
    fn el_aviso_dice_que_falta_y_donde_esta() {
        for spanish in [true, false] {
            let text = super::text(spanish);
            assert!(text.contains(super::URL) && text.contains("WebView2"));
            assert!(text.contains(&miraishin_brand::get().name));
            assert!(!text.contains("{{"));
        }
        assert_ne!(super::text(true), super::text(false));
    }
}
