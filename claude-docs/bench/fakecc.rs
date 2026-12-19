// Пустышка вместо компилятора C и ar: cargo check для Mac с Windows. Код C не нужен - только файлы на его месте
use std::{env, fs, path::Path};

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    if let Some(i) = args.iter().position(|a| a == "-o") {
        let _ = fs::write(&args[i + 1], b"");
    } else if let Some(lib) = args.iter().find(|a| a.ends_with(".a")) {
        if !Path::new(lib).exists() {
            let _ = fs::write(lib, b"!<arch>\n");
        }
    }
}
