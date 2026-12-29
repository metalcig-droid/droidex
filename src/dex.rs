//! 내장된 scrcpy·adb를 풀어 DeX를 실행하고, 무선 연결과 앱 메뉴 등록을 처리한다.
use crate::apps::{self, App};
use crate::device::{self, Props, Status, Target};
use crate::layout::{self, Cell};
use crate::mdns;
use crate::notices::{self, Notice};
use crate::pair::{self, Pairing};
use crate::platform::{self, ADB, SCRCPY, data_dir, installed_path};
use crate::screen::{self, Size};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{self, Read};
use std::net::{SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Mutex;
use std::thread::sleep;
use std::time::{Duration, Instant};

/// 앱이 전체 화면이 아닌 창으로 열리게 하는 방법이 이 버전(안드로이드 17)부터 다르다.
/// 이 버전부터는 scrcpy에 데스크톱 모드를 요청하고, 그 전에는 화면을 만든 뒤 창 모드로 바꾼다.
const DESKTOP_MODE_SDK: u32 = 37;
/// 이 버전(안드로이드 15)부터 폰의 실제 화면만 따로 끌 수 있다.
const DISPLAY_POWER_SDK: u32 = 35;
const ADB_PORT: u16 = 5555;
/// 앱 창의 처음 크기와 배율. 폰 화면처럼 세로로 연다.
const APP_SIZE: &str = "600x1000/200";

/// scrcpy 버전을 올리면 이 값도 바꿔야 새 파일로 풀린다 (build.sh와 동일하게 유지).
const BUNDLE_VERSION: &str = "scrcpy-5.2";
/// 플립의 바깥 화면 번호
const COVER_DISPLAY: &str = "1";
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    /// 마지막으로 성공한 무선 주소 (IP:포트)
    pub wireless: Option<String>,
    /// 이 PC에서 써 본 폰들의 일련번호. 같은 공유기에 있으면 케이블 없이 찾아 연결한다.
    pub phones: Vec<String>,
    /// DeX나 앱 창을 한 번이라도 띄웠는지. 그전에는 처음 사용 안내를 보여준다.
    pub started_once: bool,
    /// 앱을 열면 DeX를 바로 시작할지
    pub auto_start: bool,
    /// PC에 창이 떠 있는 동안 폰이 저절로 잠기지 않게 한다.
    pub keep_unlocked: bool,
    /// 소리를 PC로 가져오지 않고 폰에서 나오게 한다.
    pub phone_audio: bool,
    /// 폰에 새 알림이 오면 PC에 팝업으로 알린다.
    pub notice_popup: bool,
    /// 직접 고른 DeX 해상도. 없으면 모니터에 맞춘다.
    pub resolution: Option<Size>,
    /// 모니터 해상도 그대로 전체 화면으로 띄운다. 켜면 resolution은 쓰지 않는다.
    pub fullscreen: bool,
}

fn config_path() -> PathBuf {
    platform::config_dir().join("config.json")
}

