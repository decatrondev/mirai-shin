//! El icono del área de notificación de Windows. La ventana es invisible: solo recibe los clics.

use crate::link::{End, Link};
use crate::menu::{Ask, Item, Known};
use crate::{ask, Start, PATIENCE};
use std::cell::RefCell;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use tokio::sync::{mpsc, watch};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::HiDpi::{
    GetDpiForSystem, GetSystemMetricsForDpi, SetProcessDpiAwarenessContext,
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows_sys::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_SHOWTIP, NIF_TIP, NIM_ADD, NIM_DELETE,
    NIM_SETVERSION, NIN_SELECT, NOTIFYICONDATAW, NOTIFYICON_VERSION_4,
};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

/// Un clic en el icono.
const CLICK: u32 = WM_APP;
/// Se terminó la conexión: a cerrar.
const LEAVE: u32 = WM_APP + 1;
/// Enter o espacio con el icono elegido (`NIN_KEYSELECT`).
const KEY_SELECT: u32 = NIN_SELECT | 1;
/// Al iniciar sesión, la barra puede tardar en estar lista: se insiste.
const RETRY_TIMER: usize = 1;
const RETRY_MS: u32 = 3000;

struct Icon {
    menu: Arc<Mutex<Vec<Item>>>,
    exe: PathBuf,
    asks: mpsc::UnboundedSender<Ask>,
    visible: watch::Sender<Option<bool>>,
    /// Windows lo manda cuando la barra de tareas se abre otra vez: los iconos se perdieron.
    taskbar_created: u32,
}

thread_local! {
    // Todo lo de la ventana pasa en su hilo.
    static ICON: RefCell<Option<Icon>> = const { RefCell::new(None) };
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

fn data(window: HWND) -> NOTIFYICONDATAW {
    NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: window,
        uID: 1,
        ..Default::default()
    }
}

/// Pone el icono. Devuelve si Windows lo aceptó.
fn add(window: HWND) -> bool {
    let mut d = data(window);
    d.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP | NIF_SHOWTIP;
    d.uCallbackMessage = CLICK;
    let name = wide(&miraishin_brand::get().name);
    let last = d.szTip.len() - 1;
    for (to, from) in d.szTip[..last].iter_mut().zip(name) {
        *to = from;
    }
    // SAFETY: `d` vive durante las llamadas; el dibujo 1 es el del propio programa y se comparte
    // (LR_SHARED), así que no hay que soltarlo.
    unsafe {
        let dpi = GetDpiForSystem();
        d.hIcon = LoadImageW(
            GetModuleHandleW(std::ptr::null()),
            1 as _,
            IMAGE_ICON,
            GetSystemMetricsForDpi(SM_CXSMICON, dpi),
            GetSystemMetricsForDpi(SM_CYSMICON, dpi),
            LR_SHARED,
        );
        // Si este proceso ya lo tenía puesto, `NIM_ADD` falla: se empieza de nuevo.
        Shell_NotifyIconW(NIM_DELETE, &d);
        if Shell_NotifyIconW(NIM_ADD, &d) == 0 {
            return false;
        }
        d.Anonymous.uVersion = NOTIFYICON_VERSION_4;
        Shell_NotifyIconW(NIM_SETVERSION, &d);
    }
    true
}

/// Pone el icono, avisa si se ve y, si no se pudo, lo intenta otra vez más tarde.
fn place(window: HWND) {
    let placed = add(window);
    with_icon(|icon| {
        icon.visible.send_replace(Some(placed));
    });
    // SAFETY: la ventana es de este hilo.
    unsafe {
        if placed {
            KillTimer(window, RETRY_TIMER);
        } else {
            SetTimer(window, RETRY_TIMER, RETRY_MS, None);
        }
    }
}

fn with_icon<T>(f: impl FnOnce(&Icon) -> T) -> Option<T> {
    ICON.with(|i| i.borrow().as_ref().map(f))
}

