//! 폰의 알림 목록
use crate::apps::{App, DUAL_USER};
use std::time::Instant;

/// 폰에서 실행해 알림을 읽는다. 지난번에 읽은 폰의 시각을 `since`에 넣으면 그 뒤로 바뀐 것이 있을 때만 목록이 온다.
pub const SCRIPT: &str = include_str!("notices.sh");

/// 폰에서 팝업으로 뜨는 알림의 중요도
const POPUP: u32 = 4;

#[derive(Clone, Debug, PartialEq)]
pub struct Notice {
    /// 폰이 알림마다 붙이는 이름. 내용이 바뀌어도 같다.
    key: String,
    pub package: String,
    pub user: u32,
    pub title: String,
    pub text: String,
    /// 알림이 온 때와 읽은 때의 차이(초)
    age: u64,
    read: Instant,
    when: u64,
    group: String,
    importance: u32,
    /// 여러 알림을 묶은 제목 줄
    summary: bool,
    /// 진행률이나 재생 중인 음악처럼 계속 떠 있는 알림
    ongoing: bool,
    /// 내용이 바뀌어도 다시 알리지 않는 알림
    alert_once: bool,
    /// 방해 금지 모드가 막은 알림
    muted: bool,
}

/// 읽은 결과: 다음에 쓸 `since`와, 바뀐 것이 있으면 새 목록
pub fn parse(output: &str) -> Option<(String, Option<Vec<Notice>>)> {
    let mut lines = output.lines();
    let since = lines.next()?.to_owned();
    let now: u64 = lines.next()?.trim().parse().ok()?;
    let changed = lines.next().is_some_and(|l| l == "list");
    Some((since, changed.then(|| list(lines, now))))
}

fn list<'a>(lines: impl Iterator<Item = &'a str>, now: u64) -> Vec<Notice> {
    let mut all: Vec<Notice> = vec![];
    let mut big_text = String::new();
    // 여러 줄로 이어지는 내용을 받을 곳
    enum Field {
        None,
        Title,
        Text,
        BigText,
        /// 잠금 화면용으로 내용을 가린 사본이라 읽지 않는다.
        Copy,
    }
    let mut field = Field::None;
    for line in lines.chain(["    NotificationRecord("]) {
        if let Some(record) = line.strip_prefix("    NotificationRecord(") {
            if let Some(notice) = all.last_mut() {
                // 펼쳤을 때 보이는 내용이 더 길고 자세하다.
                if !big_text.is_empty() {
                    notice.text = std::mem::take(&mut big_text);
                }
                for value in [&mut notice.title, &mut notice.text] {
                    *value = value.strip_suffix(')').unwrap_or(value).trim().to_owned();
                }
            }
            all.extend(head(record));
            field = Field::None;
            continue;
        }
        let Some(notice) = all.last_mut() else { continue };
        let (name, value) = line.trim_start().split_once('=').unwrap_or_default();
        // `String (내용)` 꼴이고, 내용이 없으면 `null`이다.
        let content = || value.split_once('(').map_or("", |v| v.1).to_owned();
        match name {
            _ if matches!(field, Field::Copy) && !line.starts_with("      m") => {}
            "android.title" => (field, notice.title) = (Field::Title, content()),
            "android.text" => (field, notice.text) = (Field::Text, content()),
            "android.bigText" => (field, big_text) = (Field::BigText, content()),
            "publicNotification" => field = Field::Copy,
            "groupKey" => (field, notice.group) = (Field::None, value.to_owned()),
            "mIntercept" => (field, notice.muted) = (Field::None, value == "true"),
            "flags" => {
                field = Field::None;
                // 안드로이드 버전에 따라 이름이나 16진수로 나온다.
                let bits = value.strip_prefix("0x").and_then(|v| u32::from_str_radix(v, 16).ok()).unwrap_or(0);
                let has = |name, bit| value.split('|').any(|f| f == name) || bits & bit != 0;
                notice.ongoing |= has("ONGOING_EVENT", 0x2);
                notice.alert_once |= has("ONLY_ALERT_ONCE", 0x8);
                notice.summary |= has("GROUP_SUMMARY", 0x200);
            }
            "when" | "mCreationTimeMs" => {
                field = Field::None;
                let digits = value.split(|c: char| !c.is_ascii_digit()).next().unwrap_or_default();
                if notice.when == 0 {
                    notice.when = digits.parse().unwrap_or(0);
                    notice.age = now.saturating_sub(notice.when / 1000);
                }
            }
            _ => {
                let value = match field {
                    Field::Title => &mut notice.title,
                    Field::Text => &mut notice.text,
                    Field::BigText => &mut big_text,
                    Field::None | Field::Copy => continue,
                };
                value.push('\n');
                value.push_str(line);
            }
        }
    }
    all.sort_by_key(|n| std::cmp::Reverse(n.when));
    all
}

