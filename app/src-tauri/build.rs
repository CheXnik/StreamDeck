use std::path::Path;
use std::{env, fs};

fn main() {
    firmware();
    shipped();
    tauri_build::build()
}

// Плагины, вшитые в программу (shipped.rs: Claude Code и Raycast с 0.17.0): файлы .deckling из shipped/ (их кладёт
// scripts/shipped.ts перед сборкой) становятся $OUT_DIR/shipped.rs - список (имя файла, байты).
// Нет shipped/list.json - список пустой: программа соберётся и без них (cargo test, npm run dev)
fn shipped() {
    println!("cargo:rerun-if-changed=shipped");
    let dir = Path::new(&env::var("CARGO_MANIFEST_DIR").unwrap()).join("shipped");
    let mut files = String::new();
    if let Ok(text) = fs::read_to_string(dir.join("list.json")) {
        let list: serde_json::Value = serde_json::from_str(&text).expect("shipped/list.json испорчен");
        for f in list.as_array().expect("shipped/list.json - список имён файлов") {
            let name = f.as_str().expect("в shipped/list.json - имена файлов");
            let file = dir.join(name);
            assert!(file.is_file(), "нет вшитого плагина {}", file.display());
            files += &format!("    ({name:?}, include_bytes!({:?})),\n", file.display().to_string());
        }
    }
    let code = format!("pub const SHIPPED: &[(&str, &[u8])] = &[\n{files}];\n");
    fs::write(Path::new(&env::var("OUT_DIR").unwrap()).join("shipped.rs"), code).unwrap();
}

// Прошивка платы внутрь программы: образы из firmware/ (их кладёт scripts/firmware.ts перед сборкой) становятся
// $OUT_DIR/firmware.rs - список (адрес во флеше, байты) и время сборки прошивки. Его подключает flash.rs.
// Нет images.json - список пустой: программа соберётся и без прошивки, окно скажет, что её нет
fn firmware() {
    println!("cargo:rerun-if-changed=firmware");
    let dir = Path::new(&env::var("CARGO_MANIFEST_DIR").unwrap()).join("firmware");
    let mut built = 0u64;
    let mut images = String::new();
    if let Ok(text) = fs::read_to_string(dir.join("images.json")) {
        let list: serde_json::Value = serde_json::from_str(&text).expect("firmware/images.json испорчен");
        built = list["built"].as_u64().unwrap_or(0);
        for i in list["images"].as_array().expect("в firmware/images.json нет images") {
            let offset = i["offset"].as_u64().expect("у образа нет offset");
            let file = dir.join(i["file"].as_str().expect("у образа нет file"));
            assert!(file.is_file(), "нет образа прошивки {}", file.display());
            images += &format!("    (0x{offset:x}, include_bytes!({:?})),\n", file.display().to_string());
        }
    }
    let code = format!("pub const BUILT: u64 = {built};\npub const IMAGES: &[(u32, &[u8])] = &[\n{images}];\n");
    fs::write(Path::new(&env::var("OUT_DIR").unwrap()).join("firmware.rs"), code).unwrap();
}
