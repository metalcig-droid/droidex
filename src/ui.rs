use crate::apps::App as PhoneApp;
use crate::device::{Status, Target};
use crate::dex::{self, Tools};
use crate::guide::{self, STEPS, WELCOME};
use crate::pair::Pairing;
use crate::platform::{self, MENU_NAME};
use crate::layout::{Cell, LAYOUTS};
use crate::notices::{self, Notice};
use crate::screen::{self, Size};
use eframe::egui::{
    self, Align, Align2, Button, CentralPanel, Color32, ComboBox, CornerRadius, FontData, FontDefinitions, FontFamily, FontId,
    Frame, Layout, Margin, Panel, RichText, ScrollArea, Sense, Spinner, Stroke, TextEdit, Ui, pos2, vec2,
};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const ACCENT: Color32 = Color32::from_rgb(0x1f, 0x4f, 0xd8);
const GREEN: Color32 = Color32::from_rgb(0x1a, 0x8f, 0x5a);
const RED: Color32 = Color32::from_rgb(0xc9, 0x3a, 0x3a);

#[derive(Default)]
struct Shared {
    status: Option<Status>,
    /// 바로 쓸 수 있는 폰들
    phones: Vec<Target>,
    /// 새로 꽂았지만 아직 쓸 수 없는 폰의 문제
    new_phone: Option<Status>,
    /// 쓰고 있는 폰의 일련번호. 다른 폰을 꽂아도 직접 바꾸기 전에는 그대로 둔다.
    chosen: Option<String>,
    /// DeX가 떠 있는 폰들의 일련번호
    dex_on: Vec<String>,
    /// 쓰고 있는 폰의 DeX가 떠 있는데 폰이 잠겨 있는지
    phone_locked: bool,
    /// 폰의 소리를 PC로 가져오고 있는 앱 창
    sound_window: Option<String>,
    busy: Option<&'static str>,
    message: Option<Message>,
    /// 이 창이 떠 있는 모니터의 해상도
    monitor: Option<Size>,
    /// 직접 고른 해상도. 없으면 자동.
    resolution: Option<Size>,
    fullscreen: bool,
    /// 앱 목록과 그 목록을 읽은 폰
    apps: Option<(String, Vec<PhoneApp>)>,
    /// 폰의 알림 목록과 그 폰의 일련번호
    notices: Option<(String, Vec<Notice>)>,
    /// 알림 화면을 보고 있는지
    show_notices: bool,
    /// 새 알림을 PC 팝업으로 알린다
    notice_popup: bool,
}

struct Message {
    text: String,
    error: bool,
}

pub struct App {
    tools: Arc<Tools>,
    shared: Arc<Mutex<Shared>>,
    welcome: bool,
    auto_start: bool,
    keep_unlocked: bool,
    /// 소리를 PC 대신 폰에서 낸다
    phone_audio: bool,
    installed: bool,
    /// 실행 중에 해상도나 소리 출력을 바꿔 DeX를 다시 시작해야 적용되는 폰들의 일련번호
    needs_restart: Vec<String>,
    /// 앱 목록 화면을 보고 있는지
    show_apps: bool,
    /// 폰이 찍기를 기다리는 QR 코드와, 끝났거나 취소했는지
    pairing: Option<(Arc<Pairing>, Arc<AtomicBool>)>,
    search: String,
}

fn bold() -> FontFamily {
    FontFamily::Name("bold".into())
}

