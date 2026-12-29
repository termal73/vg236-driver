//! vg236: driver de monitor para el ASUS VG236H.
mod device;
mod edid;
mod icc;
mod nvidia;
mod package;
mod pipe;
mod sign;
mod win;

use std::{fs, path::Path, process::ExitCode};
use win::{last_error, wide};
use windows_sys::Win32::{
    Foundation::CloseHandle,
    System::LibraryLoader::{LOAD_LIBRARY_SEARCH_SYSTEM32, SetDefaultDllDirectories},
    System::Threading::{GetExitCodeProcess, INFINITE, WaitForSingleObject},
    UI::{
        Shell::{IsUserAnAdmin, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW},
        WindowsAndMessaging::SW_HIDE,
    },
};

const HELP: &str = "Driver de monitor para el ASUS VG236H

  vg236 estado            Muestra qué driver y qué señal usa el monitor
  vg236 instalar          Instala el driver (pide permiso de administrador)
  vg236 desinstalar       Vuelve al driver genérico de Windows
  vg236 generar <carpeta> Guarda el paquete del driver sin instalarlo";

fn main() -> ExitCode {
    // Lo mismo que DEPENDENTLOADFLAG (build.rs), pero para las DLL que carguen después las propias DLL de Windows.
    if unsafe { SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_SYSTEM32) } == 0 {
        eprintln!("{}", last_error("No puedo proteger la carga de DLL"));
        return ExitCode::FAILURE;
    }
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let result = match args[..] {
        [] | ["ayuda" | "--help" | "-h"] => Ok(HELP.into()),
        ["estado"] => status(),
        ["generar", dir] => generate(Path::new(dir)),
        [action @ ("instalar" | "desinstalar")] => {
            if unsafe { IsUserAnAdmin() } != 0 {
                change(action)
            } else {
                elevate(action)
            }
        }
        // Uso interno: el proceso con permisos deja aquí su resultado para el que lo lanzó.
        [action @ ("instalar" | "desinstalar"), "--resultado", name] => {
            let result = change(action);
            let (Ok(text) | Err(text)) = &result;
            let _ = pipe::send(name, text);
            return if result.is_ok() { ExitCode::SUCCESS } else { ExitCode::FAILURE };
        }
        _ => Err(format!("No entiendo la orden.\n\n{HELP}")),
    };
    match result {
        Ok(text) => {
            println!("{text}");
            ExitCode::SUCCESS
        }
        Err(text) => {
            eprintln!("{text}");
            ExitCode::FAILURE
        }
    }
}

fn status() -> Result<String, String> {
    let m = device::find()?;
    let (output, mode) = device::output().unwrap_or(("sin salida activa".into(), "apagado".into()));
    let color = match nvidia::limited_range(&output) {
        Some(true) => "limitado (16-235)",
        Some(false) => "completo (0-255)",
        None => "desconocido",
    };
    Ok(format!(
        "Monitor            {}\nDriver             {} {}\nSalida             {output}, {mode}\n\
         Color RGB          {color}\nResolución máxima  {}\nPerfil de color    {}\nEDID corregido     {}",
        edid::NAME,
        m.provider,
        m.version,
        m.max_resolution.replace(',', "x"),
        m.profile.as_deref().unwrap_or("ninguno"),
        if m.overridden { "sí" } else { "no" },
    ))
}

fn generate(dir: &Path) -> Result<String, String> {
    let monitor = device::find()?;
    fs::create_dir_all(dir).map_err(|e| format!("No puedo crear la carpeta: {e}"))?;
    let cert = package::write(dir, &monitor.edid)?;
    fs::write(dir.join("vg236h.cer"), cert).map_err(|e| e.to_string())?;
    Ok(format!("Paquete guardado en {}", dir.display()))
}

fn change(action: &str) -> Result<String, String> {
    let (reboot, done) = match action {
        "instalar" => (device::install()?, "Driver instalado."),
        _ => (device::uninstall()?, "Driver quitado. El monitor usa el genérico de Windows."),
    };
    Ok(if reboot { format!("{done} Reinicia el PC para terminar.") } else { done.into() })
}

/// Repite la orden en un proceso con permisos de administrador y espera a que acabe.
fn elevate(action: &str) -> Result<String, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let pipe = pipe::Receiver::new()?;
    let (verb, exe) = (wide("runas"), wide(exe));
    let params = wide(format!("{action} --resultado {}", pipe.name));
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS,
        lpVerb: verb.as_ptr(),
        lpFile: exe.as_ptr(),
        lpParameters: params.as_ptr(),
        nShow: SW_HIDE,
        ..Default::default()
    };
    let mut code = 1;
    let started = unsafe { ShellExecuteExW(&mut info) } != 0;
    let error = last_error("Sin permiso de administrador no puedo cambiar el driver");
    if started {
        unsafe {
            WaitForSingleObject(info.hProcess, INFINITE);
            GetExitCodeProcess(info.hProcess, &mut code);
            CloseHandle(info.hProcess);
        }
    }
    let text = pipe.read();
    match (started, code) {
        (false, _) => Err(error),
        (true, 0) => Ok(text),
        (true, _) if text.is_empty() => Err(format!("La operación ha fallado (código {code}).")),
        (true, _) => Err(text),
    }
}
