//! 폰에 설치된 앱 목록
#[derive(Clone, Debug, PartialEq)]
pub struct App {
    pub name: String,
    pub package: String,
}

/// `scrcpy --list-apps` 출력을 이름순 목록으로 바꾼다.
/// ` * 이름   패키지`가 한 줄이지만, 이름이 길면 패키지가 다음 줄로 넘어간다.
pub fn parse(output: &str) -> Vec<App> {
    let mut apps = vec![];
    let mut long_name = None;
    let lines = output.lines().skip_while(|l| !l.contains("List of apps:")).skip(1);
    for line in lines {
        let app = if let Some(name) = long_name.take() {
            Some((name, line.trim()))
        } else if let Some(rest) = line.strip_prefix(" * ").or_else(|| line.strip_prefix(" - ")) {
            // 이름 칸은 30자(UTF-16 기준)이고, 공백 하나 뒤에 패키지가 온다.
            match rest.rsplit_once(' ') {
                Some((name, package)) if name.encode_utf16().count() == 30 => Some((name.trim(), package)),
                _ => {
                    long_name = Some(rest.trim());
                    None
                }
            }
        } else {
            None
        };
        apps.extend(app.map(|(name, package)| App { name: name.into(), package: package.into() }));
    }
    apps.sort_by_cached_key(|a| a.name.to_lowercase());
    apps
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_sorts_apps() {
        let out = "[server] INFO: Device: [samsung] samsung SM-F721N (Android 16)\n[server] List of apps:\n \
            * Galaxy Store                   com.sec.android.app.samsungapps\n \
            - 카카오톡                           com.kakao.talk\n \
            - 게임🎮                           com.example.game\n \
            - A very long application name that wraps\n                                  com.example.long\n";
        let found: Vec<_> = parse(out).into_iter().map(|a| (a.name, a.package)).collect();
        let app = |n: &str, p: &str| (n.to_string(), p.to_string());
        assert_eq!(
            found,
            [
                app("A very long application name that wraps", "com.example.long"),
                app("Galaxy Store", "com.sec.android.app.samsungapps"),
                app("게임🎮", "com.example.game"),
                app("카카오톡", "com.kakao.talk"),
            ]
        );
        assert!(parse("ERROR: x").is_empty());
    }
}
