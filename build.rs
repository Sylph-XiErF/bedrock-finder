//! Embed the bedrock-block icon into the exe via windres.
//!
//! `winres` silently produces nothing under x86_64-pc-windows-gnu (no .rsrc
//! section, no error), so we drive windres directly and hand cargo the .o.

use std::path::PathBuf;
use std::process::Command;

/// windres 的可执行文件：优先读环境变量 `WINDRES`（可以是绝对路径），
/// 否则用 `PATH` 里的 `windres`（MinGW-w64 的 bin，或 Rust GNU 工具链自带的那个）。
fn windres() -> String {
    std::env::var("WINDRES").unwrap_or_else(|_| "windres".to_string())
}

fn main() {
    let manifest = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let icon = manifest.join("icon.ico");
    println!("cargo:rerun-if-changed=icon.ico");
    println!("cargo:rerun-if-changed=build.rs");

    if !icon.exists() {
        println!("cargo:warning=icon.ico missing, exe will use the default icon");
        return;
    }
    let windres = windres();
    // 只在指定了绝对路径时才预先判存在；纯名字交给 PATH 解析，跑不起来会在下面报出来
    if PathBuf::from(&windres).is_absolute() && !PathBuf::from(&windres).exists() {
        println!("cargo:warning=WINDRES={windres} does not exist, exe will use the default icon");
        return;
    }

    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let rc = out.join("bedrock_icon.rc");
    let res = out.join("bedrock_icon.o");

    // resource id 1 = the "smallest/largest icon" pair Windows shows in Explorer
    //
    // IMPORTANT: .rc is not a Rust string — a Windows path with backslashes gets
    // parsed as escape sequences (\b in "\bedrock-finder" becomes backspace, and
    // windres then reports "can't open icon file"). Forward slashes always work.
    let icon_rc = icon.display().to_string().replace('\\', "/");
    let rc_body = format!("1 ICON \"{icon_rc}\"\n");
    if std::fs::write(&rc, rc_body).is_err() {
        println!("cargo:warning=could not write .rc file");
        return;
    }

    let status = Command::new(&windres)
        .arg(&rc)
        .arg("-O")
        .arg("coff")
        .arg("-o")
        .arg(&res)
        .status();

    match status {
        Ok(s) if s.success() && res.exists() => {
            println!("cargo:rustc-link-arg-bins={}", res.display());
        }
        Ok(s) => println!("cargo:warning=windres exited with {s}"),
        Err(e) => println!("cargo:warning=windres failed to run: {e}"),
    }
}