pub fn load_config() -> Config {
    fs::read(config_path())
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

pub fn update_config(change: impl FnOnce(&mut Config)) -> io::Result<()> {
    let mut config = load_config();
    change(&mut config);
    let path = config_path();
    fs::create_dir_all(path.parent().unwrap())?;
    fs::write(path, serde_json::to_vec_pretty(&config)?)
}

/// 임시 이름으로 쓴 뒤 바꿔치기해서, 실행 중인 파일도 안전하게 교체한다.
fn write_atomic(path: &Path, bytes: &[u8], mode: u32) -> io::Result<()> {
    let tmp = path.with_file_name(format!(
        ".{}.{}",
        path.file_name().unwrap().to_string_lossy(),
        std::process::id()
    ));
    fs::write(&tmp, bytes)?;
    platform::set_mode(&tmp, mode)?;
    fs::rename(tmp, path)
}

pub struct Tools {
    dir: PathBuf,
    /// 이 앱에서 띄운 앱 창들 (폰과 패키지 이름별)
    app_windows: Mutex<HashMap<String, Child>>,
    /// 무선으로 폰을 마지막으로 찾아본 때
    last_search: Mutex<Option<Instant>>,
}

impl Tools {
    pub fn extract() -> io::Result<Self> {
        let dir = data_dir().join(BUNDLE_VERSION);
        fs::create_dir_all(&dir)?;
        // 앱 창은 이름이 다른 사본으로 실행해 DeX 창과 구별한다.
        let copy = platform::BUNDLE.into_iter().find(|f| f.0 == SCRCPY).map(|f| (platform::SCRCPY_APP, f.1, f.2));
        for (name, mode, bytes) in platform::BUNDLE.into_iter().chain(copy) {
            let path = dir.join(name);
            if fs::metadata(&path).map(|m| m.len()).ok() != Some(bytes.len() as u64) {
                write_atomic(&path, bytes, mode)?;
            }
        }
        // 실행 중인 프로세스의 경로와 비교하는 데 쓴다. 윈도우에서는 canonicalize가 \\?\ 형식으로 바꿔 버린다.
        let dir = if cfg!(windows) { dir } else { dir.canonicalize()? };
        Ok(Self { dir, app_windows: Mutex::default(), last_search: Mutex::default() })
    }

    fn adb(&self, args: &[&str]) -> Result<String, String> {
        run(Command::new(self.dir.join(ADB)).args(args), Duration::from_secs(10))
    }

    /// 현재 폰 상태, 바로 쓸 수 있는 폰들, 새로 꽂은 폰의 문제를 확인한다. 케이블이 없으면 전에 쓰던 폰에 무선으로 연결해 본다.
    pub fn status(&self, cache: &mut HashMap<String, Props>) -> (Status, Vec<Target>, Option<Status>) {
        let usb = platform::usb_phones();
        let list = || self.adb(&["devices"]).map(|o| device::parse_adb_devices(&o)).unwrap_or_default();
        let mut adb = list();
        if usb.is_empty()
            && let Some(addr) = load_config().wireless
            && !adb.iter().any(|d| d.id == addr && d.state == device::AdbState::Device)
            && reachable(&addr)
        {
            // 끊긴 연결이 목록에 남아 있으면 connect가 새로 붙지 않는다.
            let _ = self.adb(&["disconnect", &addr]);
            let _ = self.adb(&["connect", &addr]);
            adb = list();
        }
        cache.retain(|id, _| adb.iter().any(|d| d.id == *id));
        // 연결된 폰이 있으면 나머지 폰은 가끔만 찾는다.
        let search = if adb.iter().any(|d| d.state == device::AdbState::Device) {
            self.last_search.lock().unwrap().is_none_or(|t| t.elapsed() > Duration::from_secs(15))
        } else {
            usb.is_empty()
        };
        // 연결된 폰의 일련번호를 아직 모르면 다음 차례에 찾는다.
        if search && adb.iter().all(|d| d.state != device::AdbState::Device || cache.contains_key(&d.id)) {
            *self.last_search.lock().unwrap() = Some(Instant::now());
            if self.connect_known_phones(cache) {
                adb = list();
            }
        }
        for d in adb.iter().filter(|d| d.state == device::AdbState::Device) {
            if cache.get(&d.id).is_none_or(|p| p.locked)
                && let Some(p) = self.props(&d.id)
            {
                self.remember(&p.serial);
                cache.insert(d.id.clone(), p);
            }
        }
        (device::evaluate(&usb, &adb, cache), device::ready(&usb, &adb, cache), device::new_phone_problem(&usb, &adb, cache))
    }

    /// 써 본 폰 중 연결되지 않은 폰의 '무선 디버깅'이 켜져 있으면 공유기에서 찾아 연결한다.
    /// USB로 이 PC를 허용한 폰은 따로 페어링하지 않아도 된다.
    fn connect_known_phones(&self, cache: &HashMap<String, Props>) -> bool {
        let mut missing = load_config().phones;
        missing.retain(|serial| !cache.values().any(|p| p.serial == *serial));
        let found = if missing.is_empty() { vec![] } else { mdns::find_phones(&missing) };
        let connect = |addr: &SocketAddr| self.adb(&["connect", &addr.to_string()]).is_ok_and(|o| o.contains("connected to"));
        found.iter().filter(|addr| connect(addr)).count() > 0
    }

    /// QR 코드를 찍은 폰이 있으면 페어링하고 일련번호를 돌려준다. 아직 없으면 None.
    pub fn pair(&self, pairing: &Pairing) -> Option<Result<String, String>> {
        let addr = mdns::find_pairing(&pairing.name).first()?.to_string();
        let output = self.adb(&["pair", &addr, &pairing.password]);
        Some(match output.as_deref().map(pair::paired_serial) {
            Ok(Some(serial)) => Ok(serial.to_owned()),
            _ => Err("폰과 페어링하지 못했습니다. '케이블 없이 연결'을 다시 눌러 새 QR 코드를 찍어 주세요.".into()),
        })
    }

    /// 방금 페어링한 폰에 연결한다. 폰이 새 연결을 알리기까지 몇 초 걸릴 수 있다.
    pub fn connect_paired(&self, serial: &str) -> Result<(), String> {
        self.remember(serial);
        for _ in 0..15 {
            for addr in mdns::find_phones(&[serial.to_owned()]) {
                if self.adb(&["connect", &addr.to_string()]).is_ok_and(|o| o.contains("connected to")) {
                    return Ok(());
                }
            }
            sleep(Duration::from_millis(400));
        }
        Err("페어링은 됐지만 폰에 연결하지 못했습니다. 폰의 '무선 디버깅'을 껐다 켜 보세요. 켜지면 자동으로 연결합니다.".into())
    }

    /// 다음에 케이블 없이 찾을 수 있게 폰의 일련번호를 저장한다.
    fn remember(&self, serial: &str) {
        if !serial.is_empty() && !load_config().phones.iter().any(|s| s == serial) {
            let _ = update_config(|c| c.phones.push(serial.to_owned()));
        }
    }

    fn props(&self, id: &str) -> Option<Props> {
        let cmd = "getprop ro.product.manufacturer; getprop ro.product.model; getprop ro.build.version.oneui; getprop ro.build.version.sdk; getprop ro.serialno; am get-started-user-state 0";
        device::parse_props(&self.adb(&["-s", id, "shell", cmd]).ok()?)
    }

    /// DeX 창을 띄우고(이 폰의 DeX가 이미 떠 있으면 끝내고), 폰에 화면이 만들어질 때까지 기다린다.
    pub fn start(&self, target: &Target, (size, fullscreen): (Size, bool)) -> Result<(), String> {
        let mut args = screen::scrcpy_args(size);
        args.extend(fullscreen.then(|| "--fullscreen".into()));
        args.extend((target.sdk >= DESKTOP_MODE_SDK).then(|| "--vd-desktop-mode".into()));
        args.extend(load_config().phone_audio.then(|| "--no-audio".into()));
        args.push(format!("--window-title=DeX - {}", target.model));
        self.stop(target);
        fs::create_dir_all(data_dir().join("dex")).map_err(|e| e.to_string())?;
        let mut child = self.launch(SCRCPY, target, &args, &dex_file(target, "log"))?;
        fs::write(dex_file(target, "pid"), child.id().to_string()).map_err(|e| e.to_string())?;
        if target.sdk < DESKTOP_MODE_SDK {
            let (display, _) = current_display(target)?;
            let mode = layout::FREEFORM.to_string();
            self.adb(&["-s", &target.id, "shell", "wm", "set-display-windowing-mode", "-d", &display, &mode])?;
        }
        std::thread::spawn(move || child.wait());
        let _ = update_config(|c| c.started_once = true);
        Ok(())
    }

    /// 앱 하나를 독립된 창으로 띄운다. 창 크기를 바꾸면 앱 화면도 따라 바뀐다.
    pub fn open_app(&self, target: &Target, app: &App) -> Result<(), String> {
        let mut windows = self.app_windows.lock().unwrap();
        windows.retain(|_, child| matches!(child.try_wait(), Ok(None)));
        let key = format!("{}.{}.{}", target.serial, app.package, app.user);
        let title = format!("{} - {}", app.name, target.model);
        if windows.contains_key(&key) {
            return Err(format!("'{}' 창이 이미 열려 있습니다.", app.name));
        }
        // 폰의 소리는 폰마다 한 창으로만 보낼 수 있다.
        let silent = load_config().phone_audio
            || self.running(target).is_some()
            || self.sound_window(target).is_some();
        let mut args = vec![
            format!("--new-display={APP_SIZE}"),
            "--flex-display".into(),
            "--no-vd-system-decorations".into(),
            format!("--window-title={title}"),
        ];
        args.extend(silent.then(|| "--no-audio".into()));
        // scrcpy는 듀얼 앱을 열 수 없으므로 빈 화면을 만든 뒤 직접 연다.
        args.extend((app.user == 0).then(|| format!("--start-app={}", app.package)));
        let logs = data_dir().join("apps");
        fs::create_dir_all(&logs).map_err(|e| e.to_string())?;
        let log = logs.join(format!("{key}.log"));
        let child = self.launch(platform::SCRCPY_APP, target, &args, &log)?;
        if !silent {
            let _ = fs::write(sound_record(target), format!("{}\n{title}", child.id()));
        }
        windows.insert(key, child);
        if let Some((display, _)) = parse_display(&fs::read_to_string(log).unwrap_or_default()) {
            if app.user != 0 {
                let open = layout::set_mode(&display, layout::FULLSCREEN, &app.user.to_string(), &app.package);
                self.adb(&["-s", &target.id, "shell", &open])?;
            }
            self.fill_window(target, app, &display);
        }
        let _ = update_config(|c| c.started_once = true);
        Ok(())
    }

    /// 폰의 소리를 PC로 가져오고 있는 앱 창의 이름. 이 앱을 껐다 켜도 알 수 있게 파일에 적어 둔 것을 읽는다.
    pub fn sound_window(&self, target: &Target) -> Option<String> {
        let record = fs::read_to_string(sound_record(target)).ok()?;
        let (pid, name) = record.split_once('\n')?;
        platform::is_process(pid.parse().ok()?, &self.dir.join(platform::SCRCPY_APP)).then(|| name.to_owned())
    }

    /// DeX에서 창으로 썼던 앱은 폰이 그 상태를 기억해 작은 창으로 뜬다. 그러면 그 작업을 비우고 화면을 꽉 채워 다시 연다.
    /// 플립을 접고 있으면 폰이 일부 앱을 바깥 화면으로 보내 창이 검게 남으므로 다시 옮긴다.
    fn fill_window(&self, target: &Target, app: &App, display: &str) {
        let mut seen = 0;
        for _ in 0..10 {
            sleep(Duration::from_millis(300));
            let Ok(activities) = self.adb(&["-s", &target.id, "shell", "dumpsys activity activities"]) else {
                return;
            };
            if let Some(task) = layout::task_of(&activities, COVER_DISPLAY, app.user, &app.package) {
                let _ = self.adb(&["-s", &target.id, "shell", "am", "display", "move-stack", task, display]);
            } else if let Some(window) = layout::windows(&activities, display).first() {
                seen += 1;
                // 앱이 켜지는 도중에 바깥 화면으로 가기도 하므로 플립에서는 조금 더 지켜본다.
                if seen < 4 && activities.contains(&format!("\nDisplay #{COVER_DISPLAY} ")) {
                    continue;
                }
                if window.fullscreen.is_none() {
                    let open = layout::set_mode(display, layout::FULLSCREEN, &app.user.to_string(), &app.package);
                    let _ = self.adb(&["-s", &target.id, "shell", &format!("am stack remove {}; {open}", window.task)]);
                }
                return;
            }
        }
    }

    /// 폰에 설치된 앱 목록. 앱 이름을 하나씩 읽으므로 몇 초 걸린다.
    pub fn list_apps(&self, target: &Target) -> Result<Vec<App>, String> {
        let mut cmd = self.scrcpy(SCRCPY, target);
        let mut apps = apps::parse(&run(cmd.arg("--list-apps"), Duration::from_secs(60))?);
        // 듀얼 앱이 없는 폰에서는 오류가 나거나 비어 있다.
        let dual = format!(
            "cmd package query-activities --brief --user {} -a android.intent.action.MAIN -c android.intent.category.LAUNCHER",
            apps::DUAL_USER
        );
        apps::add_dual(&mut apps, &self.adb(&["-s", &target.id, "shell", &dual]).unwrap_or_default());
        if apps.is_empty() { Err("폰에서 앱 목록을 읽지 못했습니다. '새로고침'을 눌러 주세요.".into()) } else { Ok(apps) }
    }

    /// 폰의 알림과 다음에 쓸 `since`. `since` 뒤로 바뀐 것이 없으면 목록은 None이다.
    pub fn notices(&self, target: &Target, since: &str) -> Result<(String, Option<Vec<Notice>>), String> {
        let out = self.adb(&["-s", &target.id, "shell", &format!("since='{since}'\n{}", notices::SCRIPT)])?;
        notices::parse(&out).ok_or_else(|| "폰에서 알림을 읽지 못했습니다.".into())
    }

    fn scrcpy(&self, exe: &str, target: &Target) -> Command {
        let mut cmd = Command::new(self.dir.join(exe));
        cmd.args(["-s", &target.id])
            .env("ADB", self.dir.join(ADB))
            .env("SCRCPY_SERVER_PATH", self.dir.join("scrcpy-server"));
        cmd
    }

    /// scrcpy 창을 띄우고, 폰에 화면이 만들어질 때까지 기다린다.
    fn launch(&self, exe: &str, target: &Target, args: &[String], log_path: &Path) -> Result<Child, String> {
        let err = |e: io::Error| format!("창을 실행하지 못했습니다: {e}");
        let log = File::create(log_path).map_err(err)?;
        self.keep_windows_alive(target);
        let mut child = platform::detach(&mut self.scrcpy(exe, target))
            .args(args)
            // 폰에 실제 키보드처럼 연결한다. 기본 방식으로는 한글이 입력되지 않는다.
            .arg("--keyboard=uhid")
            .stdin(Stdio::null())
            .stdout(log.try_clone().map_err(err)?)
            .stderr(log)
            .spawn()
            .map_err(err)?;

        let deadline = Instant::now() + Duration::from_secs(25);
        loop {
            sleep(Duration::from_millis(200));
            let text = fs::read_to_string(log_path).unwrap_or_default();
            if let Ok(Some(_)) = child.try_wait() {
                return Err(format!("창이 바로 종료되었습니다.\n\n{}", tail(&text, 6)));
            }
            if text.contains("New display:") {
                // 앞의 창이 막 닫히던 참이면 그 창과 함께 끝났을 수 있으므로 다시 확인한다.
                self.keep_windows_alive(target);
                return Ok(child);
            }
            if Instant::now() > deadline {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("폰이 응답하지 않습니다.\n\n{}", tail(&text, 6)));
            }
        }
    }

    /// 폰을 깨우고, 폰을 잠가도 창이 검게 꺼지지 않게 한다. 폰에서 한 번에 하나만 돌고, 이 앱을 닫아도 창이 남아 있으면 계속된다.
    fn keep_windows_alive(&self, target: &Target) {
        if target.sdk < DISPLAY_POWER_SDK {
            return;
        }
        let _ = self.set_keep_unlocked(target, load_config().keep_unlocked);
        let child = platform::detach(&mut Command::new(self.dir.join(ADB)))
            .args(["-s", &target.id, "shell", include_str!("awake.sh")])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn();
        if let Ok(mut child) = child {
            let (tx, rx) = std::sync::mpsc::channel();
            std::thread::spawn(move || {
                // 폰이 깨어나면 한 글자 이상 온다.
                let _ = child.stdout.as_mut().unwrap().read(&mut [0; 16]);
                let _ = tx.send(());
                child.wait()
            });
            let _ = rx.recv_timeout(Duration::from_secs(10));
        }
    }

    /// 폰의 awake.sh가 읽는 표시 파일을 만들거나 지운다. 창이 떠 있는 중에도 바로 적용된다.
    pub fn set_keep_unlocked(&self, target: &Target, on: bool) -> Result<(), String> {
        let cmd = if on { "touch" } else { "rm -f" };
        self.adb(&["-s", &target.id, "shell", cmd, "/data/local/tmp/droidex-keep"]).map(|_| ())
    }

    /// 폰이 잠겨 있는지. 잠긴 동안 폰은 DeX의 작업 표시줄을 숨긴다.
    pub fn phone_locked(&self, target: &Target) -> bool {
        self.adb(&["-s", &target.id, "shell", "dumpsys trust | grep -m 1 deviceLocked="]).is_ok_and(|out| out.contains("deviceLocked=1"))
    }

    /// 이 폰의 DeX 창의 프로세스 번호. 이 앱을 껐다 켜도 알 수 있게 파일에 적어 둔 것을 읽는다.
    pub fn running(&self, target: &Target) -> Option<u32> {
        let pid = fs::read_to_string(dex_file(target, "pid")).ok()?.parse().ok()?;
        platform::is_process(pid, &self.dir.join(SCRCPY)).then_some(pid)
    }

    pub fn stop(&self, target: &Target) {
        if let Some(pid) = self.running(target) {
            platform::close_process(pid);
            let deadline = Instant::now() + Duration::from_secs(5);
            while self.running(target).is_some() && Instant::now() < deadline {
                sleep(Duration::from_millis(100));
            }
        }
    }

    /// 열린 채 닫히지 않는 최근 앱 화면을 닫는다. 가상 화면에서는 홈·뒤로 버튼이 듣지 않는다.
    pub fn close_recents(&self, target: &Target) -> Result<(), String> {
        let (display, _) = current_display(target)?;
        let activities = self.adb(&["-s", &target.id, "shell", "dumpsys activity activities"])?;
        if let Some(task) = recents_task(&activities, &display) {
            self.adb(&["-s", &target.id, "shell", "am", "stack", "remove", task])?;
        }
        Ok(())
    }

    /// DeX에 열린 창들을 칸에 맞춰 배치한다. 칸보다 창이 많으면 오래된 창은 그대로 둔다.
    pub fn arrange(&self, target: &Target, cells: &[Cell]) -> Result<(), String> {
        let (display, size) = current_display(target)?;
        let activities = self.adb(&["-s", &target.id, "shell", "dumpsys activity activities"])?;
        let windows = layout::windows(&activities, &display);
        if windows.is_empty() {
            return Err("정렬할 창이 없습니다. DeX에서 앱을 먼저 열어 주세요.".into());
        }
        self.adb(&["-s", &target.id, "shell", &layout::commands(&windows, cells, &display, size)])?;
        Ok(())
    }

    /// USB로 연결된 폰을 무선으로 전환하고 무선 대상을 돌려준다.
    pub fn go_wireless(&self, usb: &Target) -> Result<Target, String> {
        let addrs = self.adb(&["-s", &usb.id, "shell", "ip -4 -o addr"])?;
        let ip = wifi_ip(&addrs).ok_or(
            "폰이 Wi-Fi에 연결되어 있지 않습니다.\n폰의 Wi-Fi를 켜고 이 PC와 같은 공유기에 연결한 뒤 다시 눌러 주세요.",
        )?;
        let addr = format!("{ip}:{ADB_PORT}");
        if !reachable(&addr) {
            self.adb(&["-s", &usb.id, "tcpip", &ADB_PORT.to_string()])?;
        }
        // 폰의 adb가 다시 켜지고 인증이 끝날 때까지 몇 초 걸린다.
        for _ in 0..12 {
            if reachable(&addr) {
                let _ = self.adb(&["connect", &addr]);
                if self.adb(&["-s", &addr, "get-state"]).is_ok_and(|s| s.trim() == "device") {
                    let _ = update_config(|c| c.wireless = Some(addr.clone()));
                    return Ok(Target { id: addr, wireless: true, ..usb.clone() });
                }
            }
            sleep(Duration::from_secs(1));
        }
        Err(format!(
            "폰({ip})에 무선으로 연결하지 못했습니다.\nPC와 폰이 같은 공유기에 연결되어 있는지 확인해 주세요. 손님용(게스트) Wi-Fi에서는 연결되지 않을 수 있습니다."
        ))
    }
}

