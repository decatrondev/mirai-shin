//! Reglas para importar un archivo suelto (fase 4.2): qué tipo de fondo es, cómo se llama su
//! carpeta y qué dice su `manifest.json`. Copiar los archivos lo hace el daemon.

use serde_json::json;

use crate::manifest::{WallpaperKind, IMAGE_EXTENSIONS, SCHEMA_VERSION, VIDEO_EXTENSIONS};

/// Largos máximos (en caracteres), para que el nombre de la carpeta sirva en todos los sistemas.
const MAX_SLUG: usize = 48;
const MAX_TITLE: usize = 120;

/// Tipo de fondo y extensión (en minúsculas) según el nombre del archivo.
pub fn kind_of(file_name: &str) -> Option<(WallpaperKind, String)> {
    let ext = file_name.rsplit_once('.')?.1.to_ascii_lowercase();
    if IMAGE_EXTENSIONS.contains(&ext.as_str()) {
        Some((WallpaperKind::Image, ext))
    } else if VIDEO_EXTENSIONS.contains(&ext.as_str()) {
        Some((WallpaperKind::Video, ext))
    } else {
        None
    }
}

/// Título a partir del nombre del archivo: sin extensión y con espacios en vez de `_`.
/// Vacío si no queda nada legible.
pub fn title_of(file_name: &str) -> String {
    let stem = file_name.rsplit_once('.').map_or(file_name, |(s, _)| s);
    let clean: String = stem
        .chars()
        .map(|c| if c == '_' || c.is_control() { ' ' } else { c })
        .collect();
    let words: Vec<&str> = clean.split_whitespace().collect();
    words.join(" ").chars().take(MAX_TITLE).collect()
}

/// Nombre de carpeta: letras sin tilde, números y guiones. Un título sin letras latinas
/// (por ejemplo, en japonés) da `wallpaper`: el título completo va en el manifiesto.
pub fn slug_of(title: &str) -> String {
    let mut out = String::new();
    for c in title.chars().flat_map(char::to_lowercase) {
        let c = match c {
            'á' | 'à' | 'ä' | 'â' | 'ã' | 'å' => 'a',
            'é' | 'è' | 'ë' | 'ê' => 'e',
            'í' | 'ì' | 'ï' | 'î' => 'i',
            'ó' | 'ò' | 'ö' | 'ô' | 'õ' => 'o',
            'ú' | 'ù' | 'ü' | 'û' => 'u',
            'ñ' => 'n',
            'ç' => 'c',
            c => c,
        };
        if c.is_ascii_alphanumeric() {
            out.push(c);
        } else if !out.is_empty() && !out.ends_with('-') {
            out.push('-');
        }
        if out.len() >= MAX_SLUG {
            break;
        }
    }
    let slug = out.trim_matches('-');
    if slug.is_empty() || is_reserved(slug) {
        return "wallpaper".into();
    }
    slug.to_string()
}

/// Nombres que Windows no deja usar.
fn is_reserved(slug: &str) -> bool {
    matches!(slug, "con" | "prn" | "aux" | "nul")
        || (slug.len() == 4
            && (slug.starts_with("com") || slug.starts_with("lpt"))
            && slug.ends_with(|c: char| c.is_ascii_digit()))
}

/// El primer nombre libre: `lluvia`, `lluvia-2`, `lluvia-3`…
pub fn free_name(slug: &str, taken: impl Fn(&str) -> bool) -> String {
    if !taken(slug) {
        return slug.to_string();
    }
    (2u64..)
        .map(|n| format!("{slug}-{n}"))
        .find(|name| !taken(name))
        .unwrap_or_else(|| slug.to_string())
}

/// Texto del `manifest.json`.
pub fn manifest_text(id: &str, kind: WallpaperKind, file: &str, title: &str) -> String {
    let value = json!({
        "schema_version": SCHEMA_VERSION,
        "id": id,
        "type": kind.as_str(),
        "file": file,
        "title": title,
    });
    format!("{value:#}\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::manifest::validate;

    #[test]
    fn tipo_por_extension() {
        let kind = |n: &str| kind_of(n).map(|(k, e)| (k.as_str(), e));
        assert_eq!(kind("a.MP4"), Some(("video", "mp4".into())));
        assert_eq!(kind("a.b.jpeg"), Some(("image", "jpeg".into())));
        assert_eq!(kind("a.gif"), None);
        assert_eq!(kind("sin extension"), None);
    }

    #[test]
    fn titulos() {
        assert_eq!(title_of("Lluvia_en  la_ciudad.mp4"), "Lluvia en la ciudad");
        assert_eq!(title_of("v1.2 final.png"), "v1.2 final");
        assert_eq!(title_of("___.png"), "");
        assert_eq!(
            title_of(&format!("{}.png", "ñ".repeat(300)))
                .chars()
                .count(),
            120
        );
    }

    #[test]
    fn carpetas() {
        assert_eq!(slug_of("Órbita lunar (4K)"), "orbita-lunar-4k");
        assert_eq!(slug_of("../../etc"), "etc");
        assert_eq!(slug_of("雨の街"), "wallpaper");
        assert_eq!(slug_of("CON"), "wallpaper");
        assert_eq!(slug_of("com1"), "wallpaper");
        assert_eq!(slug_of("comet"), "comet");
        assert!(slug_of(&"a b".repeat(100)).len() <= 48);
        let taken = ["mar", "mar-2"];
        assert_eq!(free_name("mar", |n| taken.contains(&n)), "mar-3");
        assert_eq!(free_name("sol", |n| taken.contains(&n)), "sol");
    }

    #[test]
    fn el_manifiesto_es_valido() {
        let text = manifest_text("mar", WallpaperKind::Image, "mar.png", "Mar \"azul\" \\ 1");
        let v = validate(&text, |f| f == "mar.png").unwrap();
        assert_eq!(v.manifest.title, "Mar \"azul\" \\ 1");
        assert!(!v.newer_schema);
    }
}
