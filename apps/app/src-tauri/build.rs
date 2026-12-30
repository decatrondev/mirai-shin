fn main() {
    // El nombre que Windows muestra en las propiedades del exe y en el Administrador de tareas
    // sale de `brand.json`, no de `tauri.conf.json`.
    println!("cargo:rerun-if-changed=../../../brand.json");
    let name = &miraishin_brand::get().name;
    std::env::set_var(
        "TAURI_CONFIG",
        serde_json::json!({ "productName": name }).to_string(),
    );
    tauri_build::build()
}
