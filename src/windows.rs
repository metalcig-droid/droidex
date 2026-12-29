//! 윈도우 전용 부분: USB 폰 감지, 프로세스 제어, 저장 위치, 시작 메뉴 등록
use crate::device::{ADB_INTERFACE, Interface, UsbPhone, is_phone};
use std::ffi::OsString;
use std::io;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::ptr::null_mut;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Duration;
use windows_sys::Win32::Devices::DeviceAndDriverInstallation::*;
use windows_sys::Win32::Foundation::{CloseHandle, HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::System::Console::{ATTACH_PARENT_PROCESS, AttachConsole};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::{
    CREATE_NO_WINDOW, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::Shell::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

pub const ADB: &str = "adb.exe";
pub const SCRCPY: &str = "scrcpy.exe";
pub const SCRCPY_APP: &str = "scrcpy-app.exe";
macro_rules! bundle {
    ($($name:literal),+ $(,)?) => { [$(($name, 0, include_bytes!(concat!("../assets/scrcpy-win/", $name)))),+] };
}
pub const BUNDLE: [(&str, u32, &[u8]); 13] = bundle![
    "scrcpy.exe",
    "scrcpy-server",
    "adb.exe",
    "AdbWinApi.dll",
    "AdbWinUsbApi.dll",
    "SDL3.dll",
    "avcodec-63.dll",
    "avformat-63.dll",
    "avutil-61.dll",
    "swresample-7.dll",
    "libusb-1.0.dll",
    "scrcpy.png",
    "disconnected.png",
];

pub const MENU_NAME: &str = "시작 메뉴";
pub const FIX_PERMISSION: &str = "드라이버 받기";
const SAMSUNG_DRIVER: &str = "https://developer.samsung.com/android-usb-driver";
/// 제조사별 드라이버 목록
const OTHER_DRIVERS: &str = "https://developer.android.com/studio/run/oem-usb";
const PREFIX: &str = "USB\\VID_";

fn wide(s: impl AsRef<std::ffi::OsStr>) -> Vec<u16> {
    s.as_ref().encode_wide().chain([0]).collect()
}

/// 끝에 빈 문자열이 오는 문자열 목록(REG_MULTI_SZ)을 나눈다.
fn split_list(list: &[u16]) -> Vec<String> {
    list.split(|c| *c == 0).take_while(|s| !s.is_empty()).map(String::from_utf16_lossy).collect()
}

/// 필요한 파일이 모두 실행 파일 안에 있어 따로 설치할 것이 없다.
pub fn ensure() -> Result<(), String> {
    Ok(())
}

pub fn missing_names() -> Vec<&'static str> {
    vec![]
}

pub fn show_error(text: &str) {
    unsafe { MessageBoxW(null_mut(), wide(text).as_ptr(), wide("DroiDex").as_ptr(), MB_ICONERROR) };
}

/// PC 화면에 알림을 띄운다.
pub fn popup(title: &str, text: &str) -> Result<(), String> {
    static QUEUE: OnceLock<Sender<(String, String)>> = OnceLock::new();
    let queue = QUEUE.get_or_init(|| {
        let (tx, rx) = channel();
        std::thread::spawn(move || unsafe { show_popups(&rx) });
        tx
    });
    queue.send((title.into(), text.into())).map_err(|_| "PC 팝업을 띄우지 못했습니다.".into())
}

/// 윈도우의 알림은 작업 표시줄 아이콘에 딸려 있으므로, 알리는 동안만 아이콘을 둔다.
unsafe fn show_popups(queue: &Receiver<(String, String)>) {
    unsafe {
        let module = GetModuleHandleW(std::ptr::null());
        let mut icon: NOTIFYICONDATAW = std::mem::zeroed();
        icon.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
        icon.hWnd = CreateWindowExW(0, wide("STATIC").as_ptr(), std::ptr::null(), 0, 0, 0, 0, 0, HWND_MESSAGE, null_mut(), module, std::ptr::null());
        icon.uFlags = NIF_ICON | NIF_TIP | NIF_INFO;
        // build.rs가 1번으로 넣은 아이콘
        icon.hIcon = LoadIconW(module, 1 as _);
        fill(&mut icon.szTip, "DroiDex");
        while let Ok(mut next) = queue.recv() {
            let mut action = NIM_ADD;
            loop {
                fill(&mut icon.szInfoTitle, &next.0);
                fill(&mut icon.szInfo, &next.1);
                Shell_NotifyIconW(action, &icon);
                action = NIM_MODIFY;
                // 바로 바꾸면 앞의 알림을 읽을 수 없다.
                std::thread::sleep(Duration::from_secs(4));
                match queue.recv_timeout(Duration::from_secs(6)) {
                    Ok(more) => next = more,
                    Err(_) => break,
                }
            }
            Shell_NotifyIconW(NIM_DELETE, &icon);
        }
    }
}

/// 길면 잘라서 넣는다. 끝에는 0이 있어야 한다.
fn fill(field: &mut [u16], text: &str) {
    field.fill(0);
    let mut end = 0;
    for c in text.chars() {
        if end + c.len_utf16() >= field.len() {
            break;
        }
        end += c.encode_utf16(&mut field[end..]).len();
    }
}

pub const WINDOW_ARG: &str = "--window";
pub const SCREEN_FAILED: i32 = 2;
const RENDERER: &str = "WGPU_BACKEND";

/// 창이 제대로 그려진 방식을 적어 두는 파일
fn renderer_file() -> PathBuf {
    data_dir().join("renderer")
}

/// 창을 띄운다. 오래된 그래픽 드라이버가 충돌하면 OpenGL로 다시 띄운다.
pub fn launch() -> i32 {
    std::thread::spawn(forward_hangul_key);
    let code = open_window();
    // 폰 창이 남아 있는 동안은 한/영 키를 계속 바꿔 준다.
    while phone_window_open() {
        std::thread::sleep(Duration::from_secs(1));
    }
    code
}

fn open_window() -> i32 {
    let file = renderer_file();
    let mut renderers = ["vulkan,dx12,gl", "gl"];
    if std::fs::read_to_string(&file).is_ok_and(|s| s == renderers[1]) {
        renderers.reverse();
    }
    for renderer in renderers {
        let _ = std::fs::remove_file(&file);
        let child = std::env::current_exe().and_then(|exe| Command::new(exe).arg(WINDOW_ARG).env(RENDERER, renderer).status());
        match child.map(|status| status.code()) {
            // 1은 자식이 이미 오류를 알린 경우
            Ok(Some(code @ (0 | 1))) => return code,
            Ok(_) if file.exists() => {
                show_error("DroiDex가 예기치 않게 종료됐습니다. 다시 실행해 주세요.");
                return 1;
            }
            Ok(_) => {}
            Err(e) => {
                show_error(&format!("DroiDex를 실행하지 못했습니다: {e}"));
                return 1;
            }
        }
    }
    show_error("화면을 열지 못했습니다. 그래픽 드라이버를 최신 버전으로 업데이트한 뒤 다시 실행해 주세요.");
    1
}

/// scrcpy는 한/영 키를 폰에 보내지 않는다. 폰 창에서 누르면 폰의 한영 전환 키인 Shift+Space로 바꾼다.
fn forward_hangul_key() {
    unsafe {
        let hook = SetWindowsHookExW(WH_KEYBOARD_LL, Some(on_key), GetModuleHandleW(std::ptr::null()), 0);
        if hook.is_null() {
            return;
        }
        let mut msg = std::mem::zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {}
    }
}

unsafe extern "system" fn on_key(code: i32, message: WPARAM, data: LPARAM) -> LRESULT {
    const SPACE: u32 = 0x39;
    const RIGHT_ALT: u32 = 0x38;
    static HELD: AtomicBool = AtomicBool::new(false);
    unsafe {
        let key = &*(data as *const KBDLLHOOKSTRUCT);
        if code != HC_ACTION as i32
            || key.vkCode != u32::from(VK_HANGUL)
            || key.scanCode == SPACE
            || key.flags & LLKHF_INJECTED != 0
            || !is_phone_window(GetForegroundWindow())
        {
            return CallNextHookEx(null_mut(), code, message, data);
        }
        let down = matches!(message as u32, WM_KEYDOWN | WM_SYSKEYDOWN);
        // 오른쪽 Alt 자리의 키는 누르고 있으면 반복된다. 한/영 전용 키는 떼는 신호가 없을 수 있다.
        let repeated = HELD.swap(down, Ordering::Relaxed) && key.scanCode == RIGHT_ALT;
        if down && !repeated {
            send_shift_space();
        }
    }
    1
}

fn send_shift_space() {
    let key = |scan, flags| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT { wVk: 0, wScan: scan, dwFlags: KEYEVENTF_SCANCODE | flags, time: 0, dwExtraInfo: 0 },
        },
    };
    const SHIFT: u16 = 0x2A;
    const SPACE: u16 = 0x39;
    let keys = [key(SHIFT, 0), key(SPACE, 0), key(SPACE, KEYEVENTF_KEYUP), key(SHIFT, KEYEVENTF_KEYUP)];
    unsafe { SendInput(keys.len() as u32, keys.as_ptr(), size_of::<INPUT>() as i32) };
}

