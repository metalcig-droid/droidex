//! 폰에 설치된 앱 목록
#[derive(Clone, Debug, PartialEq)]
pub struct App {
    pub name: String,
    pub package: String,
    /// 앱이 설치된 폰 안의 사용자 번호. 듀얼 앱은 DUAL_USER.
    pub user: u32,
}

/// 삼성 듀얼 앱(듀얼 메신저)이 설치되는 사용자 번호
pub const DUAL_USER: u32 = 95;

/// 듀얼 앱은 scrcpy의 목록에 없으므로, 폰에서 읽은 실행 화면 목록(`패키지/화면`)을 보고 원래 앱 바로 뒤에 넣는다.
pub fn add_dual(apps: &mut Vec<App>, launchers: &str) {
    for package in launchers.lines().filter_map(|l| l.trim().split_once('/')).map(|(package, _)| package) {
        if let Some(i) = apps.iter().position(|a| a.package == package) {
            let dual = App { name: format!("{} (듀얼)", apps[i].name), user: DUAL_USER, ..apps[i].clone() };
            apps.insert(i + 1, dual);
        }
    }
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
        apps.extend(app.map(|(name, package)| App { name: name.into(), package: package.into(), user: 0 }));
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

        let mut apps = parse(out);
        add_dual(&mut apps, "2 activities found:\n  Activity #0:\n    com.kakao.talk/.activity.SplashActivity\n");
        assert_eq!(apps.len(), 5);
        assert_eq!((apps[4].name.as_str(), apps[4].package.as_str(), apps[4].user), ("카카오톡 (듀얼)", "com.kakao.talk", 95));
    }
}
