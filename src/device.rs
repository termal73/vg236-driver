//! El monitor en Windows: encontrarlo, instalarle el driver y devolverlo al genérico.
use crate::{
    edid::Edid,
    package::{self, HARDWARE_ID, ICM, INF, PROVIDER},
    sign,
    win::{check, last_error, wide},
};
use std::{
    ffi::OsString,
    fs,
    os::windows::ffi::OsStringExt,
    path::{Path, PathBuf},
    ptr,
};
use windows_registry::LOCAL_MACHINE;
use windows_sys::Win32::{
    Devices::DeviceAndDriverInstallation::*, Graphics::Gdi::*, System::SystemInformation::GetSystemWindowsDirectoryW,
    UI::ColorSystem::UninstallColorProfileW,
};

const ENUM: &str = r"SYSTEM\CurrentControlSet\Enum\DISPLAY\ACI23F7";
const CLASS: &str = r"SYSTEM\CurrentControlSet\Control\Class";

pub struct Monitor {
    pub edid: Edid,
    pub overridden: bool,
    pub provider: String,
    pub version: String,
    pub max_resolution: String,
    pub profile: Option<String>,
}

fn instances() -> Vec<String> {
    LOCAL_MACHINE.open(ENUM).and_then(|k| Ok(k.keys()?.collect())).unwrap_or_default()
}

fn is_present(instance: &str) -> bool {
    let id = wide(format!(r"DISPLAY\ACI23F7\{instance}"));
    let mut node = 0;
    unsafe { CM_Locate_DevNodeW(&mut node, id.as_ptr(), CM_LOCATE_DEVNODE_NORMAL) == CR_SUCCESS }
}

pub fn find() -> Result<Monitor, String> {
    let instance = instances().into_iter().find(|i| is_present(i)).ok_or("No encuentro el ASUS VG236 conectado.")?;
    let device = LOCAL_MACHINE.open(format!(r"{ENUM}\{instance}")).map_err(|e| e.to_string())?;
    let params = device.open("Device Parameters").map_err(|e| e.to_string())?;
    let raw = params.get_value("EDID").map_err(|e| format!("No puedo leer el EDID: {e}"))?;
    let driver = device.get_string("Driver").and_then(|d| LOCAL_MACHINE.open(format!(r"{CLASS}\{d}"))).ok();
    let text = |name: &str| driver.as_ref().and_then(|d| d.get_string(name).ok());
    Ok(Monitor {
        edid: Edid::parse(&raw)?,
        overridden: params.open("EDID_OVERRIDE").is_ok(),
        provider: text("ProviderName").unwrap_or_else(|| "ninguno".into()),
        version: text("DriverVersion").unwrap_or_default(),
        max_resolution: text("MaxResolution").unwrap_or_else(|| "sin definir".into()),
        profile: text("ICMProfile"),
    })
}

/// Nombre de la salida (`\\.\DISPLAY2`) y su modo actual.
pub fn output() -> Option<(String, String)> {
    let text = |s: &[u16]| String::from_utf16_lossy(&s[..s.iter().position(|c| *c == 0).unwrap_or(s.len())]);
    unsafe {
        for i in 0.. {
            let mut adapter = DISPLAY_DEVICEW { cb: size_of::<DISPLAY_DEVICEW>() as u32, ..Default::default() };
            if EnumDisplayDevicesW(ptr::null(), i, &mut adapter, 0) == 0 {
                break;
            }
            let mut monitor = adapter;
            let mut n = 0;
            while EnumDisplayDevicesW(adapter.DeviceName.as_ptr(), n, &mut monitor, 0) != 0 {
                n += 1;
                if !text(&monitor.DeviceID).to_uppercase().starts_with(HARDWARE_ID) {
                    continue;
                }
                let mut mode = DEVMODEW { dmSize: size_of::<DEVMODEW>() as u16, ..Default::default() };
                if EnumDisplaySettingsW(adapter.DeviceName.as_ptr(), ENUM_CURRENT_SETTINGS, &mut mode) != 0 {
                    let now = format!("{}x{} a {} Hz", mode.dmPelsWidth, mode.dmPelsHeight, mode.dmDisplayFrequency);
                    return Some((text(&adapter.DeviceName), now));
                }
            }
        }
    }
    None
}

/// Carpeta de Windows según el sistema, no según las variables de entorno, que el usuario puede cambiar.
fn windows_dir() -> Result<PathBuf, String> {
    let mut buf = [0u16; 260];
    let n = unsafe { GetSystemWindowsDirectoryW(buf.as_mut_ptr(), buf.len() as u32) } as usize;
    if n == 0 || n >= buf.len() {
        return Err(last_error("No encuentro la carpeta de Windows"));
    }
    Ok(OsString::from_wide(&buf[..n]).into())
}