/// DroiDex가 띄운 폰 창인지
fn is_phone_window(window: HWND) -> bool {
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(window, &mut pid) };
    let lower = |p: &Path| p.to_string_lossy().to_lowercase();
    unsafe { process_path(pid) }.is_some_and(|p| {
        p.file_name().is_some_and(|n| n.eq_ignore_ascii_case(SCRCPY) || n.eq_ignore_ascii_case(SCRCPY_APP))
            && lower(&p).starts_with(&lower(&data_dir()))
    })
}

fn phone_window_open() -> bool {
    unsafe extern "system" fn check(window: HWND, found: LPARAM) -> i32 {
        if unsafe { IsWindowVisible(window) } != 0 && is_phone_window(window) {
            unsafe { *(found as *mut bool) = true };
            return 0;
        }
        1
    }
    let mut found = false;
    unsafe { EnumWindows(Some(check), &raw mut found as LPARAM) };
    found
}

/// 창이 몇 번 그려진 뒤 부른다.
pub fn window_works() {
    let _ = std::fs::write(renderer_file(), std::env::var(RENDERER).unwrap_or_default());
}

/// 창 프로그램은 콘솔이 없으므로, 터미널에서 실행했을 때 그 터미널에 출력하도록 붙인다.
pub fn attach_console() {
    unsafe { AttachConsole(ATTACH_PARENT_PROCESS) };
}

