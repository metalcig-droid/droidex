#![cfg_attr(windows, windows_subsystem = "windows")]
mod apps;
#[cfg(unix)]
mod deps;
mod device;
mod dex;
mod guide;
mod layout;
mod mdns;
mod notices;
mod pair;
#[cfg_attr(unix, path = "linux.rs")]
#[cfg_attr(windows, path = "windows.rs")]
mod platform;
mod screen;
mod ui;

use eframe::egui::{IconData, ViewportBuilder};
use std::collections::HashMap;

fn main() {
    // 뒤에 남는 adb와 폰 창이 압축을 푼 폴더를 붙잡아 지우지 못하게 되는 것을 막는다.
    let _ = std::env::set_current_dir(std::env::temp_dir());
    if std::env::args().nth(1).as_deref() == Some("--check") {
        #[cfg(windows)]
        platform::attach_console();
        check();
        return;
    }
    // 그래픽 드라이버가 앱을 강제로 끝낼 수 있어, 창은 자식 프로세스에서 띄우고 지켜본다.
    #[cfg(windows)]
    if std::env::args().nth(1).as_deref() != Some(platform::WINDOW_ARG) {
        std::process::exit(platform::launch());
    }
    if let Err(error) = run() {
        platform::show_error(&error);
        std::process::exit(1);
    }
}

fn run() -> Result<(), String> {
    platform::ensure()?;
    let tools = dex::Tools::extract().map_err(|e| format!("내장 파일을 준비하지 못했습니다: {e}"))?;
    // 리눅스는 앱 메뉴에 등록된 아이콘을 쓴다.
    #[cfg(unix)]
    let icon = IconData::default();
    #[cfg(windows)]
    let icon: IconData = eframe::icon_data::from_png_bytes(include_bytes!("../assets/icon.png")).unwrap();
    let options = eframe::NativeOptions {
        viewport: ViewportBuilder::default()
            .with_app_id("droidex")
            .with_icon(icon)
            .with_inner_size([760.0, 640.0])
            .with_min_inner_size([360.0, 480.0]),
        ..Default::default()
    };
    eframe::run_native("DroiDex", options, Box::new(|cc| Ok(Box::new(ui::App::new(cc, tools)))))
        .map_err(|e| {
            // 부모가 다른 방식으로 다시 시도한다.
            #[cfg(windows)]
            {
                eprintln!("{e}");
                std::process::exit(platform::SCREEN_FAILED)
            }
            #[cfg(unix)]
            format!("화면을 열지 못했습니다: {e}")
        })
}

/// 문제를 신고받을 때 쓰는 터미널 진단
fn check() {
    let missing = platform::missing_names();
    println!("없는 라이브러리: {}", if missing.is_empty() { "없음".into() } else { missing.join(", ") });
    match dex::Tools::extract() {
        Ok(tools) => {
            let (status, phones, _) = tools.status(&mut HashMap::new());
            println!("폰 상태: {status:?}");
            for phone in phones {
                println!("{}: DeX 실행 중 {}", phone.model, if tools.running(&phone).is_some() { "예" } else { "아니요" });
            }
        }
        Err(e) => println!("내장 파일 준비 실패: {e}"),
    }
}