/// 소리를 가져오는 앱 창의 프로세스 번호와 이름을 적어 두는 파일. 소리는 폰마다 한 창만 가져오므로 폰마다 하나면 된다.
fn sound_record(target: &Target) -> PathBuf {
    data_dir().join("apps").join(format!("{}.sound", target.serial))
}

/// 폰마다 DeX의 프로세스 번호(pid)와 scrcpy 기록(log)을 두는 파일
fn dex_file(target: &Target, kind: &str) -> PathBuf {
    data_dir().join("dex").join(format!("{}.{kind}", target.serial))
}

pub fn is_installed() -> bool {
    std::env::current_exe().is_ok_and(|p| p == installed_path())
        || same_as_running(&installed_path())
}

/// 새 버전을 받아 실행하면 내용이 달라 '앱 메뉴에 추가'가 다시 나타난다.
fn same_as_running(path: &Path) -> bool {
    let running = std::env::current_exe().and_then(fs::read);
    matches!((running, fs::read(path)), (Ok(a), Ok(b)) if a == b)
}

/// 실행 파일을 사용자 폴더에 복사하고 앱 메뉴에 등록한다.
pub fn install_to_menu() -> Result<(), String> {
    let install = || -> io::Result<()> {
        let exe = installed_path();
        fs::create_dir_all(exe.parent().unwrap())?;
        write_atomic(&exe, &fs::read(std::env::current_exe()?)?, 0o755)?;
        platform::add_shortcut(&exe)
    };
    install().map_err(|e| format!("{}에 추가하지 못했습니다. 열려 있는 다른 DroiDex 창을 닫고 다시 눌러 주세요.\n{e}", platform::MENU_NAME))
}