fn known_dir(var: &str) -> PathBuf {
    std::env::var_os(var).map(PathBuf::from).unwrap_or_else(std::env::temp_dir)
}

pub fn data_dir() -> PathBuf {
    known_dir("LOCALAPPDATA").join("DroiDex")
}

pub fn config_dir() -> PathBuf {
    known_dir("APPDATA").join("DroiDex")
}

pub fn set_mode(_: &Path, _: u32) -> io::Result<()> {
    Ok(())
}

/// 콘솔 프로그램을 실행할 때 검은 창이 뜨지 않게 한다.
pub fn quiet(cmd: &mut Command) -> &mut Command {
    cmd.creation_flags(CREATE_NO_WINDOW)
}

/// 윈도우에서는 이 앱을 닫아도 자식 프로세스가 유지된다.
pub fn detach(cmd: &mut Command) -> &mut Command {
    quiet(cmd)
}

/// 이 번호의 프로세스가 아직 이 실행 파일인지
pub fn is_process(pid: u32, exe: &Path) -> bool {
    unsafe { process_path(pid) }.is_some_and(|p| p.as_os_str().eq_ignore_ascii_case(exe))
}

unsafe fn process_path(pid: u32) -> Option<PathBuf> {
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if process.is_null() {
            return None;
        }
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(process, 0, buf.as_mut_ptr(), &mut len);
        CloseHandle(process);
        (ok != 0).then(|| OsString::from_wide(&buf[..len as usize]).into())
    }
}

