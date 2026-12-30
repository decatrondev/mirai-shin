//! En Windows mete dentro del exe su nombre, su versión y su ícono.

fn main() {
    describe();
}

/// El nombre y la versión que Windows muestra en las propiedades del archivo y en el
/// Administrador de tareas.
#[cfg(windows)]
fn describe() {
    println!("cargo:rerun-if-changed=../../brand.json");
    let name = &miraishin_brand::get().name;
    winresource::WindowsResource::new()
        .set("ProductName", name)
        .set("FileDescription", &format!("{name} (miraishin-ctl)"))
        .set_icon("../app/src-tauri/icons/icon.ico")
        .compile()
        .expect("no se pudo compilar el recurso de Windows (hace falta el SDK de Windows)");
}

#[cfg(not(windows))]
fn describe() {}