fn reachable(addr: &str) -> bool {
    addr.parse::<SocketAddr>()
        .is_ok_and(|a| TcpStream::connect_timeout(&a, Duration::from_millis(1200)).is_ok())
}

/// `ip -4 -o addr` 출력에서 Wi-Fi(wlan*) 주소를 찾는다.
fn wifi_ip(output: &str) -> Option<&str> {
    output.lines().find_map(|line| {
        let mut words = line.split_whitespace().skip(1);
        if !words.next()?.starts_with("wlan") || words.next()? != "inet" {
            return None;
        }
        words.next()?.split('/').next()
    })
}

/// 실행 중인 DeX 화면의 번호와 크기
fn current_display(target: &Target) -> Result<(String, Size), String> {
    let log = fs::read_to_string(dex_file(target, "log")).unwrap_or_default();
    parse_display(&log).ok_or_else(|| "DeX 화면을 찾지 못했습니다. DeX를 다시 시작해 주세요.".into())
}

/// scrcpy 기록의 `New display: 2560x1440/200 (id=61)`에서 화면 번호와 크기를 찾는다.
fn parse_display(log: &str) -> Option<(String, Size)> {
    let (size, rest) = log.split_once("New display: ")?.1.split_once('/')?;
    let (w, h) = size.split_once('x')?;
    let id = rest.split_once("(id=")?.1.split(')').next()?;
    Some((id.into(), (w.parse().ok()?, h.parse().ok()?)))
}