fn setup_style(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::empty();
    let regular = FontData::from_static(include_bytes!("../assets/fonts/Pretendard-Regular.otf"));
    let heavy = FontData::from_static(include_bytes!("../assets/fonts/Pretendard-Bold.otf"));
    fonts.font_data.insert("regular".into(), Arc::new(regular));
    fonts.font_data.insert("bold".into(), Arc::new(heavy));
    let emoji = FontData::from_static(include_bytes!("../assets/fonts/NotoEmoji-Regular.ttf"));
    fonts.font_data.insert("emoji".into(), Arc::new(emoji));
    for family in [FontFamily::Proportional, FontFamily::Monospace] {
        fonts.families.insert(family, vec!["regular".into(), "emoji".into()]);
    }
    fonts.families.insert(bold(), vec!["bold".into(), "emoji".into()]);
    ctx.set_fonts(fonts);
    ctx.all_styles_mut(|s| {
        for font in s.text_styles.values_mut() {
            font.size = font.size.max(15.0);
        }
        s.spacing.item_spacing = vec2(10.0, 10.0);
        s.spacing.button_padding = vec2(16.0, 9.0);
        s.interaction.selectable_labels = false;
        let text = if s.visuals.dark_mode { 205 } else { 50 };
        s.visuals.widgets.noninteractive.fg_stroke.color = Color32::from_gray(text);
        for w in [&mut s.visuals.widgets.inactive, &mut s.visuals.widgets.hovered, &mut s.visuals.widgets.active] {
            w.corner_radius = CornerRadius::same(8);
        }
    });
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, tools: Tools) -> Self {
        setup_style(&cc.egui_ctx);
        let config = dex::load_config();
        let first_time = !config.started_once;
        let app = Self {
            tools: Arc::new(tools),
            shared: Arc::new(Mutex::new(Shared {
                resolution: config.resolution,
                fullscreen: config.fullscreen,
                notice_popup: config.notice_popup,
                ..Default::default()
            })),
            welcome: first_time,
            auto_start: config.auto_start,
            keep_unlocked: config.keep_unlocked,
            phone_audio: config.phone_audio,
            installed: dex::is_installed(),
            needs_restart: vec![],
            show_apps: false,
            pairing: None,
            search: String::new(),
        };
        #[cfg(debug_assertions)]
        let app = Self { welcome: first_time && demo().is_none(), ..app };
        app.watch(cc.egui_ctx.clone(), config.auto_start && !first_time);
        app.watch_notices(cc.egui_ctx.clone());
        app
    }

    /// 폰 상태를 계속 살핀다. `auto_start`면 앱을 열었을 때 한 번 DeX를 바로 시작한다.
    /// 무선으로 폰을 찾는 데 몇 초 걸리므로 그동안은 기다린다.
    fn watch(&self, ctx: egui::Context, mut auto_start: bool) {
        let (tools, shared) = (self.tools.clone(), self.shared.clone());
        std::thread::spawn(move || {
            let mut cache = HashMap::new();
            let opened = Instant::now();
            loop {
                let (mut status, phones, new_phone) = tools.status(&mut cache);
                {
                    let mut s = shared.lock().unwrap();
                    if let Status::Ready(target) = &mut status {
                        let chosen = s.chosen.get_or_insert_with(|| target.serial.clone());
                        if let Some(t) = phones.iter().find(|t| t.serial == *chosen) {
                            *target = t.clone();
                        }
                    }
                }
                let dex_on = running_on(&tools, &phones);
                let phone_locked = match &status {
                    Status::Ready(t) => dex_on.contains(&t.serial) && tools.phone_locked(t),
                    _ => false,
                };
                let sound_window = match &status {
                    Status::Ready(t) => tools.sound_window(t),
                    _ => None,
                };
                let start = match &status {
                    Status::Ready(t) if auto_start && !dex_on.contains(&t.serial) && t.dex => Some(t.clone()),
                    _ => None,
                };
                auto_start &= match status {
                    Status::Ready(_) => false,
                    Status::Locked => true,
                    _ => opened.elapsed() < Duration::from_secs(10),
                };
                {
                    let mut s = shared.lock().unwrap();
                    // 확인하는 동안 폰을 바꿔 골랐으면 다음 차례에 반영한다.
                    if !matches!(&status, Status::Ready(t) if s.chosen.as_ref() != Some(&t.serial) && phones.iter().any(|p| Some(&p.serial) == s.chosen.as_ref())) {
                        s.status = Some(status);
                    }
                    s.phones = phones;
                    s.new_phone = new_phone;
                    s.dex_on = dex_on;
                    s.phone_locked = phone_locked;
                    s.sound_window = sound_window;
                }
                ctx.request_repaint();
                if let Some(target) = start {
                    start_dex(&ctx, &tools, &shared, target);
                }
                std::thread::sleep(Duration::from_millis(1500));
            }
        });
    }

    /// 알림 화면을 보고 있거나 팝업을 켰으면 폰의 알림을 계속 살핀다.
    fn watch_notices(&self, ctx: egui::Context) {
        let (tools, shared) = (self.tools.clone(), self.shared.clone());
        std::thread::spawn(move || {
            // 폰마다 다음에 쓸 `since`, 지난번 목록, 앱 목록
            let mut known: HashMap<String, (String, Vec<Notice>, Vec<PhoneApp>)> = HashMap::new();
            loop {
                std::thread::sleep(Duration::from_secs(1));
                let (phones, chosen, viewing, popup) = {
                    let s = shared.lock().unwrap();
                    (s.phones.clone(), s.chosen.clone(), s.show_notices, s.notice_popup)
                };
                if !viewing && !popup {
                    // 다시 켰을 때 그동안 온 알림이 한꺼번에 뜨지 않게 처음부터 읽는다.
                    known.clear();
                    shared.lock().unwrap().notices = None;
                }
                for phone in phones {
                    let shown = viewing && chosen.as_ref() == Some(&phone.serial);
                    if !shown && !popup {
                        continue;
                    }
                    let since = known.get(&phone.serial).map_or("", |k| &k.0);
                    let Ok((since, list)) = tools.notices(&phone, since) else { continue };
                    let first = !known.contains_key(&phone.serial);
                    let (next, old, apps) = known.entry(phone.serial.clone()).or_default();
                    *next = since;
                    if let Some(list) = list {
                        if apps.is_empty() {
                            *apps = tools.list_apps(&phone).unwrap_or_default();
                        }
                        // 폰이 한동안 끊겼다가 이어지면 많이 쌓여 있을 수 있어 최근 것만 띄운다.
                        for n in notices::new_popups(old, &list).filter(|_| popup && !first).take(3) {
                            let _ = platform::popup(&format!("{} - {}", n.app_name(apps), n.title), &n.text);
                        }
                        *old = list;
                    }
                    if shown {
                        let mut s = shared.lock().unwrap();
                        s.notices = Some((phone.serial.clone(), old.clone()));
                        if s.apps.as_ref().is_none_or(|(id, _)| *id != phone.id) && !apps.is_empty() {
                            s.apps = Some((phone.id.clone(), apps.clone()));
                        }
                        drop(s);
                        ctx.request_repaint();
                    }
                }
            }
        });
    }

    fn act(&self, ctx: &egui::Context, busy: &'static str, work: impl FnOnce(&Tools) -> Result<(), String> + Send + 'static) {
        act(ctx, &self.tools, &self.shared, busy, work);
    }
}

fn act(
    ctx: &egui::Context,
    tools: &Arc<Tools>,
    shared: &Arc<Mutex<Shared>>,
    busy: &'static str,
    work: impl FnOnce(&Tools) -> Result<(), String> + Send + 'static,
) {
    let (ctx, tools, shared) = (ctx.clone(), tools.clone(), shared.clone());
    {
        let mut s = shared.lock().unwrap();
        s.busy = Some(busy);
        s.message = None;
    }
    std::thread::spawn(move || {
        let result = work(&tools);
        let phones = shared.lock().unwrap().phones.clone();
        let dex_on = running_on(&tools, &phones);
        let mut s = shared.lock().unwrap();
        s.busy = None;
        s.dex_on = dex_on;
        if let Err(text) = result {
            s.message = Some(Message { text, error: true });
        }
        drop(s);
        ctx.request_repaint();
    });
}

/// DeX가 떠 있는 폰들의 일련번호
fn running_on(tools: &Tools, phones: &[Target]) -> Vec<String> {
    phones.iter().filter(|t| tools.running(t).is_some()).map(|t| t.serial.clone()).collect()
}

fn start_dex(ctx: &egui::Context, tools: &Arc<Tools>, shared: &Arc<Mutex<Shared>>, target: Target) {
    let chosen = shared.clone();
    act(ctx, tools, shared, "DeX를 시작하고 있습니다…", move |t| t.start(&target, dex_screen(&chosen)));
}

