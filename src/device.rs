//! 폰 상태 감지: USB 연결 정보와 adb 결과를 합쳐 사용자에게 보여줄 상태 하나로 판정한다.
use std::collections::HashMap;

/// DeX 화면을 PC 창으로 띄울 수 있는 One UI. DeX를 지원하지 않는 모델(Z 플립4)에서도 된다.
const DEX_ONE_UI: u32 = 80000;
/// 앱을 창으로 띄우는 데 필요한 버전 (안드로이드 10)
const MIN_SDK: u32 = 29;
/// 폰 제조사의 USB 번호: 삼성, 구글, 샤오미, LG, 모토로라, 원플러스, 오포, 비보, 화웨이, 소니, 낫싱
const PHONE_VENDORS: [&str; 11] =
    ["04e8", "18d1", "2717", "1004", "22b8", "2a70", "22d9", "2d95", "12d1", "0fce", "2b0e"];

#[derive(Clone, Debug, PartialEq)]
pub struct UsbPhone {
    pub serial: String,
    /// 폰이 ADB 인터페이스를 내보내는지 = USB 디버깅이 켜져 있는지
    pub has_adb: bool,
    /// 이 PC에서 폰의 ADB를 쓸 수 있는지 (리눅스: 장치 파일 권한, 윈도우: 드라이버)
    pub accessible: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum AdbState {
    Device,
    Unauthorized,
    NoPermission,
    Other,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AdbDevice {
    pub id: String,
    pub state: AdbState,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Props {
    pub manufacturer: String,
    pub model: String,
    pub one_ui: u32,
    pub sdk: u32,
    pub serial: String,
    /// 폰을 켠 뒤 잠금을 한 번도 풀지 않았는지. 그전에는 앱과 DeX를 열 수 없다.
    pub locked: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Target {
    /// adb가 쓰는 주소. USB와 무선이 다르고, 무선은 연결할 때마다 바뀔 수 있다.
    pub id: String,
    /// 연결 방식이 바뀌어도 같은 일련번호
    pub serial: String,
    pub model: String,
    pub one_ui: u32,
    pub sdk: u32,
    /// DeX를 띄울 수 있는 갤럭시인지
    pub dex: bool,
    pub wireless: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Status {
    NoPhone,
    DebuggingOff,
    NoPermission,
    Unauthorized,
    Connecting,
    Locked,
    Unsupported { model: String, sdk: u32 },
    Ready(Target),
}

/// (클래스, 서브클래스, 프로토콜)
pub type Interface = (u8, u8, u8);
pub const ADB_INTERFACE: Interface = (0xff, 0x42, 0x01);

/// ADB가 있으면 폰이다. 없으면 폰 제조사의 장치 중 파일 전송(MTP)이나 모뎀 기능이 있는 것만 고른다.
/// 삼성 SSD나 디지털카메라 등은 제외된다.
pub fn is_phone(vendor: &str, interfaces: &[Interface]) -> bool {
    interfaces.contains(&ADB_INTERFACE)
        || PHONE_VENDORS.iter().any(|v| v.eq_ignore_ascii_case(vendor))
            && interfaces.iter().any(|i| matches!(i, (0x02 | 0x06, ..) | (0xff, 0xff, 0x00)))
}

pub fn parse_adb_devices(output: &str) -> Vec<AdbDevice> {
    output
        .lines()
        .skip_while(|l| !l.starts_with("List of devices"))
        .skip(1)
        .filter_map(|line| {
            let (id, rest) = line.split_once(char::is_whitespace)?;
            if id.starts_with("emulator-") {
                return None;
            }
            let rest = rest.trim();
            let state = match rest.split_whitespace().next()? {
                "device" => AdbState::Device,
                "unauthorized" => AdbState::Unauthorized,
                _ if rest.starts_with("no permissions") => AdbState::NoPermission,
                _ => AdbState::Other,
            };
            Some(AdbDevice { id: id.to_owned(), state })
        })
        .collect()
}

/// 여섯 줄(제조사, 모델, One UI, 안드로이드 SDK, 일련번호, 사용자 상태)을 읽는다. 숫자 값이 없으면 0.
pub fn parse_props(output: &str) -> Option<Props> {
    let mut lines = output.lines().map(str::trim);
    let number = |s: Option<&str>| s.and_then(|s| s.parse().ok()).unwrap_or(0);
    Some(Props {
        manufacturer: lines.next().filter(|s| !s.is_empty())?.to_lowercase(),
        model: lines.next()?.to_owned(),
        one_ui: number(lines.next()),
        sdk: number(lines.next()),
        serial: lines.next().unwrap_or_default().to_owned(),
        locked: lines.next() == Some("RUNNING_LOCKED"),
    })
}

/// 90000 -> "9.0", 80500 -> "8.5"
pub fn one_ui_name(v: u32) -> String {
    format!("{}.{}", v / 10000, v / 100 % 100)
}

/// 안드로이드 버전 이름
pub fn android_name(sdk: u32) -> u32 {
    match sdk {
        33.. => sdk - 20,
        31 | 32 => 12,
        _ => sdk.saturating_sub(19),
    }
}

/// 바로 쓸 수 있는 폰들. USB로 연결된 폰이 앞이고, USB와 무선으로 함께 연결된 폰은 USB만 남긴다.
/// 같은 모델이 여럿이면 모델 이름에 일련번호 끝 네 자리를 붙인다.
pub fn ready(usb: &[UsbPhone], adb: &[AdbDevice], props: &HashMap<String, Props>) -> Vec<Target> {
    let on_usb = |id: &str| usb.iter().any(|p| p.serial.eq_ignore_ascii_case(id));
    let mut targets: Vec<Target> = vec![];
    for d in adb.iter().filter(|d| d.state == AdbState::Device) {
        if let Some(p) = props.get(&d.id).filter(|p| p.sdk >= MIN_SDK && !p.locked) {
            targets.push(Target {
                id: d.id.clone(),
                serial: p.serial.clone(),
                model: p.model.clone(),
                one_ui: p.one_ui,
                sdk: p.sdk,
                dex: p.manufacturer == "samsung" && p.one_ui >= DEX_ONE_UI,
                wireless: !on_usb(&d.id),
            });
        }
    }
    targets.sort_by_key(|t| t.wireless);
    let mut seen = vec![];
    targets.retain(|t| !seen.contains(&t.serial) && { seen.push(t.serial.clone()); true });
    let models: Vec<String> = targets.iter().map(|t| t.model.clone()).collect();
    for t in &mut targets {
        if models.iter().filter(|m| **m == t.model).count() > 1 {
            t.model = format!("{} #{}", t.model, &t.serial[t.serial.len().saturating_sub(4)..]);
        }
    }
    targets
}

/// 바로 쓸 수 있는 폰을 가장 먼저 고르고(USB 우선), 없으면 연결된 폰의 문제를 알려준다.
pub fn evaluate(usb: &[UsbPhone], adb: &[AdbDevice], props: &HashMap<String, Props>) -> Status {
    if let Some(target) = ready(usb, adb, props).into_iter().next() {
        return Status::Ready(target);
    }
    let online = adb.iter().filter(|d| d.state == AdbState::Device);
    if let Some(p) = online.filter_map(|d| props.get(&d.id)).next() {
        return props_problem(p);
    }
    usb.first().map_or(Status::NoPhone, |phone| usb_problem(phone, adb))
}

/// 쓸 수 있는 폰이 이미 있을 때, USB로 새로 꽂았지만 아직 쓸 수 없는 폰의 문제
pub fn new_phone_problem(usb: &[UsbPhone], adb: &[AdbDevice], props: &HashMap<String, Props>) -> Option<Status> {
    let ready = ready(usb, adb, props);
    if ready.is_empty() {
        return None;
    }
    let phone = usb.iter().find(|p| !ready.iter().any(|t| t.serial.eq_ignore_ascii_case(&p.serial)))?;
    let known = props.iter().find(|(id, _)| id.eq_ignore_ascii_case(&phone.serial));
    // 연결 중인 상태는 잠깐이므로 알리지 않는다.
    Some(known.map_or_else(|| usb_problem(phone, adb), |(_, p)| props_problem(p))).filter(|s| *s != Status::Connecting)
}

/// 연결은 됐지만 쓸 수 없는 폰의 문제
fn props_problem(p: &Props) -> Status {
    if p.sdk >= MIN_SDK { Status::Locked } else { Status::Unsupported { model: p.model.clone(), sdk: p.sdk } }
}

/// USB로 꽂았지만 adb로 연결되지 않은 폰의 문제
fn usb_problem(phone: &UsbPhone, adb: &[AdbDevice]) -> Status {
    if !phone.has_adb {
        return Status::DebuggingOff;
    }
    if !phone.accessible {
        return Status::NoPermission;
    }
    match adb.iter().find(|d| d.id.eq_ignore_ascii_case(&phone.serial)).map(|d| &d.state) {
        Some(AdbState::Unauthorized) => Status::Unauthorized,
        Some(AdbState::NoPermission) => Status::NoPermission,
        _ => Status::Connecting,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn usb(has_adb: bool, accessible: bool) -> Vec<UsbPhone> {
        vec![UsbPhone { serial: "R3".into(), has_adb, accessible }]
    }
    fn adb(id: &str, state: AdbState) -> AdbDevice {
        AdbDevice { id: id.into(), state }
    }
    fn props(id: &str, one_ui: u32) -> HashMap<String, Props> {
        let p = Props { manufacturer: "samsung".into(), model: "SM-F766N".into(), one_ui, sdk: 37, serial: "R3".into(), locked: false };
        HashMap::from([(id.to_owned(), p)])
    }

    #[test]
    fn parses_device_list_and_skips_emulators() {
        let out = "* daemon started successfully\nList of devices attached\n\
            R3CX00TESTK            device usb:3-10 product:b7sksx\n\
            192.168.45.178:5555\tunauthorized\n\
            emulator-5572          offline transport_id:1\n\
            R9 no permissions (missing udev rules?); see [http://x]\n\n";
        assert_eq!(
            parse_adb_devices(out),
            vec![
                adb("R3CX00TESTK", AdbState::Device),
                adb("192.168.45.178:5555", AdbState::Unauthorized),
                adb("R9", AdbState::NoPermission),
            ]
        );
    }

    #[test]
    fn ssd_is_not_a_phone() {
        assert!(!is_phone("04e8", &[(0x08, 0x06, 0x50)]));
        assert!(is_phone("04e8", &[(0x06, 1, 1), (0x02, 2, 1)]));
        assert!(is_phone("2717", &[(0xff, 0xff, 0)]));
        assert!(!is_phone("04a9", &[(0x06, 1, 1)])); // 캐논 카메라
        assert!(is_phone("1234", &[ADB_INTERFACE]));
    }

    #[test]
    fn walks_through_setup_problems() {
        let none = HashMap::new();
        assert_eq!(evaluate(&[], &[], &none), Status::NoPhone);
        assert_eq!(evaluate(&usb(false, true), &[], &none), Status::DebuggingOff);
        assert_eq!(evaluate(&usb(true, false), &[], &none), Status::NoPermission);
        let un = [adb("R3", AdbState::Unauthorized)];
        assert_eq!(evaluate(&usb(true, true), &un, &none), Status::Unauthorized);
        assert_eq!(evaluate(&usb(true, true), &[], &none), Status::Connecting);
        // 연결은 됐지만 아직 정보를 못 읽은 순간
        let dev = [adb("R3", AdbState::Device)];
        assert_eq!(evaluate(&usb(true, true), &dev, &none), Status::Connecting);
    }

    #[test]
    fn decides_what_each_phone_can_do() {
        let dev = [adb("R3", AdbState::Device)];
        let check = |manufacturer: &str, one_ui, sdk| {
            let p = Props { manufacturer: manufacturer.into(), model: "M".into(), one_ui, sdk, serial: "R3".into(), locked: false };
            evaluate(&usb(true, true), &dev, &HashMap::from([("R3".to_owned(), p)]))
        };
        assert!(matches!(check("samsung", 80000, 36), Status::Ready(Target { dex: true, wireless: false, .. })));
        assert!(matches!(check("samsung", 70000, 35), Status::Ready(Target { dex: false, .. })));
        assert!(matches!(check("google", 0, 36), Status::Ready(Target { dex: false, .. })));
        assert!(matches!(check("lge", 0, 28), Status::Unsupported { sdk: 28, .. }));
    }

    #[test]
    fn prefers_usb_but_wireless_beats_usb_problems() {
        let ip = "10.0.0.2:5555";
        let mut p = props("R3", 90000);
        p.extend(props(ip, 90000));
        let both = [adb(ip, AdbState::Device), adb("R3", AdbState::Device)];
        let Status::Ready(t) = evaluate(&usb(true, true), &both, &p) else { panic!() };
        assert_eq!(t.id, "R3");
        let Status::Ready(t) = evaluate(&usb(false, true), &both[..1], &p) else { panic!() };
        assert!(t.wireless);
    }

    #[test]
    fn lists_each_ready_phone_once() {
        let mut p = props("R3", 90000);
        p.extend(props("10.0.0.2:5555", 90000));
        p.extend(props("10.0.0.3:5555", 80000));
        p.get_mut("10.0.0.3:5555").unwrap().serial = "R9".into();
        let all = [adb("10.0.0.3:5555", AdbState::Device), adb("10.0.0.2:5555", AdbState::Device), adb("R3", AdbState::Device)];
        let ids: Vec<String> = ready(&usb(true, true), &all, &p).into_iter().map(|t| t.id).collect();
        assert_eq!(ids, ["R3", "10.0.0.3:5555"]);
        // 같은 모델은 일련번호로 구별한다.
        let models = |p: &HashMap<String, Props>| -> Vec<String> { ready(&[], &all, p).into_iter().map(|t| t.model).collect() };
        assert_eq!(models(&p), ["SM-F766N #R9", "SM-F766N #R3"]);
        p.get_mut("10.0.0.3:5555").unwrap().model = "SM-F721N".into();
        assert_eq!(models(&p), ["SM-F721N", "SM-F766N"]);
        p.get_mut("10.0.0.3:5555").unwrap().locked = true;
        assert_eq!(ready(&usb(true, true), &all, &p).len(), 1);
    }

    #[test]
    fn tells_what_a_newly_plugged_phone_needs() {
        let ip = "10.0.0.3:5555";
        let mut p = props(ip, 90000);
        let online = adb(ip, AdbState::Device);
        // 무선으로 쓰는 폰을 충전하려고 꽂은 것은 새 폰이 아니다.
        assert_eq!(new_phone_problem(&usb(false, true), &[online.clone()], &p), None);
        p.get_mut(ip).unwrap().serial = "R9".into();
        assert_eq!(new_phone_problem(&[], &[online.clone()], &p), None);
        assert_eq!(new_phone_problem(&usb(false, true), &[online.clone()], &p), Some(Status::DebuggingOff));
        let list = [online.clone(), adb("R3", AdbState::Unauthorized)];
        assert_eq!(new_phone_problem(&usb(true, true), &list, &p), Some(Status::Unauthorized));
        let list = [online, adb("R3", AdbState::Device)];
        assert_eq!(new_phone_problem(&usb(true, true), &list, &p), None);
        p.extend(props("R3", 90000));
        assert_eq!(new_phone_problem(&usb(true, true), &list, &p), None);
        p.get_mut("R3").unwrap().locked = true;
        assert_eq!(new_phone_problem(&usb(true, true), &list, &p), Some(Status::Locked));
        // 쓸 수 있는 폰이 없을 때는 전체 화면 안내가 대신 나온다.
        assert_eq!(new_phone_problem(&usb(false, true), &[], &HashMap::new()), None);
    }

    #[test]
    fn reads_props() {
        let locked = parse_props("samsung\nSM-F766N\n90000\n37\nR3\nRUNNING_LOCKED\n").unwrap();
        assert_eq!(evaluate(&[], &[adb("ip", AdbState::Device)], &HashMap::from([("ip".into(), locked)])), Status::Locked);
        let p = parse_props("samsung\nSM-F766N\n90000\n37\nR3\nRUNNING_UNLOCKED\n").unwrap();
        assert!(!p.locked);
        assert_eq!((p.model.as_str(), p.one_ui, p.sdk, p.serial.as_str()), ("SM-F766N", 90000, 37, "R3"));
        assert_eq!(parse_props("Google\nPixel\n\n").unwrap().one_ui, 0);
        assert_eq!(parse_props(""), None);
        assert_eq!(one_ui_name(80500), "8.5");
        assert_eq!([28, 29, 30, 32, 33, 37].map(android_name), [9, 10, 11, 12, 13, 17]);
    }
}
