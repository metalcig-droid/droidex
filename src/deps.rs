//! 화면을 띄우는 데 필요한 시스템 라이브러리를 확인하고, 없으면 배포판의 패키지 관리자로 설치한다.
use std::ffi::CString;
use std::io::IsTerminal;
use std::path::Path;
use std::process::{Command, Stdio};

struct Lib {
    soname: &'static str,
    apt: &'static str,
    pacman: &'static str,
}

const fn lib(soname: &'static str, apt: &'static str, pacman: &'static str) -> Lib {
    Lib { soname, apt, pacman }
}

const LIBS: [Lib; 17] = [
    lib("libudev.so.1", "libudev1", "systemd-libs"),
    lib("libEGL.so.1", "libegl1", "libglvnd mesa"),
    lib("libGL.so.1", "libgl1", "libglvnd mesa"),
    lib("libxkbcommon.so.0", "libxkbcommon0", "libxkbcommon"),
    lib("libxkbcommon-x11.so.0", "libxkbcommon-x11-0", "libxkbcommon-x11"),
    lib("libwayland-client.so.0", "libwayland-client0", "wayland"),
    lib("libwayland-cursor.so.0", "libwayland-cursor0", "wayland"),
    lib("libwayland-egl.so.1", "libwayland-egl1", "wayland"),
    lib("libdecor-0.so.0", "libdecor-0-0", "libdecor"),
    lib("libX11.so.6", "libx11-6", "libx11"),
    lib("libX11-xcb.so.1", "libx11-xcb1", "libx11"),
    lib("libXcursor.so.1", "libxcursor1", "libxcursor"),
    lib("libXext.so.6", "libxext6", "libxext"),
    lib("libXfixes.so.3", "libxfixes3", "libxfixes"),
    lib("libXi.so.6", "libxi6", "libxi"),
    lib("libXrandr.so.2", "libxrandr2", "libxrandr"),
    lib("libpulse.so.0", "libpulse0", "libpulse"),
];

fn missing() -> Vec<&'static Lib> {
    LIBS.iter()
        .filter(|l| {
            let name = CString::new(l.soname).unwrap();
            unsafe { libc::dlopen(name.as_ptr(), libc::RTLD_LAZY).is_null() }
        })
        .collect()
}

pub fn missing_names() -> Vec<&'static str> {
    missing().iter().map(|l| l.soname).collect()
}

fn find_program(name: &str) -> bool {
    ["/usr/bin", "/bin", "/usr/sbin", "/sbin"].iter().any(|d| Path::new(d).join(name).exists())
}

fn unique<'a>(names: impl Iterator<Item = &'a str>) -> String {
    let mut v: Vec<&str> = names.flat_map(str::split_whitespace).collect();
    v.sort_unstable();
    v.dedup();
    v.join(" ")
}

fn install_script(libs: &[&Lib], has: impl Fn(&str) -> bool) -> Option<String> {
    // RPM 계열은 패키지 이름 대신 라이브러리 이름으로 설치할 수 있어 배포판별 이름 차이를 피한다.
    let rpm = || libs.iter().map(|l| format!("'{}()(64bit)'", l.soname)).collect::<Vec<_>>().join(" ");
    if has("apt-get") {
        let pkgs = unique(libs.iter().map(|l| l.apt));
        Some(format!("apt-get update && DEBIAN_FRONTEND=noninteractive apt-get install -y {pkgs}"))
    } else if has("dnf") {
        Some(format!("dnf install -y {}", rpm()))
    } else if has("zypper") {
        Some(format!("zypper --non-interactive install {}", rpm()))
    } else if has("pacman") {
        Some(format!("pacman -S --needed --noconfirm {}", unique(libs.iter().map(|l| l.pacman))))
    } else {
        None
    }
}

