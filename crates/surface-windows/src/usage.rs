//! Consumo del daemon en Windows (fase 4.7): procesador, memoria y tarjeta gráfica de este
//! programa y de los que abre para trabajar. No hace falta ningún permiso.
//!
//! La tarjeta gráfica sale de los contadores `GPU Engine` del sistema, los mismos del
//! Administrador de tareas (Windows 10 1709 en adelante).

use std::collections::{BTreeMap, BTreeSet};
use std::ptr::{null, null_mut};

use miraishin_core::usage::{
    adapter_of, gpu_from_counters, parse_gpu_instance, Adapter, AdapterId, Gpu, GpuCounter, Reading,
};
use windows_sys::Wdk::Graphics::Direct3D::{
    D3DKMTCloseAdapter, D3DKMTEnumAdapters2, D3DKMTQueryAdapterInfo, D3DKMT_ADAPTERINFO,
    D3DKMT_CLOSEADAPTER, D3DKMT_ENUMADAPTERS2, D3DKMT_QUERYADAPTERINFO, KMTQAITYPE_ADAPTERTYPE,
};
use windows_sys::Win32::Foundation::{CloseHandle, FILETIME, HANDLE, INVALID_HANDLE_VALUE};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows_sys::Win32::System::Performance::{
    PdhAddEnglishCounterW, PdhCloseQuery, PdhCollectQueryData, PdhGetRawCounterArrayW,
    PdhOpenQueryW, PDH_HCOUNTER, PDH_HQUERY, PDH_MORE_DATA, PDH_RAW_COUNTER_ITEM_W,
};
use windows_sys::Win32::System::ProcessStatus::{
    GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX,
    PROCESS_MEMORY_COUNTERS_EX2,
};
use windows_sys::Win32::System::Threading::{
    GetCurrentProcessId, GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
};

/// Bits de `D3DKMT_ADAPTERTYPE`: sirve para dibujar, y dibuja con el procesador.
const RENDER_SUPPORTED: u32 = 1;
const SOFTWARE_DEVICE: u32 = 1 << 2;

/// Mientras viva, el sistema tiene abierta la consulta de la tarjeta gráfica: soltarlo al dejar
/// de medir.
pub struct Probe {
    /// Los programas que el daemon abre para trabajar (`ffmpeg.exe`…), en minúsculas.
    helpers: Vec<String>,
    /// Los que se encontraron en la última búsqueda.
    running: Vec<u32>,
    gpu: Option<GpuQuery>,
}

impl Probe {
    pub fn new(helpers: Vec<String>) -> Self {
        Self {
            helpers: helpers.iter().map(|h| h.to_lowercase()).collect(),
            running: Vec::new(),
            gpu: GpuQuery::open(),
        }
    }

    /// `look`: si pudo haberse abierto algún programa. Buscarlos es casi todo lo que cuesta
    /// medir (recorre los procesos del equipo), así que sin motivo no se hace.
    pub fn read(&mut self, look: bool) -> Reading {
        // SAFETY: no recibe nada ni puede fallar.
        let me = unsafe { GetCurrentProcessId() };
        if look || !self.running.is_empty() {
            self.running = children(me, &self.helpers);
        }
        let pids: Vec<u32> = std::iter::once(me)
            .chain(self.running.iter().copied())
            .collect();
        let mut cpu = BTreeMap::new();
        let mut memory = None;
        for pid in &pids {
            let Some(process) = Process::open(*pid) else {
                continue;
            };
            if let Some(t) = process.cpu() {
                cpu.insert(*pid, t);
            }
            if let Some(m) = process.memory() {
                *memory.get_or_insert(0) += m;
            }
        }
        Reading {
            cpu,
            memory,
            gpu: self.gpu.as_mut().map_or(Gpu::Unknown, |g| g.read(&pids)),
        }
    }
}

struct Process(HANDLE);

impl Process {
    fn open(pid: u32) -> Option<Self> {
        // SAFETY: solo pide permiso para consultar; el resultado se comprueba.
        let h = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
        (!h.is_null()).then_some(Self(h))
    }

    /// Nanosegundos de procesador desde que empezó.
    fn cpu(&self) -> Option<u64> {
        let zero = FILETIME {
            dwLowDateTime: 0,
            dwHighDateTime: 0,
        };
        let (mut created, mut ended, mut kernel, mut user) = (zero, zero, zero, zero);
        // SAFETY: el proceso está abierto y los cuatro destinos son válidos.
        let ok = unsafe {
            GetProcessTimes(self.0, &mut created, &mut ended, &mut kernel, &mut user) != 0
        };
        let nanos =
            |t: FILETIME| ((u64::from(t.dwHighDateTime) << 32) | u64::from(t.dwLowDateTime)) * 100;
        ok.then(|| nanos(kernel) + nanos(user))
    }