/// `dumpsys activity activities`에서 해당 화면에 떠 있는 최근 앱 화면의 작업 번호를 찾는다.
fn recents_task<'a>(dump: &'a str, display: &str) -> Option<&'a str> {
    let header = format!("Display #{display} ");
    dump.lines()
        .skip_while(|l| !l.starts_with(&header))
        .skip(1)
        .take_while(|l| !l.starts_with("Display #"))
        .find(|l| l.contains("* Task{") && l.contains(" type=recents "))?
        .split_once('#')?
        .1
        .split(' ')
        .next()
}

fn tail(text: &str, lines: usize) -> String {
    let all: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
    all[all.len().saturating_sub(lines)..].join("\n")
}

/// 명령을 실행해 표준 출력을 돌려준다. 폰이 도중에 빠져도 멈추지 않도록 시간 제한을 둔다.
fn run(cmd: &mut Command, timeout: Duration) -> Result<String, String> {
    let mut child = platform::quiet(cmd)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())?;
    let reader = |mut pipe: Box<dyn Read + Send>| {
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let mut buf = Vec::new();
            let _ = pipe.read_to_end(&mut buf);
            let _ = tx.send(String::from_utf8_lossy(&buf).into_owned());
        });
        rx
    };
    let out = reader(Box::new(child.stdout.take().unwrap()));
    let err = reader(Box::new(child.stderr.take().unwrap()));
    let deadline = Instant::now() + timeout;
    let status = loop {
        match child.try_wait().map_err(|e| e.to_string())? {
            Some(s) => break s,
            None if Instant::now() > deadline => {
                let _ = child.kill();
                let _ = child.wait();
                return Err("폰이 응답하지 않습니다. 케이블을 뽑았다가 다시 꽂아 주세요.".into());
            }
            None => sleep(Duration::from_millis(20)),
        }
    };
    // adb 서버가 파이프를 물고 있을 수 있으므로 읽기도 오래 기다리지 않는다.
    let read = |rx: std::sync::mpsc::Receiver<String>| rx.recv_timeout(Duration::from_secs(1)).unwrap_or_default();
    if status.success() { Ok(read(out)) } else { Err(read(err).trim().to_owned()) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_wifi_address() {
        let out = "1: lo    inet 127.0.0.1/8 scope host lo\\ valid_lft forever\n\
            20: rmnet1    inet 10.33.1.2/30 scope global rmnet1\n\
            34: wlan0    inet 192.168.0.10/24 brd 192.168.0.255 scope global wlan0\n";
        assert_eq!(wifi_ip(out), Some("192.168.0.10"));
        assert_eq!(wifi_ip("1: lo    inet 127.0.0.1/8 scope host lo"), None);
    }

    #[cfg(unix)]
    #[test]
    fn run_times_out_and_reports_errors() {
        let start = Instant::now();
        assert!(run(Command::new("sleep").arg("5"), Duration::from_millis(200)).is_err());
        assert!(start.elapsed() < Duration::from_secs(2));
        assert_eq!(run(Command::new("echo").arg("hi"), Duration::from_secs(5)).unwrap(), "hi\n");
        assert_eq!(run(Command::new("sh").args(["-c", "echo no >&2; exit 1"]), Duration::from_secs(5)), Err("no".into()));
    }

    #[test]
    fn finds_recents_only_on_dex_display() {
        assert_eq!(parse_display("x\n[server] INFO: New display: 2560x1440/200 (id=61)\n"), Some(("61".into(), (2560, 1440))));
        let dump = "Display #6 (activities from top to bottom):\n\
            \x20 * Task{aa #11 type=recents A=10168:com.sec.android.app.launcher.task.recents U=0 visible=true}\n\
            Display #61 (activities from top to bottom):\n\
            \x20 * Task{bb #22 type=standard A=1:com.sec.android.app.popupcalculator U=0}\n\
            \x20 * Task{cc #33 type=recents A=10168:com.sec.android.app.launcher.task.recents U=0 visible=true}\n\
            Display #0 (activities from top to bottom):\n";
        assert_eq!(recents_task(dump, "61"), Some("33"));
        assert_eq!(recents_task(dump, "0"), None);
    }

    #[test]
    fn tail_keeps_last_lines() {
        assert_eq!(tail("a\n\nb\nc\n", 2), "b\nc");
    }
}