/// DeX 해상도와 전체 화면 여부. 앱을 연 직후에는 모니터 정보가 올 때까지 잠깐 기다린다.
fn dex_screen(shared: &Mutex<Shared>) -> (Size, bool) {
    for _ in 0..20 {
        {
            let s = shared.lock().unwrap();
            if s.monitor.is_some() || (s.resolution.is_some() && !s.fullscreen) {
                return choose_screen(&s);
            }
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    choose_screen(&shared.lock().unwrap())
}

fn choose_screen(s: &Shared) -> (Size, bool) {
    if s.fullscreen {
        return (screen::full(s.monitor), true);
    }
    (s.resolution.unwrap_or_else(|| screen::auto(s.monitor)), false)
}

fn monitor_size(ctx: &egui::Context) -> Option<Size> {
    ctx.input(|i| {
        let v = i.viewport();
        // egui는 화면 배율과 확대 비율로 나눈 값을 주므로 실제 픽셀로 되돌린다.
        let size = v.monitor_size? * i.pixels_per_point;
        Some((size.x.round() as u32, size.y.round() as u32))
    })
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        #[cfg(windows)]
        match ctx.cumulative_frame_nr() {
            0..5 => ctx.request_repaint(),
            5 => platform::window_works(),
            _ => {}
        }
        let monitor = monitor_size(&ctx);
        let (status, running, busy, message) = {
            let mut s = self.shared.lock().unwrap();
            s.monitor = monitor.or(s.monitor);
            let m = s.message.as_ref().map(|m| (m.text.clone(), m.error));
            let running = matches!(&s.status, Some(Status::Ready(t)) if s.dex_on.contains(&t.serial));
            (s.status.clone(), running, s.busy, m)
        };
        #[cfg(debug_assertions)]
        let (status, running, busy) = demo().unwrap_or((status, running, busy));

        let bg = ui.visuals().panel_fill;
        let side = Frame::new().fill(bg).inner_margin(Margin::symmetric(28, 14));

        Panel::bottom("footer").frame(side).show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.set_min_height(36.0);
                ui.spacing_mut().icon_width = 20.0;
                if ui.checkbox(&mut self.auto_start, "앱을 열면 DeX 바로 시작").changed() {
                    let on = self.auto_start;
                    let _ = dex::update_config(|c| c.auto_start = on);
                }
                let keep = ui.checkbox(&mut self.keep_unlocked, "폰 자동 잠금 막기").on_hover_text(
                    "PC에 창이 떠 있는 동안 폰이 저절로 잠기지 않고 화면만 꺼집니다.\n그동안 다른 사람이 폰을 바로 쓸 수 있으니 폰을 곁에 두세요.\n전원 버튼을 누르면 잠깁니다.",
                );
                if keep.changed() {
                    let on = self.keep_unlocked;
                    let _ = dex::update_config(|c| c.keep_unlocked = on);
                    for target in self.shared.lock().unwrap().phones.clone() {
                        let tools = self.tools.clone();
                        std::thread::spawn(move || tools.set_keep_unlocked(&target, on));
                    }
                }
                if !self.welcome && ui.button("처음 사용 안내").clicked() {
                    self.welcome = true;
                }
                if self.pairing.is_none() && busy.is_none() && ui.button("케이블 없이 연결").clicked() {
                    self.welcome = false;
                    self.start_pairing(&ctx);
                }
                if !self.installed
                    && ui.button(format!("{MENU_NAME}에 추가")).on_hover_text("다음부터 앱 목록에서 'DroiDex'를 찾아 실행합니다").clicked()
                {
                    let result = dex::install_to_menu();
                    self.installed = result.is_ok();
                    let (text, error) = match result {
                        Ok(()) => (format!("{MENU_NAME}에 추가했습니다. 이제 앱 목록에서 'DroiDex'로 실행할 수 있습니다."), false),
                        Err(e) => (e, true),
                    };
                    self.shared.lock().unwrap().message = Some(Message { text, error });
                }
            });
        });

        CentralPanel::default().frame(side).show(ui, |ui| {
            ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                if let Some((text, error)) = message
                    && banner(ui, &text, error)
                {
                    self.shared.lock().unwrap().message = None;
                }
                self.pairing.take_if(|(_, done)| done.load(Ordering::Relaxed));
                if !self.welcome && busy.is_none() && self.pairing.is_none() {
                    self.phone_picker(ui);
                    self.new_phone_notice(ui, &ctx);
                }
                if self.welcome {
                    if welcome(ui) {
                        self.welcome = false;
                    }
                } else if let Some(text) = busy {
                    waiting(ui, text);
                } else if let Some((pairing, done)) = &self.pairing {
                    pairing_page(ui, pairing, done);
                } else if let Some(Status::Ready(target)) = &status
                    && self.shared.lock().unwrap().show_notices
                {
                    self.notices_page(ui, &ctx, target);
                } else if let Some(Status::Ready(target)) = &status
                    && (self.show_apps || !target.dex)
                {
                    self.apps_page(ui, &ctx, target);
                } else if running && let Some(Status::Ready(target)) = &status {
                    self.running_page(ui, &ctx, target);
                } else if let Some(status) = status {
                    self.guide_page(ui, &ctx, &status);
                } else {
                    waiting(ui, "폰을 찾고 있습니다…");
                }
            });
        });
    }
}

impl App {
    /// QR 코드를 만들어 보여주고, 폰이 찍으면 연결해서 그 폰을 고른다.
    fn start_pairing(&mut self, ctx: &egui::Context) {
        let pairing = match Pairing::new() {
            Ok(pairing) => Arc::new(pairing),
            Err(text) => {
                self.shared.lock().unwrap().message = Some(Message { text, error: true });
                return;
            }
        };
        let done = Arc::new(AtomicBool::new(false));
        self.pairing = Some((pairing.clone(), done.clone()));
        self.shared.lock().unwrap().message = None;
        let (ctx, tools, shared) = (ctx.clone(), self.tools.clone(), self.shared.clone());
        std::thread::spawn(move || {
            let result = loop {
                if done.load(Ordering::Relaxed) {
                    return;
                }
                if let Some(result) = tools.pair(&pairing) {
                    break result;
                }
            };
            let chosen = shared.clone();
            act(&ctx, &tools, &shared, "폰과 연결하고 있습니다…", move |t| {
                let serial = result?;
                t.connect_paired(&serial)?;
                chosen.lock().unwrap().chosen = Some(serial);
                Ok(())
            });
            done.store(true, Ordering::Relaxed);
        });
    }