/// 관리자 권한으로 셸 명령을 실행한다. 데스크톱에서는 비밀번호 창(pkexec)이 뜬다.
pub fn as_root(script: &str) -> Result<(), String> {
    let mut cmd = if unsafe { libc::geteuid() } == 0 {
        Command::new("sh")
    } else if find_program("pkexec") {
        let mut c = Command::new("pkexec");
        c.arg("/bin/sh");
        c
    } else if find_program("sudo") && std::io::stdin().is_terminal() {
        let mut c = Command::new("sudo");
        c.arg("/bin/sh");
        c
    } else {
        return Err("관리자 권한을 얻을 방법(pkexec)이 없습니다.\n터미널에서 이 앱을 실행하면 sudo로 진행할 수 있습니다.".into());
    };
    let status = cmd.arg("-c").arg(script).status().map_err(|e| e.to_string())?;
    match status.code() {
        Some(0) => Ok(()),
        Some(126 | 127) => Err("비밀번호 입력이 취소되었거나 관리자 권한을 얻지 못했습니다.".into()),
        _ => Err("관리자 작업이 실패했습니다.".into()),
    }
}

/// 아직 이 앱의 창을 띄울 수 없는 단계라, 시스템에 있는 대화상자를 빌려 쓴다.
fn dialog(kind: Dialog, text: &str) -> bool {
    eprintln!("{text}");
    let (zenity, kdialog) = match kind {
        Dialog::Ask => ("--question", "--yesno"),
        Dialog::Error => ("--error", "--error"),
    };
    let quiet = |c: &mut Command| c.stdout(Stdio::null()).stderr(Stdio::null()).status();
    let status = if find_program("zenity") {
        quiet(Command::new("zenity").args([zenity, "--no-markup", "--title=DroiDex", "--text", text]))
    } else if find_program("kdialog") {
        quiet(Command::new("kdialog").args(["--title", "DroiDex", kdialog, text]))
    } else {
        return true;
    };
    // 1 = 사용자가 거절. 그 외 오류(화면 없음 등)는 진행한다.
    !status.is_ok_and(|s| s.code() == Some(1))
}

enum Dialog {
    Ask,
    Error,
}

pub fn show_error(text: &str) {
    dialog(Dialog::Error, text);
}

/// 필요한 라이브러리가 모두 준비되면 Ok. 설치했다면 새 라이브러리를 쓰도록 앱을 다시 실행한다.
pub fn ensure() -> Result<(), String> {
    let libs = missing();
    if libs.is_empty() {
        return Ok(());
    }
    let names = libs.iter().map(|l| l.soname).collect::<Vec<_>>().join(", ");
    let manual = format!("다음 라이브러리를 직접 설치한 뒤 다시 실행해 주세요.\n\n{names}");
    if std::env::var_os("DROIDEX_DEPS_DONE").is_some() {
        return Err(format!("설치 후에도 찾을 수 없는 라이브러리가 있습니다.\n{manual}"));
    }
    let script = install_script(&libs, find_program)
        .ok_or_else(|| format!("지원하지 않는 패키지 관리자입니다.\n{manual}"))?;
    if !dialog(
        Dialog::Ask,
        &format!("실행에 필요한 라이브러리 {}개가 없습니다.\n지금 자동으로 설치할까요? (관리자 비밀번호가 필요합니다)\n\n{names}", libs.len()),
    ) {
        return Err(format!("설치를 취소했습니다.\n{manual}"));
    }
    as_root(&script).map_err(|e| format!("{e}\n\n{manual}"))?;

    use std::os::unix::process::CommandExt;
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let error = Command::new(exe).args(std::env::args_os().skip(1)).env("DROIDEX_DEPS_DONE", "1").exec();
    Err(format!("앱을 다시 시작하지 못했습니다: {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_command_for_each_distro() {
        let libs = [&LIBS[1], &LIBS[2]];
        let script = |pm: &'static str| install_script(&libs, move |p| p == pm);
        assert!(script("apt-get").unwrap().ends_with("install -y libegl1 libgl1"));
        assert_eq!(script("dnf").unwrap(), "dnf install -y 'libEGL.so.1()(64bit)' 'libGL.so.1()(64bit)'");
        assert!(script("zypper").unwrap().contains("'libGL.so.1()(64bit)'"));
        assert!(script("pacman").unwrap().ends_with("--noconfirm libglvnd mesa"));
        assert_eq!(script("apk"), None);
    }
}
