use std::path::{Path, PathBuf};
use std::{env, fs, io};

fn main() -> io::Result<()> {
    embed_skins()?;
    tauri_build::build();
    Ok(())
}

/// 把 `skins/` 里的皮肤编进程序，生成一张「名字、内容」的表（`src/skin/mod.rs` 用）。加皮肤只要加文件
fn embed_skins() -> io::Result<()> {
    let dir = Path::new(&env::var("CARGO_MANIFEST_DIR").expect("cargo 会给")).join("../skins");
    println!("cargo:rerun-if-changed={}", dir.display());
    let mut files = fs::read_dir(&dir)?
        .map(|entry| Ok(entry?.path()))
        .filter(
            |path| !matches!(path, Ok(path) if path.extension().is_none_or(|kind| kind != "json")),
        )
        .collect::<io::Result<Vec<PathBuf>>>()?;
    files.sort();
    let row = |path: &PathBuf| {
        let name = path.file_stem().unwrap_or_default().to_string_lossy();
        format!(
            "({name:?}, include_str!({:?})),",
            path.display().to_string()
        )
    };
    let table: String = files.iter().map(row).collect();
    let out = env::var("OUT_DIR").expect("cargo 会给");
    fs::write(Path::new(&out).join("skins.rs"), format!("&[{table}]"))
}