/// `0x1: pkg=패키지 user=UserHandle{0} id=1 tag=null importance=3 key=...: Notification(...`
fn head(record: &str) -> Option<Notice> {
    let after = |name: &str| record.split_once(name).map(|r| r.1);
    let word = |name: &str| after(name)?.split([' ', '}']).next();
    let package = word("pkg=")?;
    // 앱을 열 때 폰의 명령에 들어가므로 패키지 이름에 쓸 수 있는 글자만 받는다.
    if !package.chars().all(|c| c.is_ascii_alphanumeric() || "._".contains(c)) {
        return None;
    }
    Some(Notice {
        key: after(" key=")?.split(": Notification(").next()?.to_owned(),
        package: package.into(),
        user: word("user=UserHandle{")?.parse().ok()?,
        importance: word(" importance=")?.parse().ok()?,
        title: String::new(),
        text: String::new(),
        age: 0,
        read: Instant::now(),
        when: 0,
        group: String::new(),
        summary: false,
        ongoing: false,
        alert_once: false,
        muted: false,
    })
}

/// 목록에 보여줄 알림. 폰이 숨기는 것과 내용이 없는 것, 묶음의 제목 줄은 뺀다.
pub fn visible(all: &[Notice]) -> impl Iterator<Item = &Notice> {
    let grouped = |s: &Notice| all.iter().any(|n| !n.summary && n.group == s.group);
    all.iter().filter(move |n| n.importance > 1 && !(n.title.is_empty() && n.text.is_empty()) && !(n.summary && grouped(n)))
}

/// 지난번 목록 이후 폰에서 팝업으로 떴을 알림
pub fn new_popups<'a>(old: &'a [Notice], all: &'a [Notice]) -> impl Iterator<Item = &'a Notice> {
    visible(all).filter(|n| {
        n.importance >= POPUP
            && !n.summary
            && !n.muted
            && match old.iter().find(|o| o.key == n.key) {
                None => true,
                Some(o) => !n.ongoing && !n.alert_once && (o.when, &o.title, &o.text) != (n.when, &n.title, &n.text),
            }
    })
}

