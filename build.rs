fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    // Las DLL del programa solo se cargan de System32, nunca de la carpeta del .exe. Va aquí y no en
    // .cargo/config.toml para que se aplique también cuando RUSTFLAGS sustituye a esa configuración.
    println!("cargo:rustc-link-arg-bins=/DEPENDENTLOADFLAG:0x800");
}
