//! De qué programa es cada ventana (fase 4.11), para las reglas por app. Solo se mira mientras
//! hay una regla o alguien está eligiendo una app, y cada ventana una sola vez.

use std::collections::HashMap;
use std::ptr::null_mut;

use windows_sys::Win32::Foundation::{CloseHandle, HWND, INVALID_HANDLE_VALUE, LPARAM};
use windows_sys::Win32::Storage::FileSystem::{
    GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW,
};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows_sys::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{EnumChildWindows, GetWindowThreadProcessId};

use crate::layout::file_name;

/// Un programa: su `.exe` y el nombre para mostrar.
#[derive(Clone, PartialEq, Eq)]
pub struct App {
    pub exe: String,
    pub name: String,
}

/// Lo ya averiguado, por ventana. El número de proceso evita confundir una ventana nueva que
/// reciba el mismo identificador que una cerrada.
#[derive(Default)]
pub struct Apps(HashMap<isize, (u32, App)>);

impl Apps {
    /// El programa de una ventana. `store`: su marco es de Windows y el programa está adentro.
    pub unsafe fn of(&mut self, hwnd: HWND, pid: u32, store: bool) -> Option<App> {
        if let Some((known, app)) = self.0.get(&(hwnd as isize)) {
            if *known == pid {
                return Some(app.clone());
            }
        }
        // Un marco sin programa adentro es de una app de la tienda ya cerrada.
        let owner = if store { inner(hwnd, pid)? } else { pid };
        let app = program(owner)?;
        self.0.insert(hwnd as isize, (pid, app.clone()));
        Some(app)
    }

    /// Olvida las ventanas que ya no están.
    pub fn keep(&mut self, open: impl Fn(isize) -> bool) {
        self.0.retain(|hwnd, _| open(*hwnd));
    }
}

/// El proceso de la ventana de adentro, si es otro que el del marco.
unsafe fn inner(frame: HWND, frame_pid: u32) -> Option<u32> {
    struct Search {
        frame: u32,
        found: u32,
    }
    unsafe extern "system" fn each(hwnd: HWND, data: LPARAM) -> i32 {
        let search = &mut *(data as *mut Search);
        let mut pid = 0;
        GetWindowThreadProcessId(hwnd, &mut pid);
        if pid != 0 && pid != search.frame {
            search.found = pid;
            return 0;
        }
        1
    }
    let mut search = Search {
        frame: frame_pid,
        found: 0,
    };
    EnumChildWindows(frame, Some(each), &mut search as *mut _ as LPARAM);
    (search.found != 0).then_some(search.found)
}

unsafe fn program(pid: u32) -> Option<App> {
    if let Some(path) = path_of(pid) {
        let exe = file_name(&path).to_string();
        let name = description(&path).unwrap_or_else(|| exe.clone());
        return Some(App { exe, name });
    }
    // Un juego con antitrampas puede no dejar ver su ruta: la lista de procesos trae el nombre.
    let exe = listed_name(pid)?;
    Some(App {
        name: exe.clone(),
        exe,
    })
}

unsafe fn path_of(pid: u32) -> Option<String> {
    let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
    if process.is_null() {
        return None;
    }
    let mut text = [0u16; 1024];
    let mut len = text.len() as u32;
    let ok = QueryFullProcessImageNameW(process, 0, text.as_mut_ptr(), &mut len) != 0;
    CloseHandle(process);
    ok.then(|| String::from_utf16_lossy(&text[..len as usize]))
        .filter(|p| !file_name(p).is_empty())
}

unsafe fn listed_name(pid: u32) -> Option<String> {
    let list = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
    if list == INVALID_HANDLE_VALUE {
        return None;
    }
    let mut entry: PROCESSENTRY32W = std::mem::zeroed();
    entry.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
    let mut found = None;
    let mut more = Process32FirstW(list, &mut entry) != 0;
    while more && found.is_none() {
        if entry.th32ProcessID == pid {
            found = Some(until_zero(&entry.szExeFile));
        }
        more = Process32NextW(list, &mut entry) != 0;
    }
    CloseHandle(list);
    found.filter(|n| !n.is_empty())
}

/// El nombre que el programa trae escrito (`FileDescription`), como lo muestra el
/// administrador de tareas.
unsafe fn description(path: &str) -> Option<String> {
    let path = wide(path);
    let size = GetFileVersionInfoSizeW(path.as_ptr(), null_mut());
    // Lo normal son unos pocos KB.
    if size == 0 || size > 1 << 20 {
        return None;
    }
    let mut info = vec![0u8; size as usize];
    if GetFileVersionInfoW(path.as_ptr(), 0, size, info.as_mut_ptr().cast()) == 0 {
        return None;
    }
    let read = |key: &str| {
        let mut at = null_mut();
        let mut len = 0u32;
        let key = wide(key);
        let ok = VerQueryValueW(info.as_ptr().cast(), key.as_ptr(), &mut at, &mut len) != 0;
        (ok && !at.is_null() && len > 0).then_some((at as *const u16, len as usize))
    };
    // El idioma y la página de códigos del primer bloque: dos números de 16 bits.
    let (codes, bytes) = read("\\VarFileInfo\\Translation")?;
    if bytes < 4 {
        return None;
    }
    let (language, page) = (codes.read_unaligned(), codes.add(1).read_unaligned());
    let (text, chars) = read(&format!(
        "\\StringFileInfo\\{language:04x}{page:04x}\\FileDescription"
    ))?;
    let name = until_zero(std::slice::from_raw_parts(text, chars));
    let name = name.trim();
    (!name.is_empty()).then(|| name.to_string())
}

fn until_zero(text: &[u16]) -> String {
    let end = text.iter().position(|c| *c == 0).unwrap_or(text.len());
    String::from_utf16_lossy(&text[..end])
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn este_programa_y_uno_de_windows() {
        unsafe {
            let own = program(std::process::id()).expect("el proceso de la prueba");
            assert!(own.exe.to_lowercase().ends_with(".exe"), "{}", own.exe);
            assert_eq!(listed_name(std::process::id()), Some(own.exe));
            let dir = std::env::var("SystemRoot").unwrap();
            assert!(description(&format!("{dir}\\explorer.exe")).is_some());
            assert_eq!(description("C:\\no\\existe.exe"), None);
            assert!(listed_name(u32::MAX).is_none() && path_of(u32::MAX).is_none());
        }
    }
}
