//! DeX 화면 해상도: 모니터에 맞춘 자동값과 직접 고를 수 있는 목록
pub type Size = (u32, u32);

pub const FHD: Size = (1920, 1080);
pub const PRESETS: [(Size, &str); 6] = [
    (FHD, "FHD"),
    ((2560, 1080), "울트라와이드 FHD"),
    ((2560, 1440), "QHD"),
    ((3440, 1440), "울트라와이드 QHD"),
    ((3840, 2160), "4K, 모두 작게 표시"),
    ((5120, 1440), "슈퍼 울트라와이드"),
];
/// DeX의 앱 서랍과 작업 표시줄은 배율과 상관없이 고정된 픽셀 크기로 그려진다.
/// 그래서 배율은 서랍 칸에 앱 이름이 들어가는 값 하나로 고정하고, 해상도로만 크기를 조절한다.
const DPI: u32 = 200;
/// 자동일 때 짧은 변의 범위. 이보다 크면 서랍이 너무 작아지고, 작으면 서랍이 화면에 다 들어가지 않는다.
const AUTO_SHORT: (u32, u32) = (1080, 1440);
const AUTO_MAX_LONG: u32 = 5120;

/// 모니터와 같은 비율로 맞춘 해상도. 창은 모니터 크기로 확대된다. 모니터를 알 수 없으면 FHD.
pub fn auto(monitor: Option<Size>) -> Size {
    let Some((w, h)) = monitor.filter(|m| m.0 >= 640 && m.1 >= 480) else {
        return FHD;
    };
    let (short, long) = (w.min(h), w.max(h));
    let scale = short.clamp(AUTO_SHORT.0, AUTO_SHORT.1) as f32 / short as f32;
    let scale = scale.min(AUTO_MAX_LONG as f32 / long as f32);
    // 영상 인코더는 홀수 크기를 다루지 못한다.
    let fit = |v: u32| (v as f32 * scale).round() as u32 / 2 * 2;
    (fit(w), fit(h))
}

/// 전체 화면용: 모니터의 실제 해상도 그대로. 서랍이 다 들어가지 않는 작은 모니터는 자동값을 쓴다.
pub fn full(monitor: Option<Size>) -> Size {
    match monitor {
        Some((w, h)) if w.min(h) >= AUTO_SHORT.0 => (w / 2 * 2, h / 2 * 2),
        _ => auto(monitor),
    }
}

/// 해상도에 맞는 scrcpy 옵션
pub fn scrcpy_args((w, h): Size) -> Vec<String> {
    let mut args = vec![format!("--new-display={w}x{h}/{DPI}")];
    let pixels = w * h;
    if pixels > 1920 * 1200 {
        let mbps = if pixels > 3440 * 1440 { 24 } else { 16 };
        args.push(format!("--video-bit-rate={mbps}M"));
        args.push("--max-fps=60".into());
    }
    args
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auto_follows_monitor() {
        assert_eq!(auto(None), FHD);
        assert_eq!(auto(Some(FHD)), FHD);
        assert_eq!(auto(Some((2560, 1440))), (2560, 1440));
        assert_eq!(auto(Some((3440, 1440))), (3440, 1440));
        assert_eq!(auto(Some((5120, 1440))), (5120, 1440));
    }

    #[test]
    fn auto_keeps_dex_readable() {
        assert_eq!(auto(Some((3840, 2160))), (2560, 1440));
        assert_eq!(auto(Some((7680, 4320))), (2560, 1440));
        assert_eq!(auto(Some((2880, 1800))), (2304, 1440));
        assert_eq!(auto(Some((1366, 768))), (1920, 1080));
        assert_eq!(auto(Some((2160, 3840))), (1440, 2560));
    }

    #[test]
    fn full_uses_native_resolution() {
        assert_eq!(full(Some((3840, 2160))), (3840, 2160));
        assert_eq!(full(Some(FHD)), FHD);
        assert_eq!(full(Some((1366, 768))), (1920, 1080));
        assert_eq!(full(None), FHD);
    }

    #[test]
    fn raises_bitrate_for_large_screens() {
        assert_eq!(scrcpy_args(FHD), ["--new-display=1920x1080/200"]);
        assert!(scrcpy_args((2560, 1440)).contains(&"--video-bit-rate=16M".into()));
        assert!(scrcpy_args((3840, 2160)).contains(&"--video-bit-rate=24M".into()));
    }
}