    fn running_page(&mut self, ui: &mut Ui, ctx: &egui::Context, target: &Target) {
        stepper(ui, STEPS.len());
        title(ui, "DeX가 실행 중입니다");
        lead(ui, "이 창은 닫아도 DeX는 계속 실행됩니다. 끝낼 때는 DeX 창을 닫거나 아래 버튼을 누르세요.");
        if self.shared.lock().unwrap().phone_locked {
            let text = "폰이 잠겨 있어 DeX의 작업 표시줄이 보이지 않습니다. 폰의 잠금을 풀어 주세요.";
            ui.label(RichText::new(text).font(FontId::new(16.0, bold())).color(ui.visuals().warn_fg_color));
        }
        ui.add_space(12.0);
        ui.horizontal_wrapped(|ui| {
            if ui.add_sized([180.0, 46.0], Button::new(RichText::new("DeX 종료").size(17.0))).clicked() {
                let target = target.clone();
                self.act(ctx, "DeX를 종료하고 있습니다…", move |t| {
                    t.stop(&target);
                    Ok(())
                });
            }
            if ui.add_sized([200.0, 46.0], Button::new(RichText::new("최근 앱 화면 닫기").size(17.0))).clicked() {
                let target = target.clone();
                self.act(ctx, "최근 앱 화면을 닫고 있습니다…", move |t| t.close_recents(&target));
            }
            self.apps_button(ui, 46.0);
        });
        ui.horizontal_wrapped(|ui| {
            ui.set_min_height(40.0);
            ui.label(RichText::new("창 정렬").size(16.0));
            for (name, cells) in LAYOUTS {
                if layout_button(ui, name, cells) {
                    let target = target.clone();
                    self.act(ctx, "창을 정렬하고 있습니다…", move |t| t.arrange(&target, cells));
                }
            }
        });
        if self.resolution_picker(ui) | self.sound_picker(ui) {
            self.mark_restart();
        }
        if self.needs_restart.contains(&target.serial) {
            lead(ui, "바꾼 설정은 DeX를 다시 시작하면 적용됩니다. DeX에서 열어 둔 앱은 종료됩니다.");
            if primary(ui, "다시 시작") {
                self.needs_restart.retain(|serial| *serial != target.serial);
                start_dex(ctx, &self.tools, &self.shared, target.clone());
            }
        }
        ui.add_space(12.0);
        tips(
            ui,
            &[
                "창 정렬은 최근에 쓴 창부터 왼쪽 위 칸에 놓습니다. 크게 볼 창을 먼저 클릭한 뒤 누르세요.",
                "전체 화면은 왼쪽 Alt+F로 켜고 끕니다. 이 창으로 돌아오려면 Alt+Tab을 누르세요.",
                "한글과 영문은 한/영 키나 Shift+Space로 전환합니다. PC의 한/영 상태와는 별개입니다.",
                "최근 앱 화면(|||)이 열린 채 안 닫히면 위의 '최근 앱 화면 닫기'를 누르세요. 열린 앱은 종료되지 않습니다.",
                "DeX 창을 닫으면 그 안에서 열어 둔 앱도 종료됩니다. 작업을 저장한 뒤 닫으세요.",
                "무선이 끊기거나 버벅이면 해상도를 낮추거나, PC를 유선 랜에 연결하거나, USB로 사용해 보세요.",
            ],
        );
    }

    /// 쓸 폰 선택. 폰이 둘 이상 연결됐을 때만 보인다.
    fn phone_picker(&self, ui: &mut Ui) {
        let mut s = self.shared.lock().unwrap();
        let Some(Status::Ready(mut target)) = s.status.clone() else { return };
        if s.phones.len() < 2 {
            return;
        }
        let before = target.serial.clone();
        ui.horizontal_wrapped(|ui| {
            ui.set_min_height(36.0);
            ui.spacing_mut().icon_width = 20.0;
            ui.label(RichText::new("폰 선택").size(16.0));
            for phone in &s.phones {
                let name = format!("{} ({})", phone.model, if phone.wireless { "무선" } else { "USB" });
                if ui.radio(phone.serial == before, name).clicked() {
                    target = phone.clone();
                }
            }
        });
        if target.serial != before {
            s.chosen = Some(target.serial.clone());
            s.status = Some(Status::Ready(target));
            (s.message, s.sound_window, s.phone_locked) = (None, None, false);
        }
    }

    /// 다른 폰을 쓰는 중에 꽂은 폰의 설정이 덜 됐으면 할 일을 알려준다.
    fn new_phone_notice(&self, ui: &mut Ui, ctx: &egui::Context) {
        let Some(problem) = self.shared.lock().unwrap().new_phone.clone() else { return };
        let text = match &problem {
            Status::DebuggingOff => "새로 연결한 폰에서 USB 디버깅을 켜 주세요. 방법은 아래쪽 '처음 사용 안내'에 있습니다.".into(),
            Status::Unauthorized => "새로 연결한 폰의 화면에 뜬 창에서 '이 컴퓨터에서 항상 허용'을 체크하고 '허용'을 누르세요.".into(),
            Status::Locked => "새로 연결한 폰의 잠금을 풀어 주세요.".into(),
            Status::NoPermission => "새로 연결한 폰을 쓰려면 이 PC에서 한 번 설정해야 합니다.".into(),
            Status::Unsupported { model, .. } => format!("새로 연결한 폰({model})은 안드로이드 10보다 낮아 쓸 수 없습니다."),
            _ => return,
        };
        ui.label(RichText::new(text).font(FontId::new(16.0, bold())).color(ui.visuals().warn_fg_color));
        if problem == Status::NoPermission && ui.button(platform::FIX_PERMISSION).clicked() {
            self.act(ctx, "진행 중입니다…", |_| platform::fix_permission());
        }
    }

