//! Utilidades comunes de Win32.
use std::{ffi::OsStr, os::windows::ffi::OsStrExt};

pub fn wide(s: impl AsRef<OsStr>) -> Vec<u16> {
    s.as_ref().encode_wide().chain([0]).collect()
}

pub fn last_error(what: &str) -> String {
    format!("{what}: {}", std::io::Error::last_os_error())
}

pub fn check(ok: i32, what: &str) -> Result<(), String> {
    if ok != 0 { Ok(()) } else { Err(last_error(what)) }
}

pub fn check_hr(hr: i32, what: &str) -> Result<(), String> {
    if hr >= 0 { Ok(()) } else { Err(format!("{what}: 0x{hr:08X}")) }
}
