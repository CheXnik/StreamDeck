use std::path::Path;
use std::{env, fs};

fn main() {
    firmware();
    tauri_build::build()
}

// Прошивка платы внутрь программы: образы из firmware/ (их кладёт scripts/firmware.mjs перед сборкой) становятся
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
