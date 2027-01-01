//! Reglas de las etiquetas de la biblioteca (fase 4.13): cómo se escriben y cuándo dos son la
//! misma.

/// Largo máximo de una etiqueta, en caracteres.
pub const MAX_LENGTH: usize = 30;
/// Cuántas puede tener un fondo.
pub const MAX_PER_WALLPAPER: usize = 20;

/// Como se guarda: sin espacios de más ni caracteres raros, y recortada a `MAX_LENGTH`.
/// `None` si no queda nada.
pub fn clean(text: &str) -> Option<String> {
    let spaced: String = text
        .chars()
        .map(|c| if c.is_control() || c == ',' { ' ' } else { c })
        .collect();
    let words: Vec<&str> = spaced.split_whitespace().collect();
    let short: String = words.join(" ").chars().take(MAX_LENGTH).collect();
    let short = short.trim_end();
    (!short.is_empty()).then(|| short.to_string())
}

/// Con qué se comparan: «Canción», «cancion» y «CANCIÓN» son la misma. La ñ cuenta como otra
/// letra: «año» no es «ano».
pub fn key(tag: &str) -> String {
    let mut out = String::new();
    for c in tag.chars().flat_map(char::to_lowercase) {
        let letter = match c {
            'á' | 'à' | 'ä' | 'â' | 'ã' | 'å' => 'a',
            'é' | 'è' | 'ë' | 'ê' => 'e',
            'í' | 'ì' | 'ï' | 'î' => 'i',
            'ó' | 'ò' | 'ö' | 'ô' | 'õ' => 'o',
            'ú' | 'ù' | 'ü' | 'û' => 'u',
            // La tilde escrita aparte de su letra (así la guardan algunos sistemas).
            '\u{300}' | '\u{301}' | '\u{302}' | '\u{308}' => continue,
            '\u{303}' if out.ends_with('n') => {
                out.pop();
                'ñ'
            }
            '\u{303}' => continue,
            c => c,
        };
        out.push(letter);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn se_limpian() {
        assert_eq!(
            clean("  Lluvia   de noche\n"),
            Some("Lluvia de noche".into())
        );
        assert_eq!(clean("a,b"), Some("a b".into()));
        assert_eq!(clean(" \t , "), None);
        assert_eq!(clean(&"ñ".repeat(99)), Some("ñ".repeat(30)));
        // El corte no deja un espacio al final.
        assert_eq!(
            clean(&format!("{} b", "a".repeat(29))),
            Some("a".repeat(29))
        );
    }

    #[test]
    fn cuando_son_la_misma() {
        assert_eq!(key("Canción"), key("CANCION"));
        assert_eq!(key("cancio\u{301}n"), key("canción"));
        assert_ne!(key("año"), key("ano"));
        assert_eq!(key("an\u{303}o"), key("Año"));
        assert_eq!(key("雨"), "雨");
    }
}
