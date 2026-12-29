//! Genera los archivos del paquete de driver: INF, perfil de color y catálogo firmado.
use crate::{edid::Edid, icc, sign};
use std::{fs, path::Path};
use windows_sys::Win32::{Foundation::SYSTEMTIME, System::SystemInformation::GetSystemTime};

pub const HARDWARE_ID: &str = r"MONITOR\ACI23F7";
pub const PROVIDER: &str = "VG236 Driver";
pub const INF: &str = "vg236h.inf";
pub const ICM: &str = "vg236-driver.icm";
pub const CAT: &str = "vg236h.cat";
const CDF: &str = "vg236h.cdf";

/// Fecha y versión del paquete. El último número cambia en cada instalación: así Windows nunca reutiliza un paquete
/// anterior, que está firmado con otro certificado.
fn driver_ver() -> String {
    let mut t = SYSTEMTIME::default();
    unsafe { GetSystemTime(&mut t) };
    let build = (t.wHour as u32 * 3600 + t.wMinute as u32 * 60 + t.wSecond as u32) / 2;
    format!("{:02}/{:02}/{},{}.{build}", t.wMonth, t.wDay, t.wYear, env!("CARGO_PKG_VERSION"))
}

fn inf(edid: &Edid) -> Result<String, String> {
    let r = edid.range()?;
    let (w, h) = edid.native();
    let bytes = edid.corrected().map(|b| format!("{b:02X}"));
    let rows: Vec<String> = bytes.chunks(16).map(|c| c.join(",")).collect();
    let text = format!(
        r#"; Driver de monitor para el ASUS VG236H. Generado por vg236.exe a partir del EDID del monitor.
[Version]
Signature   = "$WINDOWS NT$"
Class       = Monitor
ClassGuid   = {{4d36e96e-e325-11ce-bfc1-08002be10318}}
Provider    = %Provider%
CatalogFile = {CAT}
DriverVer   = {version}
PnpLockdown = 1

[DestinationDirs]
VG236H.CopyFiles = 23

[SourceDisksNames]
1 = %Disk%

[SourceDisksFiles]
{ICM} = 1

[Manufacturer]
%Maker% = ASUS,NTamd64

[ASUS.NTamd64]
%Model% = VG236H.Install, {HARDWARE_ID}

; El servicio (monitor.sys) y WMI salen del driver generico de Windows. Su seccion principal no se hereda: se
; aplica despues de esta y volveria a poner 1600x1200 como resolucion maxima.
[VG236H.Install]
DelReg    = VG236H.DelReg
AddReg    = VG236H.AddReg
CopyFiles = VG236H.CopyFiles

[VG236H.Install.HW]
AddReg = VG236H.Edid

[VG236H.Install.Services]
Include = monitor.inf
Needs   = PnPMonitor.Install.Services

[VG236H.Install.WMI]
Include = monitor.inf
Needs   = PnPMonitor.Install.WMI

[VG236H.DelReg]
HKR,MODES
HKR,,MaxResolution
HKR,,ICMProfile

[VG236H.AddReg]
HKR,"MODES\{w},{h}",Mode1,,"{h0}.0-{h1}.0,{v0}.0-{v1}.0,+,+"
HKR,,MaxResolution,,"{w},{h}"
HKR,,DPMS,,1
HKR,,ICMProfile,0,"{ICM}"

[VG236H.Edid]
HKR,EDID_OVERRIDE,"0",0x00000001,\
{edid}

[VG236H.CopyFiles]
{ICM}

[Strings]
Provider = "{PROVIDER}"
Maker    = "ASUS"
Model    = "ASUS VG236H"
Disk     = "ASUS VG236H"
"#,
        version = driver_ver(),
        h0 = r.h_min,
        h1 = r.h_max,
        v0 = r.v_min,
        v1 = r.v_max,
        edid = rows.join(",\\\n"),
    );
    Ok(text.replace('\n', "\r\n"))
}

fn cdf() -> String {
    let mut t = format!(
        "[CatalogHeader]\nName={CAT}\nPublicVersion=0x00000001\nEncodingType=0x00010001\n\
         CatalogVersion=2\nHashAlgorithms=SHA256\nCATATTR1=0x10010001:OS:_v100_X64\n\
         CATATTR2=0x10010001:HWID1:{}\n\n[CatalogFiles]\n",
        HARDWARE_ID.to_lowercase()
    );
    for f in [INF, ICM] {
        t += &format!("<HASH>{f}={f}\n<HASH>{f}ATTR1=0x10010001:File:{f}\n<HASH>{f}ATTR2=0x10010001:OSAttr:2:10.0\n");
    }
    t.replace('\n', "\r\n")
}

/// Escribe el paquete en `dir` y devuelve el certificado con el que queda firmado.
pub fn write(dir: &Path, edid: &Edid) -> Result<Vec<u8>, String> {
    let put =
        |name: &str, data: &[u8]| fs::write(dir.join(name), data).map_err(|e| format!("No puedo escribir {name}: {e}"));
    put(INF, inf(edid)?.as_bytes())?;
    put(ICM, &icc::profile(&edid.color()))?;
    put(CDF, cdf().as_bytes())?;
    let made = sign::catalog(dir, CDF);
    let _ = fs::remove_file(dir.join(CDF));
    made?;
    sign::sign(&dir.join(CAT))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{edid::tests::sample, win::wide};
    use windows_sys::Win32::Devices::DeviceAndDriverInstallation::*;

    #[test]
    fn package_is_complete() {
        let dir = std::env::temp_dir().join(format!("vg236-test-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let edid = Edid::parse(&sample()).unwrap();
        let cert = write(&dir, &edid).unwrap();
        let cat = fs::read(dir.join(CAT)).unwrap();
        // El catálogo lleva dentro el certificado de la firma.
        assert!(cat.windows(cert.len()).any(|w| w == cert));

        let mut line = 0;
        let mut ctx: INFCONTEXT = unsafe { std::mem::zeroed() };
        let mut buf = [0u8; 128];
        unsafe {
            let h = SetupOpenInfFileW(wide(dir.join(INF)).as_ptr(), std::ptr::null(), INF_STYLE_WIN4, &mut line);
            assert_ne!(h as isize, -1, "INF, línea {line}");
            let section = wide("VG236H.Edid");
            assert_ne!(SetupFindFirstLineW(h, section.as_ptr(), std::ptr::null(), &mut ctx), 0);
            assert_ne!(SetupGetBinaryField(&ctx, 5, buf.as_mut_ptr(), 128, std::ptr::null_mut()), 0);
            SetupCloseInfFile(h);
        }
        assert_eq!(buf, edid.corrected());
        fs::remove_dir_all(&dir).unwrap();
    }
}
