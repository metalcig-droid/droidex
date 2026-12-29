//! 리눅스 전용 부분: USB 폰 감지, 프로세스 제어, 저장 위치, 앱 메뉴 등록
pub use crate::deps::{ensure, missing_names, show_error};
use crate::device::{ADB_INTERFACE, Interface, UsbPhone, is_phone};
use std::ffi::CString;
use std::fs;
use std::io;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;

pub const ADB: &str = "adb";
pub const SCRCPY: &str = "scrcpy";
pub const SCRCPY_APP: &str = "scrcpy-app";
pub const BUNDLE: [(&str, u32, &[u8]); 6] = [
    ("adb", 0o755, include_bytes!("../assets/scrcpy/adb")),
    ("scrcpy", 0o755, include_bytes!("../assets/scrcpy/scrcpy")),
    ("scrcpy-server", 0o644, include_bytes!("../assets/scrcpy/scrcpy-server")),
    ("LICENSE", 0o644, include_bytes!("../assets/scrcpy/LICENSE")),
    ("scrcpy.png", 0o644, include_bytes!("../assets/scrcpy/scrcpy.png")),
    ("disconnected.png", 0o644, include_bytes!("../assets/scrcpy/disconnected.png")),
];

pub const MENU_NAME: &str = "앱 메뉴";
pub const FIX_PERMISSION: &str = "권한 자동 설정";
/// 제조사와 상관없이 ADB 기능을 내보내는 장치
const UDEV_RULE: &str = r#"SUBSYSTEM=="usb", ENV{DEVTYPE}=="usb_device", ENV{ID_USB_INTERFACES}=="*:ff4201:*", TAG+="uaccess""#;

fn xdg(var: &str, fallback: &str) -> PathBuf {
    std::env::var_os(var)
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| home().join(fallback))
}

fn home() -> PathBuf {
    std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| "/".into())
}

pub fn data_dir() -> PathBuf {
    xdg("XDG_DATA_HOME", ".local/share").join("droidex")
}

pub fn config_dir() -> PathBuf {
    xdg("XDG_CONFIG_HOME", ".config").join("droidex")
}

pub fn set_mode(path: &Path, mode: u32) -> io::Result<()> {
    fs::set_permissions(path, fs::Permissions::from_mode(mode))
}

/// 보조 명령(adb)용 설정. 리눅스에서는 할 일이 없다.
pub fn quiet(cmd: &mut Command) -> &mut Command {
    cmd
}

/// 이 앱을 닫아도 계속 실행되게 한다.
pub fn detach(cmd: &mut Command) -> &mut Command {
    cmd.process_group(0)
}

/// 이 번호의 프로세스가 아직 이 실행 파일인지. /proc의 경로와 비교하므로 심볼릭 링크가 없는 경로여야 한다.
pub fn is_process(pid: u32, exe: &Path) -> bool {
    fs::read_link(format!("/proc/{pid}/exe")).is_ok_and(|p| p == exe)
}

pub fn close_process(pid: u32) {
    unsafe { libc::kill(pid as i32, libc::SIGTERM) };
}

pub fn usb_phones() -> Vec<UsbPhone> {
    let Ok(entries) = fs::read_dir("/sys/bus/usb/devices") else {
        return vec![];
    };
    entries.flatten().filter_map(|e| read_phone(&e.path())).collect()
}

fn read_attr(dir: &Path, name: &str) -> Option<String> {
    Some(fs::read_to_string(dir.join(name)).ok()?.trim().to_owned())
}

fn read_phone(dir: &Path) -> Option<UsbPhone> {
    let vendor = read_attr(dir, "idVendor")?;
    let hex = |d: &Path, n: &str| u8::from_str_radix(&read_attr(d, n)?, 16).ok();
    let interfaces: Vec<Interface> = fs::read_dir(dir)
        .ok()?
        .flatten()
        .filter_map(|e| {
            let p = e.path();
            Some((
                hex(&p, "bInterfaceClass")?,
                hex(&p, "bInterfaceSubClass")?,
                hex(&p, "bInterfaceProtocol")?,
            ))
        })
        .collect();
    if !is_phone(&vendor, &interfaces) {
        return None;
    }
    let bus: u32 = read_attr(dir, "busnum")?.parse().ok()?;
    let dev: u32 = read_attr(dir, "devnum")?.parse().ok()?;
    let node = CString::new(format!("/dev/bus/usb/{bus:03}/{dev:03}")).ok()?;
    Some(UsbPhone {
        serial: read_attr(dir, "serial").unwrap_or_default(),
        has_adb: interfaces.contains(&ADB_INTERFACE),
        accessible: unsafe { libc::access(node.as_ptr(), libc::R_OK | libc::W_OK) } == 0,
    })
}

/// PC 화면에 알림을 띄운다. 폰의 내용이 PC의 알림 기록에 남지 않게 한다.
pub fn popup(title: &str, text: &str) -> Result<(), String> {
    // 알림 창은 내용의 <, &를 서식으로 읽는다.
    let text = text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    let status = Command::new("notify-send")
        .args(["--app-name=DroiDex", "--icon=droidex", "--hint=int:transient:1", "--", title, &text])
        .status();
    match status {
        Ok(s) if s.success() => Ok(()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            Err("PC 팝업을 띄우려면 notify-send가 필요합니다. Ubuntu·Debian은 libnotify-bin, Fedora·Arch는 libnotify를 설치해 주세요.".into())
        }
        _ => Err("PC 팝업을 띄우지 못했습니다. PC의 알림 설정을 확인해 주세요.".into()),
    }
}

/// 관리자 권한으로 폰 접근 규칙(udev)을 설치한다.
pub fn fix_permission() -> Result<(), String> {
    let script = format!(
        "printf '%s\\n' '{UDEV_RULE}' > /etc/udev/rules.d/70-droidex.rules && udevadm control --reload && \
         udevadm trigger --action=add --subsystem-match=usb --settle"
    );
    crate::deps::as_root(&script)
}

pub fn installed_path() -> PathBuf {
    home().join(".local/bin/droidex")
}

/// 복사해 둔 실행 파일을 앱 메뉴에 등록한다.
pub fn add_shortcut(exe: &Path) -> io::Result<()> {
    let share = xdg("XDG_DATA_HOME", ".local/share");
    let apps = share.join("applications");
    let icons = share.join("icons/hicolor/scalable/apps");
    fs::create_dir_all(&apps)?;
    fs::create_dir_all(&icons)?;
    let icon = icons.join("droidex.svg");
    fs::write(&icon, include_bytes!("../assets/icon.svg"))?;
    fs::write(
        apps.join("droidex.desktop"),
        format!(
            "[Desktop Entry]\nType=Application\nName=DroiDex\nComment=폰의 앱과 삼성 DeX를 PC 창으로 실행\n\
             Exec=\"{}\"\nIcon={}\nCategories=Utility;\nKeywords=dex;samsung;galaxy;android;덱스;갤럭시;안드로이드;\nStartupWMClass=droidex\n",
            exe.display(),
            icon.display()
        ),
    )
}