    /// 해상도 선택 목록. 바꾸면 저장하고 true.
    fn resolution_picker(&self, ui: &mut Ui) -> bool {
        let (monitor, current) = {
            let s = self.shared.lock().unwrap();
            (s.monitor, (s.fullscreen, s.resolution.filter(|_| !s.fullscreen)))
        };
        let name = |(fullscreen, size): (bool, Option<Size>)| match size {
            None if fullscreen => {
                let (w, h) = screen::full(monitor);
                format!("전체 화면 ({w}×{h})")
            }
            None => {
                let (w, h) = screen::auto(monitor);
                format!("모니터에 맞춤 ({w}×{h})")
            }
            Some((w, h)) => match screen::PRESETS.iter().find(|p| p.0 == (w, h)) {
                Some((_, label)) => format!("{label} ({w}×{h})"),
                None => format!("{w}×{h}"),
            },
        };
        let mut choice = current;
        ui.horizontal_wrapped(|ui| {
            ui.set_min_height(36.0);
            ui.label(RichText::new("DeX 해상도").size(16.0));
            ComboBox::from_id_salt("resolution").width(ui.available_width().min(300.0)).height(360.0).selected_text(name(choice)).show_ui(ui, |ui| {
                for auto in [(false, None), (true, None)] {
                    ui.selectable_value(&mut choice, auto, name(auto));
                }
                for (size, _) in screen::PRESETS {
                    let fixed = (false, Some(size));
                    ui.selectable_value(&mut choice, fixed, name(fixed));
                }
            });
        });
        if choice == current {
            return false;
        }
        {
            let mut s = self.shared.lock().unwrap();
            (s.fullscreen, s.resolution) = choice;
        }
        let _ = dex::update_config(|c| (c.fullscreen, c.resolution) = choice);
        true
    }

    /// 소리를 낼 곳 선택. 창을 열 때 정해지므로 열려 있는 창에는 적용되지 않는다. 바꾸면 저장하고 true.
    fn sound_picker(&mut self, ui: &mut Ui) -> bool {
        let before = self.phone_audio;
        ui.horizontal_wrapped(|ui| {
            ui.set_min_height(36.0);
            ui.spacing_mut().icon_width = 20.0;
            ui.label(RichText::new("소리 출력").size(16.0));
            ui.radio_value(&mut self.phone_audio, false, "컴퓨터");
            ui.radio_value(&mut self.phone_audio, true, "폰");
        });
        let phone = self.phone_audio;
        if phone && let Some(name) = &self.shared.lock().unwrap().sound_window {
            let text = format!("'{name}' 창이 폰의 소리를 컴퓨터로 보내고 있습니다. 그 창을 닫았다가 다시 열면 소리가 폰에서 나옵니다.");
            ui.label(RichText::new(text).font(FontId::new(16.0, bold())).color(ui.visuals().warn_fg_color));
        }
        if phone == before {
            return false;
        }
        let _ = dex::update_config(|c| c.phone_audio = phone);
        true
    }

    /// 해상도와 소리 출력은 모든 폰에 함께 쓰므로, 바꾸면 떠 있는 DeX는 모두 다시 시작해야 적용된다.
    fn mark_restart(&mut self) {
        self.needs_restart = self.shared.lock().unwrap().dex_on.clone();
    }

    fn apps_button(&mut self, ui: &mut Ui, height: f32) {
        self.show_apps |= ui.add_sized([180.0, height], Button::new(RichText::new("앱을 창으로 열기").size(17.0))).clicked();
        if ui.add_sized([100.0, height], Button::new(RichText::new("폰 알림").size(17.0))).clicked() {
            self.shared.lock().unwrap().show_notices = true;
        }
    }