/// Paquetes de este driver que Windows tiene guardados (oemNN.inf).
fn installed() -> Result<Vec<PathBuf>, String> {
    let dir = windows_dir()?.join("INF");
    let files = fs::read_dir(&dir).map_err(|e| format!("No puedo leer {}: {e}", dir.display()))?;
    let mark = format!("Provider = \"{PROVIDER}\"");
    Ok(files
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            let name = p.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
            name.starts_with("oem")
                && name.ends_with(".inf")
                && fs::read(p).is_ok_and(|b| String::from_utf8_lossy(&b).contains(&mark))
        })
        .collect())
}

/// Borra un paquete guardado si ningún dispositivo lo usa.
fn forget(inf: &Path) {
    unsafe { SetupUninstallOEMInfW(wide(inf.file_name().unwrap_or_default()).as_ptr(), 0, ptr::null()) };
}

/// Instala el driver. Devuelve si Windows pide reiniciar.
pub fn install() -> Result<bool, String> {
    let monitor = find()?;
    let old = installed()?;
    let stamp = std::time::UNIX_EPOCH.elapsed().map_or(0, |d| d.as_nanos());
    // Directamente en la carpeta de Windows, donde solo escriben los administradores (en Windows\Temp, cualquiera).
    let dir = windows_dir()?.join(format!("vg236-{stamp:x}"));
    fs::create_dir(&dir).map_err(|e| format!("No puedo crear la carpeta temporal: {e}"))?;
    let result = install_from(&dir, &monitor.edid, &old);
    let _ = fs::remove_dir_all(&dir);
    result
}

fn install_from(dir: &Path, edid: &Edid, old: &[PathBuf]) -> Result<bool, String> {
    let cert = package::write(dir, edid)?;
    let mut reboot = 0;
    let done = sign::trust(&cert).and_then(|()| unsafe {
        let ok = UpdateDriverForPlugAndPlayDevicesW(
            ptr::null_mut(),
            wide(HARDWARE_ID).as_ptr(),
            wide(dir.join(INF)).as_ptr(),
            INSTALLFLAG_FORCE,
            &mut reboot,
        );
        check(ok, "Windows no ha aceptado el driver")
    });
    if let Err(e) = done {
        // Deshace solo lo de este intento; una versión anterior sigue como estaba.
        let new = |p: &PathBuf| !old.contains(p);
        installed().unwrap_or_default().iter().filter(|p| new(p)).for_each(|p| forget(p));
        if !installed().is_ok_and(|now| now.iter().any(new)) {
            let _ = sign::untrust(|c| c == cert);
        }
        return Err(e);
    }
    old.iter().for_each(|p| forget(p));
    // Un paquete anterior que siga en uso (otro puerto, por ejemplo) necesita su certificado.
    if !installed()?.iter().any(|p| old.contains(p)) {
        sign::untrust(|c| c != cert)?;
    }
    Ok(reboot != 0)
}

/// Quita la corrección del EDID, que Windows conserva al cambiar de driver. Si no es la nuestra, no la toca.
fn remove_override(instance: &str) -> Result<(), String> {
    let path = format!(r"{ENUM}\{instance}\Device Parameters");
    let Ok(params) = LOCAL_MACHINE.open(&path) else { return Ok(()) };
    let Ok(current) = params.open("EDID_OVERRIDE") else { return Ok(()) };
    let ours = params.get_value("EDID").ok().and_then(|raw| Edid::parse(&raw).ok()).map(|e| e.corrected());
    let only_one = current.values().is_ok_and(|v| v.count() == 1);
    if !only_one || !current.get_value("0").is_ok_and(|v| ours.is_some_and(|o| v[..] == o[..])) {
        return Ok(());
    }
    let writable = LOCAL_MACHINE.options().read().write().open(&path);
    writable
        .and_then(|k| k.remove_tree("EDID_OVERRIDE"))
        .map_err(|e| format!("No puedo quitar la corrección del EDID: {e}"))
}

/// Quita el driver y deja el monitor con el genérico de Windows. Devuelve si pide reiniciar.
pub fn uninstall() -> Result<bool, String> {
    let mut reboot = false;
    for inf in installed()? {
        let mut r = 0;
        let ok = unsafe { DiUninstallDriverW(ptr::null_mut(), wide(&inf).as_ptr(), 0, &mut r) };
        // Si el driver sigue puesto, su certificado también tiene que seguir.
        check(ok, "No puedo quitar el driver")?;
        reboot |= r != 0;
    }
    let mut errors: Vec<String> = instances().iter().filter_map(|i| remove_override(i).err()).collect();
    unsafe { UninstallColorProfileW(ptr::null(), wide(ICM).as_ptr(), 1) };
    errors.extend(sign::untrust(|_| true).err());
    if errors.is_empty() { Ok(reboot) } else { Err(errors.join("\n")) }
}
