//! 윈도우용으로 빌드할 때 실행 파일에 아이콘을 넣는다.
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").unwrap() != "windows" {
        return;
    }
    let out = std::env::var("OUT_DIR").unwrap();
    std::fs::write(format!("{out}/icon.rc"), "1 ICON \"assets/icon.ico\"\n").unwrap();
    let status = Command::new("x86_64-w64-mingw32-windres")
        .args([&format!("{out}/icon.rc"), "-O", "coff", "-o", &format!("{out}/icon.o")])
        .status();
    assert!(status.is_ok_and(|s| s.success()), "windres 실행 실패");
    println!("cargo:rustc-link-arg-bins={out}/icon.o");
}
