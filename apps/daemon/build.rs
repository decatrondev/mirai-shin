//! En Windows mete dentro del exe su nombre, su versión y su ícono, y el manifiesto
//! `windows/daemon.manifest` (MSVC).

fn main() {
    describe();
    println!("cargo:rerun-if-changed=windows/daemon.manifest");
    let os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let env = std::env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    if os == "windows" && env == "msvc" {
        let dir = std::env::var("CARGO_MANIFEST_DIR").unwrap_or_default();
        let manifest = std::path::Path::new(&dir)
            .join("windows")
            .join("daemon.manifest");
        println!("cargo:rustc-link-arg-bins=/MANIFEST:EMBED");
        println!(
            "cargo:rustc-link-arg-bins=/MANIFESTINPUT:{}",
            manifest.display()
        );
    }
}

/// El nombre y la versión que Windows muestra en las propiedades del archivo y en el
/// Administrador de tareas.
#[cfg(windows)]
fn describe() {
    println!("cargo:rerun-if-changed=../../brand.json");
    let name = &miraishin_brand::get().name;
    winresource::WindowsResource::new()
        .set("ProductName", name)
        .set("FileDescription", &format!("{name} (miraishin-daemon)"))
        .set_icon("../app/src-tauri/icons/icon.ico")
        .compile()
        .expect("no se pudo compilar el recurso de Windows (hace falta el SDK de Windows)");
}

#[cfg(not(windows))]
fn describe() {}