    /// 폰 화면 위쪽을 내리면 보이는 알림 목록
    fn notices_page(&mut self, ui: &mut Ui, ctx: &egui::Context, target: &Target) {
        ui.horizontal_wrapped(|ui| {
            if ui.button("< 돌아가기").clicked() {
                self.shared.lock().unwrap().show_notices = false;
            }
            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
            title(ui, "폰 알림");
        });
        let (list, apps, mut popup) = {
            let s = self.shared.lock().unwrap();
            let list = s.notices.as_ref().filter(|(serial, _)| *serial == target.serial).map(|(_, list)| list.clone());
            let apps = s.apps.as_ref().filter(|(id, _)| *id == target.id).map(|(_, apps)| apps.clone());
            (list, apps.unwrap_or_default(), s.notice_popup)
        };
        ui.spacing_mut().icon_width = 20.0;
        let toggle = ui.checkbox(&mut popup, "새 알림을 PC 팝업으로 보기").on_hover_text(
            "폰에서 팝업으로 뜨는 알림이 오면 PC 화면에도 띄웁니다. DroiDex가 켜져 있는 동안만 됩니다.\n메시지 내용이 보이므로 다른 사람과 함께 쓰는 PC에서는 끄세요.",
        );
        if toggle.changed() {
            let shown = if popup { platform::popup("DroiDex", "폰에 새 알림이 오면 이렇게 알려 드립니다.") } else { Ok(()) };
            let mut s = self.shared.lock().unwrap();
            s.notice_popup = popup && shown.is_ok();
            s.message = shown.err().map(|text| Message { text, error: true });
            let on = s.notice_popup;
            let _ = dex::update_config(|c| c.notice_popup = on);
        }
        let Some(list) = list else {
            waiting(ui, "폰에서 알림을 읽고 있습니다…");
            return;
        };
        let mut empty = true;
        for notice in notices::visible(&list) {
            empty = false;
            let app = notice.app(&apps);
            Frame::new().fill(ui.visuals().faint_bg_color).corner_radius(10).inner_margin(Margin::same(12)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing.y = 4.0;
                ui.with_layout(Layout::right_to_left(Align::TOP), |ui| {
                    if let Some(app) = app
                        && ui.button("앱 열기").clicked()
                    {
                        let (target, app) = (target.clone(), app.clone());
                        self.act(ctx, "앱을 열고 있습니다…", move |t| t.open_app(&target, &app));
                    }
                    ui.with_layout(Layout::top_down(Align::LEFT), |ui| {
                        ui.label(RichText::new(format!("{} · {}", notice.app_name(&apps), notice.time())).size(13.5).weak());
                        // 인증번호 등을 복사할 수 있게 한다.
                        ui.style_mut().interaction.selectable_labels = true;
                        if !notice.title.is_empty() {
                            ui.label(RichText::new(&notice.title).font(FontId::new(16.0, bold())).color(ui.visuals().strong_text_color()));
                        }
                        if !notice.text.is_empty() {
                            ui.label(RichText::new(&notice.text).size(15.0));
                        }
                    });
                });
            });
        }
        if empty {
            lead(ui, "폰에 알림이 없습니다.");
        }
        ui.add_space(8.0);
        tips(
            ui,
            &[
                "'앱 열기'를 누르면 그 앱의 첫 화면이 PC 창으로 열립니다. 해당 대화방으로 바로 가지는 않습니다.",
                "알림을 지우거나 답장하는 것은 폰이나 앱 창에서 하세요. 폰이 내용을 숨긴 알림은 여기서도 내용이 보이지 않습니다.",
            ],
        );
    }

    /// 폰의 앱 목록. 누르면 그 앱이 독립된 PC 창으로 열린다.
    fn apps_page(&mut self, ui: &mut Ui, ctx: &egui::Context, target: &Target) {
        ui.horizontal_wrapped(|ui| {
            if target.dex && ui.button("< DeX로 돌아가기").clicked() {
                self.show_apps = false;
            }
            // 창이 좁으면 제목을 중간에서 끊지 않고 통째로 다음 줄에 둔다.
            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
            title(ui, "앱을 창으로 열기");
        });
        lead(ui, &format!("{}. 앱을 누르면 PC 창으로 열립니다.", guide::phone_summary(target)));

        let (apps, failed) = {
            let s = self.shared.lock().unwrap();
            let apps = s.apps.as_ref().filter(|(id, _)| *id == target.id).map(|(_, apps)| apps.clone());
            (apps, s.message.as_ref().is_some_and(|m| m.error))
        };
        let mut reload = apps.is_none() && !failed;
        ui.horizontal_wrapped(|ui| {
            ui.add(TextEdit::singleline(&mut self.search).hint_text("앱 이름 검색").desired_width(260.0).margin(Margin::symmetric(12, 9)));
            reload |= ui.button("새로고침").clicked();
            if ui.button("폰 알림").clicked() {
                self.shared.lock().unwrap().show_notices = true;
            }
            if !target.wireless && ui.button("무선으로 전환").on_hover_text("전환한 뒤 케이블을 뽑고 앱을 여세요").clicked() {
                let usb = target.clone();
                self.act(ctx, "무선으로 전환하고 있습니다…", move |t| t.go_wireless(&usb).map(|_| ()));
            }
        });
        if self.sound_picker(ui) {
            self.mark_restart();
        }
        if reload {
            let (target, shared) = (target.clone(), self.shared.clone());
            self.act(ctx, "폰에서 앱 목록을 읽고 있습니다…", move |t| {
                let apps = t.list_apps(&target)?;
                shared.lock().unwrap().apps = Some((target.id, apps));
                Ok(())
            });
        }

        let search = self.search.trim().to_lowercase();
        let found: Vec<PhoneApp> =
            apps.unwrap_or_default().into_iter().filter(|a| a.name.to_lowercase().contains(&search)).collect();
        let columns = ((ui.available_width() / 150.0) as usize).clamp(1, 3);
        let width = (ui.available_width() - 10.0 * (columns - 1) as f32) / columns as f32;
        for row in found.chunks(columns) {
            ui.horizontal(|ui| {
                for app in row {
                    let button = Button::new(RichText::new(&app.name).size(15.5)).truncate();
                    if ui.add_sized([width, 40.0], button).on_hover_text(&app.package).clicked() {
                        let (target, app) = (target.clone(), app.clone());
                        self.act(ctx, "앱을 열고 있습니다…", move |t| t.open_app(&target, &app));
                    }
                }
            });
        }
        ui.add_space(8.0);
        tips(
            ui,
            &[
                "창 크기를 바꾸면 앱 화면도 맞춰 바뀝니다. 창을 닫으면 그 앱도 종료되니 작업을 저장한 뒤 닫으세요.",
                "한글과 영문은 한/영 키나 Shift+Space로 전환합니다.",
                "엔터를 쳐도 메시지가 보내지지 않으면 그 앱의 설정을 확인하세요. 카카오톡은 설정 > 채팅의 'Enter 키로 메시지 전송'입니다.",
                "소리 출력을 바꾸면 다음에 여는 창부터 적용됩니다. 컴퓨터로 고르면 폰마다 한 창에서만 소리가 나옵니다. 은행 앱이나 유료 영상은 검은 화면으로 보일 수 있습니다.",
                "샤오미 폰에서 마우스와 키보드가 안 되면 개발자 옵션의 'USB 디버깅(보안 설정)'도 켜 주세요.",
            ],
        );
    }

    fn guide_page(&mut self, ui: &mut Ui, ctx: &egui::Context, status: &Status) {
        let g = guide::guide(status);
        let done = if matches!(status, Status::Ready(_)) { STEPS.len() } else { g.step };
        stepper(ui, done);
        title(ui, &g.title);
        lead(ui, &g.lead);
        ui.add_space(8.0);
        for (i, text) in g.todo.iter().enumerate() {
            numbered(ui, i + 1, None, text);
        }
        match status {
            Status::Ready(target) => {
                // 새로 시작하는 DeX에는 바꾼 설정이 바로 적용된다.
                self.needs_restart.retain(|serial| *serial != target.serial);
                ui.horizontal_wrapped(|ui| {
                    if primary(ui, "DeX 시작") {
                        start_dex(ctx, &self.tools, &self.shared, target.clone());
                    }
                    if !target.wireless
                        && ui.add_sized([180.0, 50.0], Button::new(RichText::new("무선으로 시작").size(17.0))).clicked()
                    {
                        let (usb, chosen) = (target.clone(), self.shared.clone());
                        self.act(ctx, "무선으로 전환하고 있습니다…", move |t| {
                            let wireless = t.go_wireless(&usb)?;
                            t.start(&wireless, dex_screen(&chosen))
                        });
                    }
                    self.apps_button(ui, 50.0);
                });
                if self.resolution_picker(ui) | self.sound_picker(ui) {
                    self.mark_restart();
                }
                if !target.wireless {
                    lead(ui, "무선으로 시작한 뒤에는 케이블을 뽑아도 됩니다. PC와 폰이 같은 공유기에 연결되어 있어야 합니다.\n개발자 옵션의 '무선 디버깅'도 켜 두면 다음부터는 케이블 없이 폰을 자동으로 찾습니다.");
                }
            }
            Status::NoPhone => {
                ui.add_space(6.0);
                if primary(ui, "케이블 없이 연결") {
                    self.start_pairing(ctx);
                }
            }
            Status::NoPermission => {
                ui.add_space(6.0);
                if primary(ui, platform::FIX_PERMISSION) {
                    self.act(ctx, "진행 중입니다…", |_| platform::fix_permission());
                }
            }
            _ => {}
        }
        ui.add_space(12.0);
        tips(ui, g.tips);
    }
}

