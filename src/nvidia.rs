//! Consulta a NVAPI si la gráfica manda el color completo (0-255) o el limitado de los televisores (16-235).
use std::{ffi::CString, mem::transmute};
use windows_sys::{
    Win32::System::LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW},
    core::{s, w},
};

type Query = unsafe extern "C" fn(u32) -> *const ();

/// `Some(true)` si es limitado; `None` si no hay NVIDIA o no contesta.
pub fn limited_range(display: &str) -> Option<bool> {
    let name = CString::new(display).ok()?;
    unsafe {
        let dll = LoadLibraryExW(w!("nvapi64.dll"), std::ptr::null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32);
        if dll.is_null() {
            return None;
        }
        let query: Query = transmute(GetProcAddress(dll, s!("nvapi_QueryInterface"))?);
        let find = |id| Some(query(id)).filter(|p| !p.is_null());
        let init: unsafe extern "C" fn() -> i32 = transmute(find(0x0150_E828)?);
        let id_by_name: unsafe extern "C" fn(*const i8, *mut u32) -> i32 = transmute(find(0xAE45_7190)?);
        let color: unsafe extern "C" fn(u32, *mut u32) -> i32 = transmute(find(0x92F9_D80D)?);
        let mut id = 0;
        if init() != 0 || id_by_name(name.as_ptr(), &mut id) != 0 {
            return None;
        }
        // NV_COLOR_DATA v5: versión, tamaño (u16) y orden (1 = leer), formato/colorimetría/rango, y tres campos más.
        let mut data = [24 | 5 << 16, 24 | 1 << 16, 0u32, 0, 0, 0];
        if color(id, data.as_mut_ptr()) == 0 {
            return Some(data[2] >> 16 & 0xFF == 1);
        }
        // Sin bloque de televisor en el EDID la señal es de PC (DVI): no hay control de color y siempre va completa.
        // NV_HDMI_SUPPORT_INFO v2: versión, indicadores (bit 7 = HDMI) y revisión del bloque CEA-861.
        let support: unsafe extern "C" fn(*const (), u32, *mut u32) -> i32 = transmute(find(0x6AE1_6EC3)?);
        let mut info = [12 | 2 << 16, 0u32, 0];
        let ok = support(std::ptr::null(), id, info.as_mut_ptr()) == 0;
        (ok && info[1] >> 7 & 1 == 0 && info[2] == 0).then_some(false)
    }
}