    /// La memoria que ocupa solo él, como en el Administrador de tareas.
    fn memory(&self) -> Option<u64> {
        // SAFETY: las dos estructuras son datos simples, y el tamaño que se pasa es el suyo.
        unsafe {
            let mut new: PROCESS_MEMORY_COUNTERS_EX2 = std::mem::zeroed();
            let size = std::mem::size_of_val(&new) as u32;
            let to = (&raw mut new).cast::<PROCESS_MEMORY_COUNTERS>();
            if GetProcessMemoryInfo(self.0, to, size) != 0 && new.PrivateWorkingSetSize > 0 {
                return Some(new.PrivateWorkingSetSize as u64);
            }
            // Antes de Windows 10 22H2 no está: se usa la reservada, que es un poco más.
            let mut old: PROCESS_MEMORY_COUNTERS_EX = std::mem::zeroed();
            let size = std::mem::size_of_val(&old) as u32;
            let to = (&raw mut old).cast::<PROCESS_MEMORY_COUNTERS>();
            (GetProcessMemoryInfo(self.0, to, size) != 0).then_some(old.PrivateUsage as u64)
        }
    }
}

impl Drop for Process {
    fn drop(&mut self) {
        // SAFETY: se abrió en `open` y no se usa más.
        unsafe { CloseHandle(self.0) };
    }
}

/// Los procesos que abrió `parent` y se llaman como alguno de `names`.
fn children(parent: u32, names: &[String]) -> Vec<u32> {
    let mut found = Vec::new();
    // SAFETY: la foto se comprueba y se cierra; `entry` lleva su tamaño, como pide la función.
    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snapshot == INVALID_HANDLE_VALUE {
            return found;
        }
        let mut entry: PROCESSENTRY32W = std::mem::zeroed();
        entry.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        let mut more = Process32FirstW(snapshot, &mut entry) != 0;
        while more {
            if entry.th32ParentProcessID == parent {
                let end = entry.szExeFile.iter().position(|c| *c == 0);
                let name = String::from_utf16_lossy(&entry.szExeFile[..end.unwrap_or(0)]);
                if names.contains(&name.to_lowercase()) {
                    found.push(entry.th32ProcessID);
                }
            }
            more = Process32NextW(snapshot, &mut entry) != 0;
        }
        CloseHandle(snapshot);
    }
    found
}

struct GpuQuery {
    query: PDH_HQUERY,
    counter: PDH_HCOUNTER,
    /// `u64` para que quede alineado para `PDH_RAW_COUNTER_ITEM_W`.
    buffer: Vec<u64>,
    adapters: Vec<Adapter>,
    /// Los que nombraban los contadores cuando se preguntó por ellos.
    seen: BTreeSet<AdapterId>,
}

impl GpuQuery {
    fn open() -> Option<Self> {
        let path: Vec<u16> = r"\GPU Engine(*)\Running Time"
            .encode_utf16()
            .chain([0])
            .collect();
        let (mut query, mut counter): (PDH_HQUERY, PDH_HCOUNTER) = (null_mut(), null_mut());
        // SAFETY: el texto termina en cero y los destinos son válidos; si algo falla, se cierra.
        unsafe {
            if PdhOpenQueryW(null(), 0, &mut query) != 0 {
                return None;
            }
            if PdhAddEnglishCounterW(query, path.as_ptr(), 0, &mut counter) != 0 {
                PdhCloseQuery(query);
                return None;
            }
        }
        Some(Self {
            query,
            counter,
            buffer: Vec::new(),
            adapters: Vec::new(),
            seen: BTreeSet::new(),
        })
    }

    fn read(&mut self, pids: &[u32]) -> Gpu {
        // SAFETY: la consulta sigue abierta. `items` apunta dentro de `buffer`, que no se toca
        // mientras se leen, y los nombres que trae terminan en cero dentro de ese mismo espacio.
        unsafe {
            if PdhCollectQueryData(self.query) != 0 {
                return Gpu::Unknown;
            }
            let (mut bytes, mut count) = ((self.buffer.len() * 8) as u32, 0);
            loop {
                let items = self.buffer.as_mut_ptr().cast::<PDH_RAW_COUNTER_ITEM_W>();
                let to = if bytes == 0 { null_mut() } else { items };
                match PdhGetRawCounterArrayW(self.counter, &mut bytes, &mut count, to) {
                    0 => break,
                    PDH_MORE_DATA if bytes as usize > self.buffer.len() * 8 => {
                        // Con lugar de sobra: entre lectura y lectura aparecen programas.
                        self.buffer.resize(bytes as usize / 8 + 1024, 0);
                        bytes = (self.buffer.len() * 8) as u32;
                    }
                    _ => return Gpu::Unknown,
                }
            }
            // Sin contadores, el sistema puede no haber tocado el espacio: no se arma la lista.
            if count == 0 {
                return Gpu::Unknown;
            }
            let items = std::slice::from_raw_parts(
                self.buffer.as_ptr().cast::<PDH_RAW_COUNTER_ITEM_W>(),
                count as usize,
            );
            let mut counters = Vec::with_capacity(items.len());
            for item in items {
                let mut len = 0;
                while *item.szName.add(len) != 0 {
                    len += 1;
                }
                let name = String::from_utf16_lossy(std::slice::from_raw_parts(item.szName, len));
                if let Some((pid, key)) = parse_gpu_instance(&name) {
                    // Viene en unidades de 100 nanosegundos.
                    let busy = (item.RawValue.FirstValue.max(0) as u64).saturating_mul(100);
                    counters.push(GpuCounter { pid, key, busy });
                }
            }
            self.refresh_adapters(&counters);
            gpu_from_counters(counters, &self.adapters, pids)
        }
    }