fn pairing_page(ui: &mut Ui, pairing: &Pairing, done: &AtomicBool) {
    title(ui, "폰으로 QR 코드를 찍어 주세요");
    lead(ui, "안드로이드 11 이상이면 케이블 없이 연결할 수 있습니다. 찍으면 자동으로 넘어갑니다.");
    let text = "카메라 앱으로 찍으면 연결되지 않습니다. 폰의 '무선 디버깅' 화면 안에서 찍어 주세요.";
    ui.label(RichText::new(text).font(FontId::new(16.0, bold())).color(ui.visuals().warn_fg_color));
    ui.add_space(8.0);
    let steps = |ui: &mut Ui| {
        let steps = [
            "폰을 이 PC와 같은 공유기의 Wi-Fi에 연결합니다.",
            "폰의 설정 > 개발자 옵션 > '무선 디버깅'을 켜고, 글자 부분을 눌러 들어갑니다.",
            "'QR 코드로 기기 페어링'을 누르고, 나오는 카메라 화면으로 이 코드를 찍습니다.",
        ];
        for (i, text) in steps.iter().enumerate() {
            numbered(ui, i + 1, None, text);
        }
        if ui.button("취소").clicked() {
            done.store(true, Ordering::Relaxed);
        }
    };
    // 좁은 창에서는 설명을 QR 코드 아래에 둔다.
    if ui.available_width() < 560.0 {
        qr_code(ui, pairing);
        ui.add_space(8.0);
        steps(ui);
    } else {
        ui.horizontal_top(|ui| {
            qr_code(ui, pairing);
            ui.vertical(steps);
        });
    }
    ui.add_space(8.0);
    tips(
        ui,
        &[
            "개발자 옵션이 없으면: 설정 > 휴대전화 정보 > 소프트웨어 정보에서 '빌드번호'를 7번 누르세요.",
            "무선 디버깅을 켤 수 없으면: 설정 > 보안 및 개인정보 보호 > '보안 위험 자동 차단'을 끄세요.",
            "찍어도 넘어가지 않으면 PC와 폰이 같은 공유기인지, 방화벽이 DroiDex를 막지 않는지 확인하세요. 손님용(게스트) Wi-Fi에서는 안 될 수 있습니다.",
        ],
    );
}

/// 어두운 화면에서도 찍히도록 흰 바탕에 여백을 두고 그린다.
fn qr_code(ui: &mut Ui, pairing: &Pairing) {
    const MARGIN: i32 = 4;
    let size = pairing.qr.size();
    let (rect, _) = ui.allocate_exact_size(vec2(250.0, 250.0), Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, 8.0, Color32::WHITE);
    // 칸의 경계를 실제 픽셀에 맞춰 칸 사이에 줄이 생기지 않게 한다.
    let scale = ui.pixels_per_point();
    let edge = |start: f32, i: i32| ((start + rect.width() * (i + MARGIN) as f32 / (size + 2 * MARGIN) as f32) * scale).round() / scale;
    for y in 0..size {
        for x in (0..size).filter(|x| pairing.qr.get_module(*x, y)) {
            let min = pos2(edge(rect.left(), x), edge(rect.top(), y));
            let max = pos2(edge(rect.left(), x + 1), edge(rect.top(), y + 1));
            p.rect_filled(egui::Rect::from_min_max(min, max), 0.0, Color32::BLACK);
        }
    }
}

fn title(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).font(FontId::new(25.0, bold())).color(ui.visuals().strong_text_color()));
}

fn lead(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).size(16.0));
}

fn primary(ui: &mut Ui, text: &str) -> bool {
    let label = RichText::new(text).font(FontId::new(18.0, bold())).color(Color32::WHITE);
    ui.add_sized([200.0, 50.0], Button::new(label).fill(ACCENT)).clicked()
}

/// 창 배치를 작은 그림으로 보여주는 버튼
fn layout_button(ui: &mut Ui, name: &str, cells: &[Cell]) -> bool {
    let response = ui.add_sized([58.0, 40.0], Button::new("")).on_hover_text(name);
    let area = response.rect.shrink2(vec2(9.0, 7.0));
    let unit = area.size() / 12.0;
    let color = ui.style().interact(&response).text_color();
    for &(x, y, w, h) in cells {
        let min = area.min + vec2(x as f32, y as f32) * unit;
        let cell = egui::Rect::from_min_size(min, vec2(w as f32, h as f32) * unit).shrink(1.0);
        ui.painter().rect_filled(cell, 1.5, color);
    }
    response.clicked()
}