/// Muestra el menú donde se hizo clic y hace lo que se eligió.
fn open_menu(window: HWND, x: i32, y: i32) {
    let Some(items) = with_icon(|icon| icon.menu.lock().unwrap_or_else(|e| e.into_inner()).clone())
    else {
        return;
    };
    // SAFETY: el menú se crea y se destruye aquí, y los textos viven hasta el final.
    let chosen = unsafe {
        let menu = CreatePopupMenu();
        if menu.is_null() {
            return;
        }
        for (n, item) in items.iter().enumerate() {
            if item.apart {
                AppendMenuW(menu, MF_SEPARATOR, 0, std::ptr::null());
            }
            // Un «&» solo marcaría la letra del atajo.
            let label = wide(&item.label.replace('&', "&&"));
            let state = if item.ask.is_some() { 0 } else { MF_GRAYED };
            AppendMenuW(menu, MF_STRING | state, n + 1, label.as_ptr());
        }
        if matches!(items.first(), Some(i) if i.ask.is_some()) {
            // Lo mismo que hace el clic: Windows lo muestra en negrita.
            SetMenuDefaultItem(menu, 1, 0);
        }
        // Sin esto, el menú no se cierra al hacer clic en otro lado (documentado por Microsoft).
        SetForegroundWindow(window);
        let align = if GetSystemMetrics(SM_MENUDROPALIGNMENT) != 0 {
            TPM_RIGHTALIGN
        } else {
            TPM_LEFTALIGN
        };
        let chosen = TrackPopupMenuEx(
            menu,
            align | TPM_BOTTOMALIGN | TPM_RIGHTBUTTON | TPM_RETURNCMD | TPM_NONOTIFY,
            x,
            y,
            window,
            std::ptr::null(),
        );
        PostMessageW(window, WM_NULL, 0, 0);
        DestroyMenu(menu);
        chosen
    };
    let item = usize::try_from(chosen - 1).ok().and_then(|n| items.get(n));
    if let Some(what) = item.and_then(|i| i.ask.clone()) {
        with_icon(|icon| ask(what, &icon.exe, &icon.asks));
    }
}

unsafe extern "system" fn handle(window: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match msg {
        CLICK => {
            // Versión 4: el aviso va en `l` y el lugar en `w`.
            match l as u32 & 0xffff {
                NIN_SELECT | KEY_SELECT => {
                    with_icon(|icon| ask(Ask::Open(None), &icon.exe, &icon.asks));
                }
                WM_CONTEXTMENU => {
                    let (x, y) = (w as i16, (w >> 16) as i16);
                    open_menu(window, x.into(), y.into());
                }
                _ => {}
            }
            0
        }
        WM_TIMER if w == RETRY_TIMER => {
            place(window);
            0
        }
        LEAVE | WM_CLOSE => {
            DestroyWindow(window);
            0
        }
        WM_DESTROY => {
            Shell_NotifyIconW(NIM_DELETE, &data(window));
            PostQuitMessage(0);
            0
        }
        _ if with_icon(|i| i.taskbar_created) == Some(msg) => {
            place(window);
            0
        }
        _ => DefWindowProcW(window, msg, w, l),
    }
}

pub fn run(start: Start) -> End {
    let menu = Arc::new(Mutex::new(start.known.menu()));
    let (asks_tx, asks) = mpsc::unbounded_channel();
    let (visible_tx, visible) = watch::channel(None);
    // SAFETY: la ventana y su clase son de este hilo, que atiende sus mensajes hasta el final.
    let window = unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let class = wide("miraishin-tray");
        let instance = GetModuleHandleW(std::ptr::null());
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(handle),
            hInstance: instance,
            lpszClassName: class.as_ptr(),
            ..Default::default()
        });
        // De primer nivel aunque no se vea: a una «solo de mensajes» no le llega TaskbarCreated.
        CreateWindowExW(
            0,
            class.as_ptr(),
            class.as_ptr(),
            0,
            0,
            0,
            0,
            0,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            instance,
            std::ptr::null(),
        )
    };
    if window.is_null() {
        return End::Lost;
    }
    ICON.set(Some(Icon {
        menu: menu.clone(),
        exe: start.exe,
        asks: asks_tx,
        visible: visible_tx,
        // SAFETY: solo registra un nombre.
        taskbar_created: unsafe { RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()) },
    }));
    place(window);

    let link = Link {
        endpoint: start.endpoint,
        token: start.token,
        patience: PATIENCE,
        asks,
        visible,
        show: move |known: &Known| {
            *menu.lock().unwrap_or_else(|e| e.into_inner()) = known.menu();
        },
    };
    let address = window as usize;
    let known = start.known;
    let link = std::thread::spawn(move || {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build();
        let end = runtime.map_or(End::Lost, |r| r.block_on(link.run(known)));
        // SAFETY: si la ventana ya no está, no hace nada.
        unsafe { PostMessageW(address as HWND, LEAVE, 0, 0) };
        end
    });
    // SAFETY: la espera de mensajes de siempre.
    unsafe {
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
            DispatchMessageW(&msg);
        }
    }
    // Suelta los canales: si se cerró la ventana y no la conexión, esta también termina.
    ICON.set(None);
    link.join().unwrap_or(End::Lost)
}
