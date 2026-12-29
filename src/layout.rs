//! DeX 안에 열린 창을 나눠 배치하는 방식
use crate::screen::Size;

/// 화면을 가로세로 12칸으로 나눈 위치: x, y, 너비, 높이
pub type Cell = (u32, u32, u32, u32);

/// 최근에 쓴 창부터 앞 칸에 놓인다.
pub const LAYOUTS: [(&str, &[Cell]); 7] = [
    ("좌우 2분할", &[(0, 0, 6, 12), (6, 0, 6, 12)]),
    ("왼쪽 넓게 2분할", &[(0, 0, 8, 12), (8, 0, 4, 12)]),
    ("세로 3분할", &[(0, 0, 4, 12), (4, 0, 4, 12), (8, 0, 4, 12)]),
    ("왼쪽 크게 + 오른쪽 2개", &[(0, 0, 6, 12), (6, 0, 6, 6), (6, 6, 6, 6)]),
    ("바둑판 4분할", &[(0, 0, 6, 6), (6, 0, 6, 6), (0, 6, 6, 6), (6, 6, 6, 6)]),
    ("세로 4분할", &[(0, 0, 3, 12), (3, 0, 3, 12), (6, 0, 3, 12), (9, 0, 3, 12)]),
    ("왼쪽 크게 + 오른쪽 4개", &[(0, 0, 6, 12), (6, 0, 3, 6), (9, 0, 3, 6), (6, 6, 3, 6), (9, 6, 3, 6)]),
];

/// 아래쪽 작업 표시줄 높이. 배율(screen::DPI)이 고정이라 항상 같다.
const TASKBAR: u32 = 56;

/// DeX에 열린 앱 창
#[derive(Debug, PartialEq)]
pub struct Window<'a> {
    pub task: &'a str,
    /// 전체 화면으로 떠 있으면 그 앱의 사용자 번호와 패키지. 창이면 None.
    pub fullscreen: Option<(&'a str, &'a str)>,
}

pub const FULLSCREEN: u32 = 1;
pub const FREEFORM: u32 = 5;

/// 앱을 전체 화면이나 창으로 여는 폰 명령. 실행 중인 앱은 종료되지 않고 창으로 바뀌지만, 전체 화면으로는 바뀌지 않는다.
pub fn set_mode(display: &str, mode: u32, user: &str, package: &str) -> String {
    format!(
        "am start --user {user} --display {display} --windowingMode {mode} -a android.intent.action.MAIN -c android.intent.category.LAUNCHER \
         -n $(cmd package resolve-activity --brief --user {user} -c android.intent.category.LAUNCHER {package} | tail -n 1)"
    )
}

/// 창들을 배치하는 폰 명령
pub fn commands(windows: &[Window], cells: &[Cell], display: &str, (w, h): Size) -> String {
    let h = h - TASKBAR;
    let used = || windows.iter().zip(cells);
    // 창으로 바꾼 앱은 맨 앞으로 나오므로, 뒤에 있는 앱부터 바꿔 순서를 유지한다.
    let to_window = used().collect::<Vec<_>>().into_iter().rev().filter_map(|(window, _)| window.fullscreen).map(|(user, package)| {
        set_mode(display, FREEFORM, user, package)
    });
    let resize = used().map(|(window, &(x, y, cw, ch))| {
        let (left, top, right, bottom) = (w * x / 12, h * y / 12, w * (x + cw) / 12, h * (y + ch) / 12);
        format!("am task resize {} {left} {top} {right} {bottom}", window.task)
    });
    to_window.chain(resize).collect::<Vec<_>>().join("; ")
}

/// `dumpsys activity activities`에서 해당 화면에 보이는 앱 창을 최근에 쓴 순서로 찾는다.
/// 안드로이드 17은 창을 `Desk`에 모아 두고(최소화한 창은 `MinimizedDesk`), 16은 화면 바로 아래에 둔다.
pub fn windows<'a>(dump: &'a str, display: &str) -> Vec<Window<'a>> {
    let header = format!("Display #{display} ");
    let task = |line: &'a str| line.split_once('#').and_then(|(_, rest)| rest.split(' ').next());
    let (mut has_desk, mut in_desk, mut in_app) = (false, false, false);
    let (mut desk, mut apps) = (vec![], vec![]);
    for line in dump.lines().skip_while(|l| !l.starts_with(&header)).skip(1).take_while(|l| !l.starts_with("Display #")) {
        if line.starts_with("  * Task{") {
            in_desk = line.contains(" name=Desk ") && line.contains(" visible=true ");
            has_desk |= in_desk;
            in_app = line.contains(" type=standard ");
            if in_app {
                // 패키지는 아래의 Hist 줄에서 채운다.
                let fullscreen = (!line.contains(" mode=freeform ")).then_some(("", ""));
                apps.extend(task(line).map(|task| Window { task, fullscreen }));
            }
        } else if in_desk && line.starts_with("    * Task{") {
            desk.extend(task(line).map(|task| Window { task, fullscreen: None }));
        } else if in_app
            && line.trim_start().starts_with("* Hist ")
            && let Some(Window { fullscreen: Some(app), .. }) = apps.last_mut()
            && let Some((user, rest)) = line.split_once(" u").and_then(|(_, rest)| rest.split_once(' '))
            && let Some((package, _)) = rest.split_once('/')
        {
            // 마지막(#0) 줄이 그 작업을 시작한 앱이다.
            *app = (user, package);
        }
    }
    if has_desk { desk } else { apps }
}