/// 창 닫기를 요청하고, 3초 안에 끝나지 않으면 강제로 끝낸다.
pub fn close_process(pid: u32) {
    let kill = |force: &[&str]| quiet(Command::new("taskkill").args(["/PID", &pid.to_string()]).args(force)).output();
    let _ = kill(&[]);
    for _ in 0..30 {
        if unsafe { process_path(pid) }.is_none() {
            return;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    let _ = kill(&["/F"]);
}

/// 연결된 USB 장치 하나. 폰은 기능(인터페이스)마다 `&MI_xx`가 붙은 하위 장치로 나뉜다.
struct Node {
    id: String,
    compatible: Vec<String>,
    /// 드라이버가 설치되어 정상 동작하는지
    working: bool,
}

pub fn usb_phones() -> Vec<UsbPhone> {
    phones(&usb_nodes())
}

fn usb_nodes() -> Vec<Node> {
    let flags = CM_GETIDLIST_FILTER_ENUMERATOR | CM_GETIDLIST_FILTER_PRESENT;
    let usb = wide("USB");
    let mut len = 0;
    let mut list = vec![];
    unsafe {
        if CM_Get_Device_ID_List_SizeW(&mut len, usb.as_ptr(), flags) != CR_SUCCESS {
            return vec![];
        }
        list.resize(len as usize, 0);
        if CM_Get_Device_ID_ListW(usb.as_ptr(), list.as_mut_ptr(), len, flags) != CR_SUCCESS {
            return vec![];
        }
    }
    split_list(&list).into_iter().filter(|id| id.to_ascii_uppercase().starts_with(PREFIX)).filter_map(read_node).collect()
}

fn read_node(id: String) -> Option<Node> {
    unsafe {
        let mut node = 0;
        if CM_Locate_DevNodeW(&mut node, wide(&id).as_ptr(), CM_LOCATE_DEVNODE_NORMAL) != CR_SUCCESS {
            return None;
        }
        let (mut status, mut problem) = (0, 0);
        let ok = CM_Get_DevNode_Status(&mut status, &mut problem, node, 0) == CR_SUCCESS;
        let mut buf = [0u16; 2048];
        let mut bytes = size_of_val(&buf) as u32;
        let read = CM_Get_DevNode_Registry_PropertyW(
            node,
            CM_DRP_COMPATIBLEIDS,
            null_mut(),
            buf.as_mut_ptr().cast(),
            &mut bytes,
            0,
        );
        let compatible = if read == CR_SUCCESS { split_list(&buf) } else { vec![] };
        Some(Node { id, compatible, working: ok && status & DN_HAS_PROBLEM == 0 })
    }
}

/// `USB\Class_ff&SubClass_42&Prot_01` -> (0xff, 0x42, 0x01)
fn interface(id: &str) -> Option<Interface> {
    let id = id.to_ascii_uppercase();
    if id == "USB\\MS_COMP_MTP" {
        return Some((0x06, 0x01, 0x01));
    }
    let mut parts = id.strip_prefix("USB\\CLASS_")?.split('&');
    let hex = |s: Option<&str>, prefix: &str| u8::from_str_radix(s?.strip_prefix(prefix)?, 16).ok();
    Some((hex(parts.next(), "")?, hex(parts.next(), "SUBCLASS_")?, hex(parts.next(), "PROT_")?))
}

/// `VID_04E8&PID_6860` -> `04E8`
fn vendor(model: &str) -> &str {
    model.strip_prefix("VID_").and_then(|s| s.get(..4)).unwrap_or("")
}

fn phones(nodes: &[Node]) -> Vec<UsbPhone> {
    let model = |id: &str| id.split('\\').nth(1).unwrap_or("").to_ascii_uppercase();
    nodes
        .iter()
        .filter(|n| !model(&n.id).contains("&MI_"))
        .filter_map(|phone| {
            let own = model(&phone.id);
            let parts: Vec<(Interface, bool)> = nodes
                .iter()
                .filter(|n| model(&n.id).split("&MI_").next() == Some(&own))
                .flat_map(|n| n.compatible.iter().filter_map(|c| interface(c)).map(|i| (i, n.working)))
                .collect();
            let interfaces: Vec<Interface> = parts.iter().map(|p| p.0).collect();
            is_phone(vendor(&own), &interfaces).then(|| UsbPhone {
                serial: phone.id.rsplit('\\').next().unwrap_or("").into(),
                has_adb: interfaces.contains(&ADB_INTERFACE),
                accessible: parts.iter().any(|p| *p == (ADB_INTERFACE, true)),
            })
        })
        .collect()
}

/// 드라이버는 직접 배포할 수 없으므로 제조사의 내려받기 페이지를 연다.
pub fn fix_permission() -> Result<(), String> {
    let samsung = usb_nodes().iter().any(|n| n.id.to_ascii_uppercase().starts_with("USB\\VID_04E8"));
    let page = if samsung { SAMSUNG_DRIVER } else { OTHER_DRIVERS };
    Command::new("rundll32")
        .args(["url.dll,FileProtocolHandler", page])
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("브라우저를 열지 못했습니다: {e}\n{page} 에서 직접 받아 주세요."))
}

pub fn installed_path() -> PathBuf {
    known_dir("LOCALAPPDATA").join("Programs\\DroiDex\\droidex.exe")
}

/// 복사해 둔 실행 파일의 바로가기를 시작 메뉴에 만든다.
pub fn add_shortcut(exe: &Path) -> io::Result<()> {
    let link = known_dir("APPDATA").join("Microsoft\\Windows\\Start Menu\\Programs\\DroiDex.lnk");
    let script = "$ErrorActionPreference='Stop'; $s=(New-Object -ComObject WScript.Shell).CreateShortcut($env:DROIDEX_LINK); \
        $s.TargetPath=$env:DROIDEX_EXE; $s.Save()";
    let output = quiet(Command::new("powershell").args(["-NoProfile", "-NonInteractive", "-Command", script]))
        .env("DROIDEX_LINK", link)
        .env("DROIDEX_EXE", exe)
        .output()?;
    if output.status.success() { Ok(()) } else { Err(io::Error::other("바로가기를 만들지 못했습니다")) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node(id: &str, compatible: &[&str], working: bool) -> Node {
        Node { id: id.into(), compatible: compatible.iter().map(|s| s.to_string()).collect(), working }
    }
    const PHONE: &str = "USB\\VID_04E8&PID_6860\\R3CX00TESTK";
    const COMPOSITE: [&str; 2] = ["USB\\DevClass_00&SubClass_00&Prot_00", "USB\\COMPOSITE"];
    const MTP: [&str; 2] = ["USB\\Class_06&SubClass_01&Prot_01", "USB\\Class_06"];
    const ADB_IDS: [&str; 3] = ["USB\\Class_ff&SubClass_42&Prot_01", "USB\\Class_ff&SubClass_42", "USB\\Class_ff"];

    #[test]
    fn reads_phone_and_driver_state() {
        let phone = |adb: Option<bool>| {
            let mut nodes = vec![node(PHONE, &COMPOSITE, true), node("USB\\VID_04E8&PID_6860&MI_00\\7&1&0&0000", &MTP, true)];
            nodes.extend(adb.map(|ok| node("USB\\VID_04E8&PID_6860&MI_03\\7&1&0&0003", &ADB_IDS, ok)));
            phones(&nodes)
        };
        let expect = |has_adb, accessible| vec![UsbPhone { serial: "R3CX00TESTK".into(), has_adb, accessible }];
        assert_eq!(phone(None), expect(false, false));
        assert_eq!(phone(Some(false)), expect(true, false));
        assert_eq!(phone(Some(true)), expect(true, true));
    }

    #[test]
    fn ignores_samsung_ssd() {
        assert!(phones(&[node("USB\\VID_04E8&PID_61F5\\S1", &["USB\\Class_08&SubClass_06&Prot_50"], true)]).is_empty());
    }

    #[test]
    fn recognizes_own_process() {
        let exe = std::env::current_exe().unwrap();
        assert!(is_process(std::process::id(), &exe));
        assert!(!is_process(std::process::id(), &exe.with_file_name("none.exe")));
        usb_nodes();
    }
}
