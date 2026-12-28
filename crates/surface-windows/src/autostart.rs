//! La clave `Run` de la persona (fase 4.6): lo que Windows abre al iniciar sesión.

use windows_sys::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS};
use windows_sys::Win32::System::Registry::{
    RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW, HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_SZ,
};

const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";

/// La orden guardada con ese nombre, si hay.
pub fn get(name: &str) -> Option<String> {
    let (key, name) = (wide(RUN), wide(name));
    // La clave `Run` no pasa de 260 caracteres; el doble alcanza de sobra.
    let mut text = [0u16; 520];
    let mut bytes = std::mem::size_of_val(&text) as u32;
    // SAFETY: los textos terminan en cero y `bytes` es el tamaño real de `text`.
    let code = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            name.as_ptr(),
            RRF_RT_REG_SZ,
            std::ptr::null_mut(),
            text.as_mut_ptr().cast(),
            &mut bytes,
        )
    };
    let end = text.iter().position(|c| *c == 0).unwrap_or(text.len());
    (code == ERROR_SUCCESS).then(|| String::from_utf16_lossy(&text[..end]))
}

pub fn set(name: &str, command: &str) -> bool {
    let (key, name, text) = (wide(RUN), wide(name), wide(command));
    // SAFETY: los textos terminan en cero; el tamaño va en bytes y cuenta ese cero.
    let code = unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            name.as_ptr(),
            REG_SZ,
            text.as_ptr().cast(),
            std::mem::size_of_val(text.as_slice()) as u32,
        )
    };
    code == ERROR_SUCCESS
}

/// Si no estaba, también vale.
pub fn remove(name: &str) -> bool {
    let (key, name) = (wide(RUN), wide(name));
    // SAFETY: los textos terminan en cero.
    let code = unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr()) };
    code == ERROR_SUCCESS || code == ERROR_FILE_NOT_FOUND
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}