    /// Vuelve a preguntar solo si aparece uno que no se conoce: el número cambia al reiniciarse
    /// el controlador o al conectar otra tarjeta.
    fn refresh_adapters(&mut self, counters: &[GpuCounter]) {
        let seen: BTreeSet<_> = counters.iter().filter_map(|c| adapter_of(&c.key)).collect();
        if !seen.is_subset(&self.seen) {
            self.adapters = adapters();
            self.seen = seen;
        }
    }
}

/// Los adaptadores gráficos del equipo. Vacío si no se pudo saber.
fn adapters() -> Vec<Adapter> {
    // SAFETY: la primera llamada, sin destino, dice cuántos hay; la segunda llena una lista de
    // ese tamaño. Cada adaptador queda abierto, y se cierra después de preguntarle su tipo, que
    // es un número de 32 bits.
    unsafe {
        let mut list: D3DKMT_ENUMADAPTERS2 = std::mem::zeroed();
        if D3DKMTEnumAdapters2(&mut list) < 0 || list.NumAdapters == 0 {
            return Vec::new();
        }
        let mut infos: Vec<D3DKMT_ADAPTERINFO> =
            vec![std::mem::zeroed(); list.NumAdapters as usize];
        list.pAdapters = infos.as_mut_ptr();
        if D3DKMTEnumAdapters2(&mut list) < 0 {
            return Vec::new();
        }
        infos.truncate(list.NumAdapters as usize);
        let mut found = Vec::new();
        for info in infos {
            let mut kind = 0u32;
            let mut query: D3DKMT_QUERYADAPTERINFO = std::mem::zeroed();
            query.hAdapter = info.hAdapter;
            query.Type = KMTQAITYPE_ADAPTERTYPE;
            query.pPrivateDriverData = (&raw mut kind).cast();
            query.PrivateDriverDataSize = std::mem::size_of_val(&kind) as u32;
            let known = D3DKMTQueryAdapterInfo(&mut query) >= 0;
            D3DKMTCloseAdapter(&D3DKMT_CLOSEADAPTER {
                hAdapter: info.hAdapter,
            });
            if known {
                found.push(Adapter {
                    id: (info.AdapterLuid.HighPart as u32, info.AdapterLuid.LowPart),
                    renders: kind & RENDER_SUPPORTED != 0,
                    software: kind & SOFTWARE_DEVICE != 0,
                });
            }
        }
        found
    }
}

impl Drop for GpuQuery {
    fn drop(&mut self) {
        // SAFETY: se abrió en `open` y no se usa más.
        unsafe { PdhCloseQuery(self.query) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use miraishin_core::usage::between;
    use std::time::{Duration, Instant};

    #[test]
    fn se_mide_a_si_mismo() {
        let mut probe = Probe::new(vec!["ffmpeg.exe".into()]);
        let (before, start) = (probe.read(true), Instant::now());
        while start.elapsed() < Duration::from_millis(300) {
            std::hint::black_box(0);
        }
        let now = probe.read(false);
        // Con un solo hilo ocupado, cerca del 100 % de un procesador de un hilo.
        let u = between(&before, &now, start.elapsed(), 1);
        assert!(u.cpu.unwrap() > 30.0, "{u:?}");
        assert!(u.memory.unwrap() > 100_000, "{u:?}");
    }

    /// «Microsoft Basic Render Driver» está en todos los Windows y no es una tarjeta.
    #[test]
    fn reconoce_al_que_dibuja_con_el_procesador() {
        let found = adapters();
        println!("{found:x?}");
        assert!(found.iter().any(|a| a.software), "{found:x?}");
    }

    #[test]
    fn encuentra_solo_a_sus_ayudantes() {
        let mut child = std::process::Command::new("ping")
            .args(["-n", "5", "127.0.0.1"])
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let me = std::process::id();
        let found = children(me, &["ping.exe".into()]);
        let others = children(me, &["ffmpeg.exe".into()]);
        let _ = child.kill();
        let _ = child.wait();
        assert_eq!(found, [child.id()]);
        assert!(others.is_empty());
    }
}