/// `dumpsys activity activities`에서 해당 화면에 있는 앱의 작업 번호를 찾는다.
pub fn task_of<'a>(dump: &'a str, display: &str, user: u32, package: &str) -> Option<&'a str> {
    let header = format!("Display #{display} ");
    let app = format!(" u{user} {package}/");
    dump.lines()
        .skip_while(|l| !l.starts_with(&header))
        .skip(1)
        .take_while(|l| !l.starts_with("Display #"))
        .find(|l| l.trim_start().starts_with("* Hist ") && l.contains(&app))
        .and_then(|l| Some(l.rsplit_once(" t")?.1.trim_end_matches('}')))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_app_sent_to_cover_screen() {
        let dump = "Display #1 (activities from top to bottom):\n\
            \x20 * Task{4392277 #7791 type=standard A=9510389:com.kakao.talk U=95 visible=true mode=fullscreen sz=1}\n\
            \x20   * Hist  #0: ActivityRecord{81181596 u95 com.kakao.talk/.activity.MainActivity t7791}\n\
            Display #0 (activities from top to bottom):\n\
            \x20   * Hist  #0: ActivityRecord{99894483 u0 com.kakao.talk/.activity.MainActivity t7752}\n";
        assert_eq!(task_of(dump, "1", 95, "com.kakao.talk"), Some("7791"));
        assert_eq!(task_of(dump, "1", 0, "com.kakao.talk"), None);
    }

    #[test]
    fn finds_open_windows_on_dex_display() {
        let dump = "Display #7 (activities from top to bottom):\n\
            \x20 * Task{aa #10 name=Desk type=undefined U=0 visible=true visibleRequested=true mode=freeform sz=1}\n\
            \x20   * Task{bb #11 type=standard A=1:other U=0 rootTaskId=10 visible=true mode=freeform}\n\
            Display #79 (activities from top to bottom):\n\
            \x20 * Task{eaa4106 #7516 name=Desk type=undefined U=0 visible=true visibleRequested=true mode=freeform sz=2}\n\
            \x20   * Task{6f8b281 #7520 type=standard A=10344:com.sec.android.app.clockpackage U=0 rootTaskId=7516 visible=true}\n\
            \x20     mBounds=Rect(0, 0 - 2076, 1402)\n\
            \x20   * Task{e9e56c9 #6756 type=standard A=1000:com.android.settings.root U=0 rootTaskId=7516 visible=false}\n\
            \x20 * Task{3f729f3 #7514 type=home U=0 visible=true visibleRequested=true mode=fullscreen sz=1}\n\
            \x20   * Task{33a44ae #7515 type=home I=com.sec.android.app.launcher U=0 rootTaskId=7514 visible=true}\n\
            \x20 * Task{ef1b3c7 #7517 name=MinimizedDesk_7516 type=undefined U=0 visible=false mode=freeform sz=1}\n\
            \x20   * Task{ab #7518 type=standard A=1:minimized U=0 rootTaskId=7517 visible=false}\n";
        assert_eq!(windows(dump, "79").iter().map(|w| w.task).collect::<Vec<_>>(), ["7520", "6756"]);
        assert!(windows(dump, "9").is_empty());
    }

    #[test]
    fn turns_fullscreen_apps_into_windows_on_android_16() {
        let dump = "Display #14 (activities from top to bottom):\n\
            \x20 * Task{9bba796 #59 type=standard A=10236:com.samsung.android.calendar U=0 visible=true mode=freeform sz=1}\n\
            \x20   * Hist  #0: ActivityRecord{1 u0 com.samsung.android.calendar/.MainActivity t59}\n\
            \x20 * Task{ca60477 #43 type=standard A=1000:com.android.settings.root U=0 visible=true mode=fullscreen sz=2}\n\
            \x20   * Hist  #1: ActivityRecord{2 u0 com.android.settings.intelligence/.search.SearchActivity t43}\n\
            \x20   * Hist  #0: ActivityRecord{3 u0 com.android.settings/.homepage.SettingsHomepageActivity t43}\n\
            \x20 * Task{82809ce #55 type=home U=0 visible=true mode=fullscreen sz=1}\n\
            \x20     * Hist  #0: ActivityRecord{4 u0 com.sec.android.app.launcher/.SecondaryLauncher t56}\n";
        let open = windows(dump, "14");
        assert_eq!(
            open,
            [Window { task: "59", fullscreen: None }, Window { task: "43", fullscreen: Some(("0", "com.android.settings")) }]
        );
        let script = commands(&open, LAYOUTS[0].1, "14", (1920, 1080));
        assert!(script.starts_with("am start --user 0 --display 14 --windowingMode 5 "));
        assert!(script.contains(" com.android.settings | tail"));
        assert!(script.ends_with("; am task resize 59 0 0 960 1024; am task resize 43 960 0 1920 1024"));
    }

    #[test]
    fn places_windows_above_taskbar() {
        let grid = LAYOUTS[4].1;
        let open = ["1", "2", "3"].map(|task| Window { task, fullscreen: None });
        assert_eq!(
            commands(&open, grid, "9", (3840, 2160)),
            "am task resize 1 0 0 1920 1052; am task resize 2 1920 0 3840 1052; am task resize 3 0 1052 1920 2104"
        );
    }

    #[test]
    fn layouts_fill_the_screen() {
        for (name, cells) in LAYOUTS {
            assert_eq!(cells.iter().map(|c| c.2 * c.3).sum::<u32>(), 144, "{name}");
        }
    }
}
