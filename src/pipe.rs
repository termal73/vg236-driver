//! Canal por el que el proceso con permisos devuelve su resultado al que lo lanzó, sin pasar por archivos.
use crate::win::{last_error, wide};
use std::{
    fs::{File, OpenOptions},
    io::{Read, Write},
    os::windows::{fs::OpenOptionsExt, io::FromRawHandle},
};
use windows_sys::Win32::{
    Foundation::INVALID_HANDLE_VALUE,
    Storage::FileSystem::{FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_INBOUND, SECURITY_IDENTIFICATION},
    System::Pipes::{CreateNamedPipeW, PIPE_REJECT_REMOTE_CLIENTS},
};

const PREFIX: &str = r"\\.\pipe\vg236-";

pub struct Receiver {
    pub name: String,
    pipe: File,
}

impl Receiver {
    pub fn new() -> Result<Self, String> {
        let stamp = std::time::UNIX_EPOCH.elapsed().map_or(0, |d| d.as_nanos());
        let name = format!("{PREFIX}{}-{stamp:x}", std::process::id());
        let mode = PIPE_ACCESS_INBOUND | FILE_FLAG_FIRST_PIPE_INSTANCE;
        let h = unsafe {
            CreateNamedPipeW(wide(&name).as_ptr(), mode, PIPE_REJECT_REMOTE_CLIENTS, 1, 0, 65536, 0, std::ptr::null())
        };
        if h == INVALID_HANDLE_VALUE {
            return Err(last_error("No puedo preparar la instalación"));
        }
        Ok(Self { name, pipe: unsafe { File::from_raw_handle(h) } })
    }

    /// Lo que haya enviado el otro proceso. Se llama cuando ya ha terminado; vacío si no llegó a enviar nada.
    pub fn read(mut self) -> String {
        let mut data = Vec::new();
        let _ = self.pipe.read_to_end(&mut data);
        String::from_utf8_lossy(&data).into_owned()
    }
}

pub fn send(name: &str, text: &str) -> std::io::Result<()> {
    // Solo letras, cifras y guiones tras el prefijo: con «..» o barras, la ruta podría salir del espacio de canales.
    let valid = |id: &str| !id.is_empty() && id.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-');
    if !name.strip_prefix(PREFIX).is_some_and(valid) {
        return Err(std::io::ErrorKind::InvalidInput.into());
    }
    // SECURITY_IDENTIFICATION: quien escucha no puede actuar con los permisos de este proceso.
    OpenOptions::new().write(true).security_qos_flags(SECURITY_IDENTIFICATION).open(name)?.write_all(text.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn result_arrives_after_the_sender_closes() {
        let r = Receiver::new().unwrap();
        send(&r.name, "Driver instalado. ñ").unwrap();
        assert_eq!(r.read(), "Driver instalado. ñ");
        assert_eq!(Receiver::new().unwrap().read(), "");
        for bad in [r"C:\Windows\x.txt", PREFIX, r"\\.\pipe\vg236-\..\..\C:\x.txt", r"\\.\pipe\vg236-1/../x"] {
            assert_eq!(send(bad, "no").unwrap_err().kind(), std::io::ErrorKind::InvalidInput);
        }
    }
}