fn waiting(ui: &mut Ui, text: &str) {
    ui.vertical_centered(|ui| {
        ui.add_space(150.0);
        ui.add(Spinner::new().size(38.0).color(ACCENT));
        ui.add_space(10.0);
        ui.label(RichText::new(text).size(18.0));
    });
}

fn welcome(ui: &mut Ui) -> bool {
    ui.add_space(6.0);
    title(ui, "폰을 PC 화면에서 쓰세요");
    lead(ui, "One UI 8 이상 갤럭시는 DeX를, 안드로이드 10 이상 폰은 앱을 하나씩 PC 창으로 띄웁니다. 처음 한 번만 아래 순서로 설정하면 됩니다.");
    ui.add_space(10.0);
    for (i, (head, body)) in WELCOME.iter().enumerate() {
        numbered(ui, i + 1, Some(head), body);
    }
    ui.add_space(10.0);
    let clicked = primary(ui, "시작하기");
    ui.add_space(6.0);
    tips(ui, &["USB 디버깅은 PC가 폰을 제어하도록 허용하는 기능입니다. 본인의 PC만 허용하고, 쓰지 않을 때는 꺼 두면 더 안전합니다."]);
    clicked
}

fn numbered(ui: &mut Ui, n: usize, head: Option<&str>, body: &str) {
    ui.horizontal_top(|ui| {
        let (rect, _) = ui.allocate_exact_size(vec2(28.0, 28.0), Sense::hover());
        ui.painter().circle_filled(rect.center(), 14.0, ACCENT);
        ui.painter().text(rect.center(), Align2::CENTER_CENTER, n, FontId::new(15.0, bold()), Color32::WHITE);
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            ui.add_space(3.0);
            if let Some(head) = head {
                ui.label(RichText::new(head).font(FontId::new(17.0, bold())).color(ui.visuals().strong_text_color()));
            }
            ui.label(RichText::new(body).size(16.0));
        });
    });
}

fn tips(ui: &mut Ui, tips: &[&str]) {
    if tips.is_empty() {
        return;
    }
    Frame::new().fill(ui.visuals().faint_bg_color).corner_radius(10).inner_margin(Margin::same(14)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = 6.0;
        ui.label(RichText::new("도움말").font(FontId::new(14.0, bold())));
        for tip in tips {
            ui.label(RichText::new(*tip).size(14.5));
        }
    });
}

/// 알림 띠. 닫기를 누르면 true.
fn banner(ui: &mut Ui, text: &str, error: bool) -> bool {
    let color = if error { RED } else { GREEN };
    let frame = Frame::new().fill(color).corner_radius(10).inner_margin(Margin::same(14));
    let closed = frame
        .show(ui, |ui| {
            ui.with_layout(Layout::right_to_left(Align::TOP), |ui| {
                let closed = ui.button("닫기").clicked();
                ui.with_layout(Layout::top_down(Align::LEFT), |ui| {
                    ui.style_mut().interaction.selectable_labels = true;
                    ui.label(RichText::new(text).color(Color32::WHITE));
                });
                closed
            })
            .inner
        })
        .inner;
    ui.add_space(10.0);
    closed
}

/// 상단 진행 표시. `done`개까지 완료, 그다음이 현재 단계.
fn stepper(ui: &mut Ui, done: usize) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 62.0), Sense::hover());
    let p = ui.painter();
    let muted = ui.visuals().weak_text_color();
    let cell = rect.width() / STEPS.len() as f32;
    let y = rect.top() + 16.0;
    let x = |i: usize| rect.left() + cell * (i as f32 + 0.5);
    for i in 1..STEPS.len() {
        let color = if i <= done { GREEN } else { ui.visuals().widgets.noninteractive.bg_stroke.color };
        p.hline(x(i - 1) + 20.0..=x(i) - 20.0, y, Stroke::new(2.0, color));
    }
    for (i, name) in STEPS.iter().enumerate() {
        let c = pos2(x(i), y);
        let current = i == done;
        if i < done {
            p.circle_filled(c, 13.0, GREEN);
            let check = Stroke::new(2.5, Color32::WHITE);
            p.line_segment([c + vec2(-5.0, 0.0), c + vec2(-1.5, 4.0)], check);
            p.line_segment([c + vec2(-1.5, 4.0), c + vec2(5.5, -4.0)], check);
        } else if current {
            p.circle_filled(c, 13.0, ACCENT);
            p.text(c, Align2::CENTER_CENTER, i + 1, FontId::new(14.0, bold()), Color32::WHITE);
        } else {
            p.circle_stroke(c, 12.0, Stroke::new(1.5, muted));
            p.text(c, Align2::CENTER_CENTER, i + 1, FontId::new(14.0, bold()), muted);
        }
        let (font, color) = if current {
            (FontId::new(14.5, bold()), ui.visuals().strong_text_color())
        } else {
            (FontId::proportional(14.5), muted)
        };
        p.text(c + vec2(0.0, 20.0), Align2::CENTER_TOP, name, font, color);
    }
}

/// 개발용: DROIDEX_DEMO=<상태>로 폰 없이 화면을 확인한다. 릴리스 빌드에는 포함되지 않는다.
#[cfg(debug_assertions)]
fn demo() -> Option<(Option<Status>, bool, Option<&'static str>)> {
    let target = |wireless| Target { id: "demo".into(), serial: "demo".into(), model: "SM-F766N".into(), one_ui: 90000, sdk: 37, dex: true, wireless };
    let status = match std::env::var("DROIDEX_DEMO").ok()?.as_str() {
        "nophone" => Status::NoPhone,
        "debug" => Status::DebuggingOff,
        "perm" => Status::NoPermission,
        "auth" => Status::Unauthorized,
        "old" => Status::Unsupported { model: "SM-G950N".into(), sdk: 28 },
        "running" => return Some((Some(Status::Ready(target(true))), true, None)),
        "welcome" => return None,
        "busy" => return Some((None, false, Some("DeX를 시작하고 있습니다…"))),
        "locked" => Status::Locked,
        "android" => Status::Ready(Target { model: "Pixel 8".into(), one_ui: 0, dex: false, ..target(false) }),
        _ => Status::Ready(target(false)),
    };
    Some((Some(status), false, None))
}