impl Notice {
    /// 앱 목록에 있으면 그 앱
    pub fn app<'a>(&self, apps: &'a [App]) -> Option<&'a App> {
        apps.iter().find(|a| a.package == self.package && a.user == self.user)
    }

    pub fn app_name(&self, apps: &[App]) -> String {
        match self.app(apps) {
            Some(app) => app.name.clone(),
            None if self.package.contains("cellbroadcast") => "긴급 재난 문자".into(),
            None if ["android", "com.android.systemui"].contains(&self.package.as_str()) => "시스템".into(),
            None if self.user == DUAL_USER => format!("{} (듀얼)", self.package),
            None => self.package.clone(),
        }
    }

    pub fn time(&self) -> String {
        match (self.age + self.read.elapsed().as_secs()) / 60 {
            0 => "방금".into(),
            m @ 1..60 => format!("{m}분 전"),
            m @ 60..1440 => format!("{}시간 전", m / 60),
            m => format!("{}일 전", m / 1440),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DUMP: &str = r#"12-29 21:13:09.000
1000000
list
    NotificationRecord(0x01: pkg=com.kakao.talk user=UserHandle{95} id=1 tag=null importance=4 key=95|com.kakao.talk|1|null|9510389: Notification(channel=new_message_v2 flags=AUTO_CANCEL vis=PRIVATE))
      flags=AUTO_CANCEL
      groupKey=95|com.kakao.talk|g:chat
            when=999880000/999880000
                android.title=String (홍길동 (회사))
                android.text=SpannableString (첫 줄
둘째 줄 a=b
 끝 (웃음))
      publicNotification=
            when=5
                android.title=String (카카오톡)
                android.text=String (새 메시지)
      mIntercept=false
      mCreationTimeMs=999880001(2026-12-29 21:10:03.848+0900)
    NotificationRecord(0x02: pkg=com.kakao.talk user=UserHandle{95} id=2 tag=null importance=2 key=95|com.kakao.talk|2|null|9510389: Notification(channel=quiet))
      flags=GROUP_SUMMARY
      groupKey=95|com.kakao.talk|g:chat
            when=999880000/999880000
                android.title=String (묶음)
                android.text=null
    NotificationRecord(0x03: pkg=com.google.android.cellbroadcastreceiver user=UserHandle{0} id=3 tag=null importance=4 key=0|cb|3|null|1: Notification(channel=x))
      flags=0x18
      groupKey=0|cb
            when=0/0
                android.title=String (안전 안내 문자)
                android.text=String (짧은 내용)
                android.bigText=String (전체 내용)
      publicNotification=
      mIntercept=false
      mCreationTimeMs=992800000(2026-12-29 19:12:00.000+0900)
    NotificationRecord(0x04: pkg=a;reboot user=UserHandle{0} id=3 tag=null importance=4 key=k: Notification(x))
"#;

    #[test]
    fn reads_notices() {
        let (since, all) = parse(DUMP).unwrap();
        assert_eq!(since, "12-29 21:13:09.000");
        let all = all.unwrap();
        let shown: Vec<_> = visible(&all).collect();
        assert_eq!(shown.len(), 2);
        let (talk, alert) = (shown[0], shown[1]);
        assert_eq!((talk.title.as_str(), talk.text.as_str()), ("홍길동 (회사)", "첫 줄\n둘째 줄 a=b\n 끝 (웃음)"));
        assert_eq!((talk.package.as_str(), talk.user, talk.time().as_str()), ("com.kakao.talk", 95, "2분 전"));
        assert_eq!((alert.text.as_str(), alert.time().as_str(), alert.app_name(&[]).as_str()), ("전체 내용", "2시간 전", "긴급 재난 문자"));
        assert!(alert.alert_once && !alert.ongoing);

        assert_eq!(parse("12-29 21:13:09.000\n1000000\n"), Some(("12-29 21:13:09.000".into(), None)));
        assert_eq!(parse(""), None);
    }

    #[test]
    fn pops_up_only_new_messages() {
        let old = parse(DUMP).unwrap().1.unwrap();
        assert_eq!(new_popups(&old, &old).count(), 0);
        assert_eq!(new_popups(&[], &old).count(), 2);
        let changed = |from: &str, to: &str| new_popups(&old, &parse(&DUMP.replace(from, to)).unwrap().1.unwrap()).count();
        assert_eq!(changed("첫 줄", "새 줄"), 1);
        // 다시 알리지 않는 알림, 방해 금지 중인 알림
        assert_eq!(changed("전체 내용", "바뀐 내용"), 0);
        assert_eq!(new_popups(&[], &parse(&DUMP.replace("mIntercept=false", "mIntercept=true")).unwrap().1.unwrap()).count(), 0);
    }
}
