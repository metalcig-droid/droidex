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
    /// 폰을 켠 뒤 잠금을 한 번도 풀지 않았는지. 그전에는 앱과 DeX를 열 수 없다.
    pub locked: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Target {
    pub id: String,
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

/// 다섯 줄(제조사, 모델, One UI, 안드로이드 SDK, 사용자 상태)을 읽는다. 숫자 값이 없으면 0.
pub fn parse_props(output: &str) -> Option<Props> {
    let mut lines = output.lines().map(str::trim);
    let number = |s: Option<&str>| s.and_then(|s| s.parse().ok()).unwrap_or(0);
    Some(Props {
        manufacturer: lines.next().filter(|s| !s.is_empty())?.to_lowercase(),
        model: lines.next()?.to_owned(),
        one_ui: number(lines.next()),
        sdk: number(lines.next()),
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

/// 바로 쓸 수 있는 폰을 가장 먼저 고르고(USB 우선), 없으면 USB로 꽂힌 폰의 문제를 알려준다.
pub fn evaluate(usb: &[UsbPhone], adb: &[AdbDevice], props: &HashMap<String, Props>) -> Status {
    let on_usb = |id: &str| usb.iter().any(|p| p.serial.eq_ignore_ascii_case(id));
    let mut online: Vec<&AdbDevice> = adb.iter().filter(|d| d.state == AdbState::Device).collect();
    online.sort_by_key(|d| !on_usb(&d.id));

    let mut problem = None;
    for d in online {
        let Some(p) = props.get(&d.id) else {
            continue;
        };
        if p.sdk >= MIN_SDK && p.locked {
            problem.get_or_insert(Status::Locked);
        } else if p.sdk >= MIN_SDK {
            return Status::Ready(Target {
                id: d.id.clone(),
                model: p.model.clone(),
                one_ui: p.one_ui,
                sdk: p.sdk,
                dex: p.manufacturer == "samsung" && p.one_ui >= DEX_ONE_UI,
                wireless: !on_usb(&d.id),
            });
        } else {
            problem.get_or_insert(Status::Unsupported { model: p.model.clone(), sdk: p.sdk });
        }
    }
    if let Some(s) = problem {
        return s;
    }

    let Some(phone) = usb.first() else {
        return Status::NoPhone;
    };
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
        let p = Props { manufacturer: "samsung".into(), model: "SM-F766N".into(), one_ui, sdk: 37, locked: false };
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
            let p = Props { manufacturer: manufacturer.into(), model: "M".into(), one_ui, sdk, locked: false };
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
    fn reads_props() {
        let locked = parse_props("samsung\nSM-F766N\n90000\n37\nRUNNING_LOCKED\n").unwrap();
        assert_eq!(evaluate(&[], &[adb("ip", AdbState::Device)], &HashMap::from([("ip".into(), locked)])), Status::Locked);
        let p = parse_props("samsung\nSM-F766N\n90000\n37\nRUNNING_UNLOCKED\n").unwrap();
        assert!(!p.locked);
        assert_eq!((p.model.as_str(), p.one_ui, p.sdk), ("SM-F766N", 90000, 37));
        assert_eq!(parse_props("Google\nPixel\n\n").unwrap().one_ui, 0);
        assert_eq!(parse_props(""), None);
        assert_eq!(one_ui_name(80500), "8.5");
        assert_eq!([28, 29, 30, 32, 33, 37].map(android_name), [9, 10, 11, 12, 13, 17]);
    }
}
