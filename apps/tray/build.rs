//! El dibujo del icono es el de la app: se cambia en `apps/app/src-tauri/icons`.

fn main() {
    icon();
}

/// Dentro del exe, con el nombre y la versión que Windows muestra en el Administrador de tareas.
#[cfg(windows)]
fn icon() {
    println!("cargo:rerun-if-changed=../../brand.json");
    println!("cargo:rerun-if-changed=../app/src-tauri/icons/icon.ico");
    let name = &miraishin_brand::get().name;
    winresource::WindowsResource::new()
        .set("ProductName", name)
        .set("FileDescription", &format!("{name} (miraishin-tray)"))
        .set_icon("../app/src-tauri/icons/icon.ico")
        .compile()
        .expect("no se pudo compilar el recurso de Windows (hace falta el SDK de Windows)");
}

/// Los tamaños que piden las bandejas, en ARGB: así los quiere StatusNotifierItem. Los chicos
/// salen del dibujo simple de la app, que se entiende mejor; en Windows es igual (`icon.ico`).
#[cfg(target_os = "linux")]
fn icon() {
    const ICONS: &str = "../app/src-tauri/icons";
    println!("cargo:rerun-if-changed={ICONS}");
    let out = std::path::PathBuf::from(std::env::var_os("OUT_DIR").expect("OUT_DIR"));
    for (file, sizes) in [("32.png", [22, 32]), ("256.png", [48, 64])] {
        let image = image::open(format!("{ICONS}/{file}")).expect("falta el icono de la app");
        for size in sizes {
            let small = image.resize_exact(size, size, image::imageops::FilterType::Lanczos3);
            let argb: Vec<u8> = small
                .to_rgba8()
                .pixels()
                .flat_map(|p| [p[3], p[0], p[1], p[2]])
                .collect();
            std::fs::write(out.join(format!("{size}.argb")), argb).expect("no se pudo escribir");
        }
    }
}

#[cfg(not(any(windows, target_os = "linux")))]
fn icon() {}
