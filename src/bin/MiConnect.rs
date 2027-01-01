#![windows_subsystem = "windows"]
use anyhow::Result;
use async_channel::Sender;
use gpui::{
    App, Bounds, Context, FontWeight, QuitMode, Window, WindowBounds, WindowHandle, WindowKind,
    WindowOptions, div, point, prelude::*, px, rgb, size,
};
use miconnect::{
    managed,
    session::{self, Action, View},
};
use std::{
    path::PathBuf,
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};
use tray_icon::{
    Icon, TrayIconBuilder, TrayIconEvent,
    menu::{Menu, MenuEvent, MenuItem},
};

mod panel;
mod setup;
#[derive(Clone)]
enum Msg {
    Toggle(Instant),
    Show,
    Close,
    Blur,
    SyncDevices,
    RefreshDevices,
    PanelOpened,
    PollDevices,
    State(View),
    SendFiles(Vec<PathBuf>),
    OpenMore,
    Settings,
    Features(usize),
    BannerClose(u64),
    TestEditor(mpsc::Sender<PageCheck>),
    TestDetail(&'static str, mpsc::Sender<PageCheck>),
    TestPage(panel::Page, mpsc::Sender<PageCheck>),
    TestSettings(panel::SettingsPage, mpsc::Sender<PageCheck>),
    TestSection(session::Section, mpsc::Sender<PageCheck>),
    Quit,
    Setup,
    Uninstall,
    Stopped,
    Frame(Instant),
}
struct PageCheck {
    visible: bool,
    devices: usize,
    targets: usize,
    clipboard_notice: bool,
    capable: usize,
    stopped: usize,
    batteries: usize,
    listening: bool,
    receive_scope: Option<session::ReceiveScope>,
    download_folder: bool,
    receiver_known: bool,
    editor_ok: bool,
    transfer_tasks: usize,
    utility_devices: usize,
    utility_actions: usize,
    camera_sources: usize,
    television_devices: usize,
    earphone_devices: usize,
    settings_toggles: usize,
    radio_known: usize,
    send_to_known: bool,
    startup_known: bool,
    explorer_known: bool,
    shortcut_count: usize,
    account_known: bool,
}
#[derive(Clone, Copy, PartialEq)]
#[repr(u32)]
enum Appearance {
    System = 0,
    Light = 1,
    Dark = 2,
}

impl gpui::Global for Appearance {}

impl Appearance {
    const KEY: &str = r"Software\MiConnect";

    fn load() -> Self {
        let saved = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER)
            .open_subkey(Self::KEY)
            .and_then(|key| key.get_value::<u32, _>("Appearance"));
        Self::from_value(saved.unwrap_or_default())
    }

    fn from_value(value: u32) -> Self {
        match value {
            1 => Self::Light,
            2 => Self::Dark,
            _ => Self::System,
        }
    }

    fn save(self) -> std::io::Result<()> {
        let (key, _) =
            winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER).create_subkey(Self::KEY)?;
        key.set_value("Appearance", &(self as u32))
    }

    fn dark(self, system: gpui::WindowAppearance) -> bool {
        match self {
            Self::System => matches!(
                system,
                gpui::WindowAppearance::Dark | gpui::WindowAppearance::VibrantDark
            ),
            Self::Light => false,
            Self::Dark => true,
        }
    }
}

#[test]
fn appearance_round_trips_and_overrides_system_only_when_selected() {
    use gpui::WindowAppearance::{Dark, Light};
    for mode in [Appearance::System, Appearance::Light, Appearance::Dark] {
        let restored = Appearance::from_value(mode as u32);
        assert_eq!(restored.dark(Dark), mode != Appearance::Light);
        assert_eq!(restored.dark(Light), mode == Appearance::Dark);
    }
    assert!(Appearance::from_value(99) == Appearance::System);
}

struct Panel {
    dark: bool,
    mica_theme: Option<(Appearance, gpui::WindowAppearance)>,
    settings: Option<panel::SettingsPage>,
    paste_target: Option<session::PasteTarget>,
    clipboard_shortcut: std::rc::Rc<std::cell::Cell<bool>>,
    selection: panel::Selection,
    cmd: Sender<Action>,
    view: View,
    tx: Sender<Msg>,
    busy: bool,
}
struct Banner {
    tx: Sender<Msg>,
    version: u64,
    count: usize,
}
impl Render for Banner {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let dark = cx.global::<Appearance>().dark(w.appearance());
        let version = self.version;
        div()
            .flex()
            .flex_col()
            .justify_center()
            .gap_2()
            .p_3()
            .size_full()
            .bg(rgb(if dark { 0x20242c } else { 0xf6f9ff }))
            .text_color(rgb(if dark { 0xf5f5f5 } else { 0x17345f }))
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(format!("MiConnect · {} 条互联消息", self.count)),
            )
            .child(
                div()
                    .flex()
                    .gap_3()
                    .child(
                        div()
                            .id("banner-open")
                            .cursor_pointer()
                            .text_color(rgb(if dark { 0x8bccff } else { 0x1652b3 }))
                            .child("查看")
                            .on_click(cx.listener(|p, _, _, _| {
                                let _ = p.tx.try_send(Msg::OpenMore);
                            })),
                    )
                    .child(
                        div()
                            .id("banner-close")
                            .cursor_pointer()
                            .child("关闭")
                            .on_click(cx.listener(move |p, _, _, _| {
                                let _ = p.tx.try_send(Msg::BannerClose(version));
                            })),
                    ),
            )
    }
}

fn glyph(code: &'static str, sz: f32) -> gpui::Div {
    div()
        .font_family("Segoe Fluent Icons")
        .text_size(px(sz))
        .child(code)
}
fn dot(color: u32) -> gpui::Div {
    div().size(px(7.)).rounded_full().bg(rgb(color))
}
impl Render for Panel {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mode = *cx.global::<Appearance>();
        let system = w.appearance();
        self.dark = mode.dark(system);
        // GPUI resets the DWM attribute whenever Windows changes appearance.
        if self.mica_theme != Some((mode, system)) {
            self.mica_theme = Some((mode, system));
            set_mica_dark(w, self.dark);
        }
        self.surface(cx)
    }
}

fn tray(tx: Sender<Msg>) -> Result<tray_icon::TrayIcon> {
    let pixels = image::load_from_memory(include_bytes!(concat!(env!("OUT_DIR"), "/tray.png")))?
        .into_rgba8()
        .into_raw();
    let menu = Menu::new();
    let open = MenuItem::with_id("open", "显示 / 收起设备", true, None);
    let notifications = MenuItem::with_id("notifications", "查看互联消息", true, None);
    let settings = MenuItem::with_id("settings", "设置", true, None);
    let setup = MenuItem::with_id("setup", "退出互联并维护运行时…", true, None);
    let exit = MenuItem::with_id("exit", "退出 MiConnect", true, None);
    menu.append_items(&[&open, &notifications, &settings, &setup, &exit])?;
    let tx2 = tx.clone();
    MenuEvent::set_event_handler(Some(std::sync::Arc::new(move |e: MenuEvent| {
        let _ = tx2.try_send(match e.id.as_ref() {
            "settings" => Msg::Settings,
            "setup" => Msg::Setup,
            "exit" => Msg::Quit,
            "notifications" => Msg::OpenMore,
            _ => Msg::Toggle(Instant::now()),
        });
    })));
    TrayIconEvent::set_event_handler(Some(move |e| {
        if matches!(
            e,
            TrayIconEvent::Click {
                button: tray_icon::MouseButton::Left,
                button_state: tray_icon::MouseButtonState::Up,
                ..
            }
        ) {
            let _ = tx.try_send(Msg::Toggle(Instant::now()));
        }
    }));
    Ok(TrayIconBuilder::new()
        .with_icon(Icon::from_rgba(pixels, 32, 32)?)
        .with_tooltip("MiConnect · 我的设备")
        .with_menu(Box::new(menu))
        .with_menu_on_left_click(false)
        .build()?)
}

fn memory() -> String {
    use windows_sys::Win32::System::{
        ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX2},
        Threading::GetCurrentProcess,
    };
    let mut mem = PROCESS_MEMORY_COUNTERS_EX2::default();
    mem.cb = std::mem::size_of_val(&mem) as u32;
    if unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), (&raw mut mem).cast(), mem.cb) } == 0 {
        return "unavailable".into();
    }
    format!(
        "{:.2},{:.2},{:.2}",
        mem.PrivateUsage as f64 / 1048576.,
        mem.PrivateWorkingSetSize as f64 / 1048576.,
        mem.WorkingSetSize as f64 / 1048576.
    )
}
fn hwnd(w: &Window) -> Option<windows_sys::Win32::Foundation::HWND> {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    let handle = HasWindowHandle::window_handle(w).ok()?;
    let RawWindowHandle::Win32(handle) = handle.as_raw() else {
        return None;
    };
    Some(handle.hwnd.get() as _)
}

fn visible(w: &Window) -> bool {
    hwnd(w).is_some_and(|h| unsafe {
        windows_sys::Win32::UI::WindowsAndMessaging::IsWindowVisible(h) != 0
    })
}

fn set_mica_dark(w: &Window, dark: bool) {
    use windows_sys::Win32::Graphics::Dwm::{DWMWA_USE_IMMERSIVE_DARK_MODE, DwmSetWindowAttribute};
    let Some(h) = hwnd(w) else { return };
    let enabled = i32::from(dark);
    unsafe {
        DwmSetWindowAttribute(
            h,
            DWMWA_USE_IMMERSIVE_DARK_MODE as u32,
            (&enabled as *const i32).cast(),
            std::mem::size_of_val(&enabled) as u32,
        );
    }
}

fn extend_mica(w: &Window) {
    use windows_sys::Win32::{Graphics::Dwm::*, UI::Controls::MARGINS};
    let Some(h) = hwnd(w) else { return };
    // GPUI sets the backdrop type. Extend the DWM frame through the client area too.
    let margins = MARGINS {
        cxLeftWidth: -1,
        cxRightWidth: -1,
        cyTopHeight: -1,
        cyBottomHeight: -1,
    };
    let kind = DWMSBT_MAINWINDOW;
    let result = unsafe {
        DwmSetWindowAttribute(
            h,
            DWMWA_SYSTEMBACKDROP_TYPE as u32,
            (&kind as *const DWM_SYSTEMBACKDROP_TYPE).cast(),
            std::mem::size_of_val(&kind) as u32,
        )
    };
    if result < 0 || unsafe { DwmExtendFrameIntoClientArea(h, &margins) } < 0 {
        w.set_background_appearance(gpui::WindowBackgroundAppearance::Blurred);
    }
}
fn benchmark(
    tx: Sender<Msg>,
    done: mpsc::Receiver<(f64, f64, usize, bool, usize)>,
    path: String,
) -> Result<()> {
    use std::io::Write;
    let mut file = std::fs::File::create_new(path)?;
    writeln!(
        file,
        "phase,draw_ms,dwm_ms,devices,listening,matched,private_mib,private_ws_mib,ws_mib"
    )?;
    let wait = |n| thread::sleep(Duration::from_millis(n));
    wait(5000);
    for _ in 0..5 {
        writeln!(file, "idle,,,,,,{}", memory())?;
        wait(250);
    }
    for n in 0..21 {
        tx.send_blocking(Msg::Toggle(Instant::now()))?;
        let (draw, frame, count, live, matched) = done.recv_timeout(Duration::from_secs(5))?;
        wait(100);
        writeln!(
            file,
            "open{n},{draw:.2},{frame:.2},{count},{live},{matched},{}",
            memory()
        )?;
        tx.send_blocking(Msg::Close)?;
        wait(350);
        writeln!(file, "closed{n},,,,,,{}", memory())?;
    }
    let rest = std::env::args_os()
        .skip_while(|a| a != "--soak-seconds")
        .nth(1)
        .and_then(|v| v.to_str()?.parse::<u32>().ok())
        .unwrap_or(30)
        .clamp(30, 86400);
    for _ in 0..rest {
        wait(1000);
        writeln!(file, "rest,,,,,,{}", memory())?;
    }
    Ok(())
}
fn check_of(p: &Panel, visible: bool) -> PageCheck {
    PageCheck {
        visible,
        devices: p.view.devices.len(),
        targets: p.view.tools.targets.len(),
        clipboard_notice: !p.view.tools.clip_note.is_empty(),
        capable: p.view.controls.links.len(),
        stopped: p.view.stopped,
        batteries: p
            .view
            .devices
            .iter()
            .filter(|d| d.battery.is_some())
            .count(),
        listening: p.view.listening,
        receive_scope: p.view.tools.receive_scope,
        download_folder: p.view.tools.download_folder.is_some(),
        receiver_known: p.view.tools.receiver_name.is_some(),
        editor_ok: false,
        transfer_tasks: p.view.tools.tasks.len(),
        utility_devices: p.view.controls.utilities.len(),
        utility_actions: p
            .view
            .controls
            .utilities
            .iter()
            .map(|d| d.options().len())
            .sum(),
        camera_sources: p.view.more.camera.sources.len(),
        television_devices: p.view.more.television.devices.len(),
        earphone_devices: p.view.more.earphones.devices.len()
            + p.view.more.earphones.bluetooth_only().count(),
        settings_toggles: p.view.more.settings.toggles.len(),
        radio_known: usize::from(p.view.more.settings.radio.wifi.is_some())
            + usize::from(p.view.more.settings.radio.bluetooth.is_some()),
        send_to_known: p.view.more.settings.send_to.is_some(),
        startup_known: p.view.more.settings.startup.is_some(),
        explorer_known: p.view.more.settings.explorer.is_some(),
        shortcut_count: p.view.more.settings.shortcuts.values().flatten().count(),
        account_known: p.view.more.account.logged_in.is_some(),
    }
}
fn check_pages(tx: &Sender<Msg>, path: String, own: bool) -> Result<()> {
    use std::io::Write;
    let mut file = std::fs::File::create_new(path)?;
    let (send, rx) = mpsc::channel();
    thread::sleep(Duration::from_secs(if own { 5 } else { 1 }));
    tx.send_blocking(Msg::Toggle(Instant::now()))?;
    let mut probe = |name: &str, message: Msg, wait_ms: u64| -> Result<()> {
        for _ in 0..2 {
            tx.send_blocking(message.clone())?;
            thread::sleep(Duration::from_millis(wait_ms));
        }
        let _: PageCheck = rx.recv_timeout(Duration::from_secs(3))?;
        let record: PageCheck = rx.recv_timeout(Duration::from_secs(3))?;
        writeln!(
            file,
            "{name} visible={} devices={} targets={} clipboard_notice={} capable={} stopped={} batteries={} listening={} receive_scope={:?} download_folder={} receiver_known={} transfer_tasks={} utility_devices={} utility_actions={} camera_sources={} television_devices={} earphone_devices={} settings_toggles={} radio_known={} send_to_known={} startup_known={} explorer_known={} shortcut_count={} account_known={} editor_ok={}",
            record.visible,
            record.devices,
            record.targets,
            record.clipboard_notice,
            record.capable,
            record.stopped,
            record.batteries,
            record.listening,
            record.receive_scope,
            record.download_folder,
            record.receiver_known,
            record.transfer_tasks,
            record.utility_devices,
            record.utility_actions,
            record.camera_sources,
            record.television_devices,
            record.earphone_devices,
            record.settings_toggles,
            record.radio_known,
            record.send_to_known,
            record.startup_known,
            record.explorer_known,
            record.shortcut_count,
            record.account_known,
            record.editor_ok
        )?;
        Ok(())
    };
    for (name, page) in [
        ("devices", panel::Page::Devices),
        ("share", panel::Page::Share),
        ("clipboard", panel::Page::Clips),
        ("controls", panel::Page::Controls),
        ("more", panel::Page::More),
    ] {
        if own && page == panel::Page::Clips {
            continue;
        }
        let wait = if matches!(page, panel::Page::Controls | panel::Page::Share) {
            1400
        } else if page == panel::Page::More {
            1800
        } else {
            350
        };
        probe(name, Msg::TestPage(page, send.clone()), wait)?;
    }
    for (name, section, wait) in [
        ("more-camera", session::Section::Camera, 1400),
        ("more-television", session::Section::Television, 1800),
        ("more-continuity", session::Section::Continuity, 1800),
        ("more-earphones", session::Section::Earphones, 2200),
    ] {
        probe(name, Msg::TestSection(section, send.clone()), wait)?;
    }
    for kind in ["check-ring", "check-desktop", "check-cast"] {
        probe(kind, Msg::TestDetail(kind, send.clone()), 550)?;
    }
    probe("device-phone", Msg::TestDetail("手机", send.clone()), 1000)?;
    probe("device-tablet", Msg::TestDetail("平板", send.clone()), 1000)?;
    probe("overview", Msg::TestDetail("", send.clone()), 1000)?;
    probe(
        "home",
        Msg::TestPage(panel::Page::Devices, send.clone()),
        1000,
    )?;
    tx.send_blocking(Msg::Settings)?;
    use panel::SettingsPage::*;
    for (name, page, wait) in [
        ("settings-features", Features, 2400),
        ("settings-devices", Devices, 550),
        ("settings-headphones", Headphones, 650),
        ("settings-receive", Receive, 1200),
        ("settings-system", System, 1200),
        ("settings-shortcuts", Shortcuts, 1200),
        ("settings-account", Account, 1300),
    ] {
        probe(name, Msg::TestSettings(page, send.clone()), wait)?;
        if page == Receive {
            probe("receiver-editor", Msg::TestEditor(send.clone()), 500)?;
        }
    }
    Ok(())
}
fn start_for_selection(
    mut deliver: impl FnMut() -> Result<bool>,
    serve: impl FnOnce() -> bool,
) -> Result<bool> {
    if deliver()? {
        return Ok(false);
    }
    if serve() {
        return Ok(true);
    }
    // Another instance may have won the race after the first pipe lookup.
    anyhow::ensure!(deliver()?, "未找到可接收文件选择的托盘窗口");
    Ok(false)
}

#[test]
fn ambiguous_selection_handoff_never_retries_or_starts_another_tray() {
    let mut attempts = 0;
    let result = start_for_selection(
        || {
            attempts += 1;
            anyhow::bail!("模拟确认超时")
        },
        || false,
    );
    assert!(result.is_err());
    assert_eq!(attempts, 1);
    assert!(start_for_selection(|| Ok(false), || true).unwrap());
    assert!(!start_for_selection(|| Ok(true), || panic!()).unwrap());
    assert!(start_for_selection(|| Ok(false), || false).is_err());
    let mut appeared = [false, true].into_iter();
    assert!(!start_for_selection(|| Ok(appeared.next().unwrap()), || false).unwrap());
}

fn main() {
    let raw: Vec<_> = std::env::args_os().collect();
    let args: Vec<_> = raw
        .iter()
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    if managed::is_helper_invocation(&args) {
        std::process::exit(managed::helper_main(&args));
    }
    if (args.len() == 1
        || (args.len() == 2 && matches!(args[1].as_str(), "--setup" | "--uninstall")))
        && let Err(error) = managed::wait_for_relaunch()
    {
        managed::show_error(&format!("无法切换窗口：{error:#}"));
        std::process::exit(1);
    }
    let manual = args.len() == 1;
    if manual && matches!(session::shell::show_panel(), Ok(true)) {
        return;
    }
    if setup::handle(&args) {
        return;
    }
    let bare = managed::is_bare_invocation(&raw);
    let send_files = raw
        .iter()
        .position(|arg| arg == "--send")
        .map(|index| {
            raw[index + 1..]
                .iter()
                .map(PathBuf::from)
                .collect::<Vec<_>>()
        })
        .filter(|paths| !paths.is_empty());
    let path = args
        .windows(2)
        .find(|w| w[0] == "--bench")
        .map(|w| w[1].clone());
    let smoke = args
        .windows(2)
        .find(|w| w[0] == "--check-pages" || (bare && w[0] == "--managed-check-pages"))
        .map(|w| w[1].clone());
    if smoke.is_some() && path.is_some() {
        return;
    }
    let measuring = path.is_some() || smoke.is_some();
    let (tx, rx) = async_channel::unbounded::<Msg>();
    use session::shell::TrayRequest;
    use std::sync::atomic::{AtomicBool, Ordering};
    // Listen before UAC and service startup so a second click can queue a show request.
    let ready_for_files = std::sync::Arc::new(AtomicBool::new(!bare));
    let ready_flag = ready_for_files.clone();
    let send_tx = tx.clone();
    let serve = move || {
        session::shell::serve(move |request| {
            let msg = match request {
                TrayRequest::Show => Msg::Show,
                TrayRequest::Files(paths) if ready_flag.load(Ordering::Acquire) => {
                    Msg::SendFiles(paths)
                }
                TrayRequest::Files(_) => return false,
            };
            send_tx.try_send(msg).is_ok()
        })
    };
    if let Some(paths) = send_files {
        match start_for_selection(|| session::shell::deliver(paths.clone()), serve) {
            Ok(false) => return,
            Err(error) => {
                managed::show_error(&format!(
                    "未能确认文件选择是否已转交。请先查看 MiConnect 的互传页，若没有所选文件，可直接拖入。\n{error:#}"
                ));
                return;
            }
            Ok(true) => {}
        }
        let _ = tx.try_send(Msg::SendFiles(paths));
    } else if !serve() && bare && !measuring {
        if manual && !matches!(session::shell::show_panel(), Ok(true)) {
            managed::show_error("无法唤出 MiConnect，请从系统托盘打开。");
        }
        return;
    }
    let mut managed_guard = None;
    let mut own = args.iter().any(|s| s == "--own");
    if bare {
        match managed::launch_bare() {
            Ok(guard) => {
                own = true;
                managed_guard = Some(guard);
            }
            Err(error) => {
                if !error.is::<managed::ReportedError>() {
                    managed::show_error(&format!("{error:#}"));
                }
                std::process::exit(1);
            }
        }
    }
    ready_for_files.store(true, Ordering::Release);
    let (cmd, commands) = async_channel::unbounded();
    let (ready, done) = mpsc::channel();
    let maintenance = std::rc::Rc::new(std::cell::Cell::new(None));
    let setup_requested = maintenance.clone();
    gpui_platform::application()
        .with_quit_mode(QuitMode::Explicit)
        .run(move |cx: &mut App| {
            cx.set_global(Appearance::load());
            let icon = tray(tx.clone()).expect("Windows tray");
            let output = tx.clone();
            thread::spawn(move || {
                let data = output.clone();
                let _ = session::backend(own, commands, move |v| {
                    let _ = data.try_send(Msg::State(v));
                });
                let _ = output.try_send(Msg::Stopped);
            });
            if let Some(path) = smoke {
                let t = tx.clone();
                thread::spawn(move || {
                    let _ = check_pages(&t, path, own);
                    let _ = t.try_send(Msg::Quit);
                });
            }
            if let Some(path) = path {
                let t = tx.clone();
                thread::spawn(move || {
                    let _ = benchmark(t.clone(), done, path);
                    let _ = t.try_send(Msg::Quit);
                });
            }
            cx.spawn(async move |cx| {
                let _icon = icon;
                let mut panel: Option<WindowHandle<Panel>> = None;
                let mut settings: Option<WindowHandle<Panel>> = None;
                let mut banner: Option<WindowHandle<Banner>> = None;
                let mut banner_version = 0u64;
                let mut view = View::default();
                let mut pending_files: Option<Vec<PathBuf>> = None;
                let mut open_more = false;
                let clipboard_shortcut = std::rc::Rc::new(std::cell::Cell::new(false));
                let mut open_clips = None;
                let mut busy = false;
                let mut last_sync = None;
                let mut draw = 0.;
                let mut quitting = false;
                let mut dismissed: Option<Instant> = None;
                while let Ok(msg) = rx.recv().await {
                    match msg {
                        Msg::Stopped => {
                            cx.update(|cx| cx.quit());
                            break;
                        }
                        Msg::Quit | Msg::Setup | Msg::Uninstall if !quitting => {
                            if matches!(msg, Msg::Setup | Msg::Uninstall) {
                                if view.tools.transfers_busy()
                                    || !view.more.television.idle()
                                    || view.controls.links.iter().any(|l| {
                                        l.confirmed_operation().is_some() || l.requested().is_some()
                                    })
                                {
                                    managed::show_error(
                                        "请先结束传输、投屏和跨设备连接，再维护或卸载 MiConnect。",
                                    );
                                    continue;
                                }
                                setup_requested.set(Some(if matches!(msg, Msg::Setup) {
                                    "--setup"
                                } else {
                                    "--uninstall"
                                }));
                            }
                            quitting = true;
                            if let Some(w) = settings.take() {
                                let _ = w.update(cx, |_, w, _| w.remove_window());
                            }
                            if let Some(w) = banner.take() {
                                let _ = w.update(cx, |_, w, _| w.remove_window());
                            }
                            if let Some(w) = panel.take() {
                                let _ = w.update(cx, |_, w, _| w.remove_window());
                            }
                            cmd.close();
                        }
                        Msg::Quit | Msg::Setup | Msg::Uninstall => continue,
                        _ if quitting => continue,
                        Msg::SendFiles(paths) => {
                            if let Some(w) = panel {
                                let _ = w.update(cx, |p, w, cx| {
                                    p.drop_files(paths.into_iter(), cx);
                                    w.activate_window();
                                });
                            } else {
                                if let Some(files) = &mut pending_files {
                                    files.extend(paths);
                                    continue;
                                }
                                pending_files = Some(paths);
                                dismissed = None;
                                let _ = tx.try_send(Msg::Show);
                            }
                        }
                        Msg::Settings | Msg::Features(_) => {
                            let features = if let Msg::Features(tab) = msg {
                                Some(tab)
                            } else {
                                None
                            };
                            if let Some(handle) = settings
                                && handle
                                    .update(cx, |p, w, cx| {
                                        if let Some(tab) = features {
                                            p.settings_page(panel::SettingsPage::Features, cx);
                                            p.selection.feature_tab = tab;
                                        }
                                        w.activate_window()
                                    })
                                    .is_ok()
                            {
                                continue;
                            }
                            let bounds = cx.update(|cx| {
                                let mut dims = size(px(900.), px(680.));
                                if let Some(display) = cx.primary_display() {
                                    let b = display.visible_bounds();
                                    dims.width = dims.width.min(b.size.width - px(30.));
                                    dims.height = dims.height.min(b.size.height - px(30.));
                                }
                                Bounds::centered(None, dims, cx)
                            });
                            let options = WindowOptions {
                                window_background: gpui::WindowBackgroundAppearance::MicaBackdrop,
                                window_bounds: Some(WindowBounds::Windowed(bounds)),
                                window_min_size: Some(size(px(700.), px(440.))),
                                focus: !measuring,
                                ..Default::default()
                            };
                            let events = tx.clone();
                            let actions = cmd.clone();
                            let data = view.clone();
                            let shared = clipboard_shortcut.clone();
                            settings = cx
                                .open_window(options, move |w, cx| {
                                    extend_mica(w);
                                    w.set_window_title("MiConnect · 设置");
                                    cx.new(|cx| {
                                        cx.observe_window_appearance(w, |_, _, cx| cx.notify())
                                            .detach();
                                        let mut panel = Panel {
                                            dark: false,
                                            mica_theme: None,
                                            settings: None,
                                            paste_target: None,
                                            clipboard_shortcut: shared,
                                            view: data,
                                            selection: Default::default(),
                                            cmd: actions,
                                            tx: events,
                                            busy,
                                        };
                                        panel.settings_page(panel::SettingsPage::Features, cx);
                                        panel.selection.feature_tab = features.unwrap_or_default();
                                        panel
                                    })
                                })
                                .await
                                .ok();
                        }
                        Msg::OpenMore => {
                            if let Some(w) = banner.take() {
                                let _ = w.update(cx, |_, w, _| w.remove_window());
                            }
                            let section = if view.more.television.verification.is_some() {
                                session::Section::Television
                            } else if view.more.camera.prompt {
                                session::Section::Camera
                            } else {
                                session::Section::Continuity
                            };
                            if let Some(w) = panel {
                                let share = !view.tools.incoming.is_empty()
                                    && view.more.notice_count() == 0;
                                let _ = w.update(cx, |p, w, cx| {
                                    if view.controls.pad_requests() > 0 {
                                        p.navigate(panel::Page::Controls, cx);
                                    } else if share {
                                        p.navigate(panel::Page::Share, cx);
                                    } else {
                                        p.navigate(panel::Page::More, cx);
                                        p.select_more(section, cx);
                                    }
                                    w.activate_window();
                                });
                            } else {
                                open_more = true;
                                dismissed = None;
                                let _ = tx.try_send(Msg::Show);
                            }
                        }
                        Msg::BannerClose(version) => {
                            if version == banner_version {
                                if let Some(w) = banner.take() {
                                    let _ = w.update(cx, |_, w, _| w.remove_window());
                                }
                            }
                        }
                        Msg::TestSettings(page, report) => {
                            if let Some(handle) = settings {
                                let _ = handle.update(cx, |p, w, cx| {
                                    if p.settings != Some(page) {
                                        p.settings_page(page, cx);
                                    }
                                    let _ = report.send(check_of(p, visible(w)));
                                });
                            }
                        }
                        Msg::TestEditor(report) => {
                            if let Some(handle) = settings {
                                let _ = handle.update(cx, |p, w, cx| {
                                    let mut check = check_of(p, visible(w));
                                    check.editor_ok = p.check_editor(w, cx);
                                    let _ = report.send(check);
                                });
                            }
                        }
                        Msg::TestDetail(kind, report) => {
                            if let Some(handle) = panel {
                                let _ = handle.update(cx, |p, w, cx| {
                                    p.navigate(panel::Page::Devices, cx);
                                    p.preview_device(kind, cx);
                                    let _ = report.send(check_of(p, visible(w)));
                                });
                            }
                        }
                        Msg::TestPage(page, report) => {
                            if let Some(handle) = panel {
                                let _ = handle.update(cx, |p, w, cx| {
                                    p.navigate(page, cx);
                                    let _ = report.send(check_of(p, visible(w)));
                                });
                            }
                        }
                        Msg::TestSection(section, report) => {
                            if let Some(handle) = panel {
                                let _ = handle.update(cx, |p, w, cx| {
                                    p.navigate(panel::Page::More, cx);
                                    p.select_more(section, cx);
                                    let _ = report.send(check_of(p, visible(w)));
                                });
                            }
                        }
                        Msg::State(v) => {
                            let previous_count = view.more.notice_count()
                                + view.tools.incoming.len()
                                + view.controls.pad_requests();
                            let request = v.more.continuity.clipboard_open_request;
                            if !measuring
                                && clipboard_shortcut.get()
                                && v.listening
                                && panel.is_none()
                                && request != view.more.continuity.clipboard_open_request
                                && request.is_some_and(|at| at.elapsed() < Duration::from_secs(1))
                                && pending_files.is_none()
                                && !open_more
                                && open_clips.is_none()
                            {
                                open_clips = request;
                                dismissed = None;
                                let _ = tx.try_send(Msg::Show);
                            }
                            let restored = !view.listening && v.listening;
                            busy = refresh_pending(busy, last_sync, view.listening, &v);
                            if restored {
                                let _ = cmd.try_send(Action::Control(session::Control::Read));
                            }
                            view = v;
                            if let Some(handle) = settings {
                                let _ = handle.update(cx, |p, _, cx| {
                                    if p.view.listening && !view.listening {
                                        p.disconnect();
                                    }
                                    let restored = !p.view.listening && view.listening;
                                    p.busy = busy;
                                    p.view = view.clone();
                                    if restored && let Some(page) = p.settings {
                                        p.settings_page(page, cx);
                                    }
                                    cx.notify();
                                });
                            }
                            let count = view.more.notice_count()
                                + view.tools.incoming.len()
                                + view.controls.pad_requests();
                            let tooltip = if count > 0 {
                                format!("MiConnect · {count} 条互联消息")
                            } else {
                                "MiConnect".into()
                            };
                            let _ = _icon.set_tooltip(Some(tooltip));
                            if count > previous_count && panel.is_none() && !measuring {
                                if let Some(w) = banner.take() {
                                    let _ = w.update(cx, |_, w, _| w.remove_window());
                                }
                                banner_version += 1;
                                let version = banner_version;
                                let size = size(px(300.), px(92.));
                                let bounds = cx.update(|cx| {
                                    if let Some(display) = cx.primary_display() {
                                        let b = display.visible_bounds();
                                        Bounds::new(
                                            point(
                                                b.right() - size.width - px(12.),
                                                b.bottom() - size.height - px(12.),
                                            ),
                                            size,
                                        )
                                    } else {
                                        Bounds::centered(None, size, cx)
                                    }
                                });
                                let options = WindowOptions {
                                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                                    kind: WindowKind::PopUp,
                                    titlebar: None,
                                    is_movable: false,
                                    is_resizable: false,
                                    is_minimizable: false,
                                    focus: false,
                                    ..Default::default()
                                };
                                let events = tx.clone();
                                banner = cx
                                    .open_window(options, move |_, cx| {
                                        cx.new(|_| Banner {
                                            tx: events,
                                            version,
                                            count,
                                        })
                                    })
                                    .await
                                    .ok();
                                let close = tx.clone();
                                thread::spawn(move || {
                                    thread::sleep(Duration::from_secs(8));
                                    let _ = close.try_send(Msg::BannerClose(version));
                                });
                            }
                            if let Some(w) = panel {
                                let _ = w.update(cx, |p, _, cx| {
                                    if p.view.listening && !view.listening {
                                        p.disconnect();
                                    }
                                    p.view = view.clone();
                                    p.finish_send();
                                    if restored {
                                        match p.selection.page {
                                            panel::Page::Share => {
                                                let _ = p.cmd.try_send(Action::Tool(
                                                    session::Request::Share,
                                                ));
                                            }
                                            panel::Page::Controls => {}
                                            panel::Page::More => {
                                                let _ = p.cmd.try_send(Action::More(
                                                    session::MoreRequest::Read(
                                                        p.selection.more_section,
                                                    ),
                                                ));
                                            }
                                            panel::Page::Clips => {
                                                p.view.tools.clip_note =
                                                    "连接已恢复，请手动刷新剪贴板".into();
                                            }
                                            _ => {}
                                        }
                                    }
                                    p.busy = busy;
                                    cx.notify();
                                });
                            }
                        }
                        Msg::PanelOpened | Msg::PollDevices if panel.is_none() => continue,
                        Msg::SyncDevices
                        | Msg::RefreshDevices
                        | Msg::PanelOpened
                        | Msg::PollDevices => {
                            let now = Instant::now();
                            let automatic = matches!(msg, Msg::SyncDevices | Msg::PollDevices);
                            match request_refresh(&cmd, busy, &mut last_sync, automatic, now, &view)
                            {
                                Ok(false) => continue,
                                Ok(true) => busy = true,
                                Err(()) => view.failed = true,
                            }
                            if busy && matches!(msg, Msg::PanelOpened) && view.listening {
                                let _ = cmd.try_send(Action::Control(session::Control::Read));
                            }
                            for w in [panel, settings].into_iter().flatten() {
                                let _ = w.update(cx, |p, _, cx| {
                                    p.busy = busy;
                                    p.view.failed = view.failed;
                                    cx.notify();
                                });
                            }
                        }
                        Msg::Frame(t) => {
                            if measuring {
                                let shown = panel.as_ref().is_some_and(|p| {
                                    p.update(cx, |_, w, _| visible(w)).unwrap_or(false)
                                });
                                let ok = shown
                                    && unsafe { windows_sys::Win32::Graphics::Dwm::DwmFlush() }
                                        == 0;
                                let _ = ready.send((
                                    draw,
                                    if ok {
                                        t.elapsed().as_secs_f64() * 1000.
                                    } else {
                                        -1.
                                    },
                                    view.devices.len(),
                                    view.listening,
                                    view.devices.iter().filter(|d| d.connected).count(),
                                ));
                            }
                        }
                        Msg::Blur => {
                            if panel.is_some_and(|w| {
                                w.update(cx, |p, w, _| {
                                    w.is_window_active() || !p.selection.dismiss_on_blur()
                                })
                                .unwrap_or(false)
                            }) {
                                continue;
                            }
                            dismissed = Some(Instant::now());
                            if let Some(w) = panel.take() {
                                let _ = w.update(cx, |_, w, _| w.remove_window());
                            }
                        }
                        Msg::Close => {
                            if let Some(w) = panel.take() {
                                let _ = w.update(cx, |_, w, _| w.remove_window());
                            }
                        }
                        Msg::Show | Msg::Toggle(_) => {
                            let start = if let Msg::Toggle(start) = msg {
                                if dismissed.take().is_some_and(|t| {
                                    start.saturating_duration_since(t) < Duration::from_millis(160)
                                }) {
                                    continue;
                                }
                                if let Some(w) = panel.take() {
                                    if w.update(cx, |_, w, _| w.remove_window()).is_ok() {
                                        continue;
                                    }
                                }
                                start
                            } else {
                                dismissed = None;
                                if let Some(handle) = panel
                                    && handle.update(cx, |_, w, _| w.activate_window()).is_ok()
                                {
                                    continue;
                                }
                                Instant::now()
                            };
                            let size = size(px(386.), px(548.));
                            let bounds = cx.update(|cx| {
                                if let Some(display) = cx.primary_display() {
                                    let b = display.visible_bounds();
                                    let size = gpui::size(
                                        size.width.min(b.size.width - px(24.)),
                                        size.height.min(b.size.height - px(24.)),
                                    );
                                    Bounds::new(
                                        point(
                                            b.right() - size.width - px(12.),
                                            b.bottom() - size.height - px(12.),
                                        ),
                                        size,
                                    )
                                } else {
                                    Bounds::centered(None, size, cx)
                                }
                            });
                            let options = WindowOptions {
                                window_background: gpui::WindowBackgroundAppearance::MicaBackdrop,
                                window_bounds: Some(WindowBounds::Windowed(bounds)),
                                kind: WindowKind::PopUp,
                                titlebar: None,
                                is_movable: false,
                                is_resizable: false,
                                is_minimizable: false,
                                focus: !measuring,
                                ..Default::default()
                            };
                            let data = view.clone();
                            let events = tx.clone();
                            let actions = cmd.clone();
                            let paste_target = if measuring {
                                None
                            } else {
                                session::PasteTarget::capture()
                            };
                            let shortcut_enabled = clipboard_shortcut.clone();
                            let show_clips = open_clips
                                .take()
                                .is_some_and(|at| at.elapsed() < Duration::from_secs(1));
                            let created = cx
                                .open_window(options, move |w, cx| {
                                    extend_mica(w);
                                    let t = events.clone();
                                    if measuring {
                                        w.on_next_frame(move |_, _| {
                                            let _ = t.try_send(Msg::Frame(start));
                                        });
                                    }
                                    cx.new(|cx| {
                                        cx.observe_window_appearance(w, |_, _, cx| cx.notify())
                                            .detach();
                                        if !measuring {
                                            let poll_tx = events.clone();
                                            let poll = cx.spawn(async move |_, cx| {
                                                loop {
                                                    cx.background_executor()
                                                        .timer(Duration::from_secs(2))
                                                        .await;
                                                    if poll_tx.try_send(Msg::PollDevices).is_err() {
                                                        break;
                                                    }
                                                }
                                            });
                                            cx.on_release(move |_, _| drop(poll)).detach();
                                            cx.observe_window_activation(
                                                w,
                                                |p: &mut Panel, w, _| {
                                                    if !w.is_window_active()
                                                        && p.selection.dismiss_on_blur()
                                                    {
                                                        let _ = p.tx.try_send(Msg::Blur);
                                                    }
                                                },
                                            )
                                            .detach();
                                        }
                                        Panel {
                                            dark: false,
                                            mica_theme: None,
                                            settings: None,
                                            paste_target,
                                            clipboard_shortcut: shortcut_enabled,
                                            view: data,
                                            selection: Default::default(),
                                            cmd: actions,
                                            tx: events,
                                            busy,
                                        }
                                    })
                                })
                                .await;
                            draw = start.elapsed().as_secs_f64() * 1000.;
                            panel = created.ok();
                            if let Some(w) = panel {
                                // The panel already has the cached view. Never wait for an RPC here.
                                let _ = tx.try_send(Msg::PanelOpened);
                                if let Some(paths) = pending_files.take() {
                                    let _ = w
                                        .update(cx, |p, _, cx| p.drop_files(paths.into_iter(), cx));
                                } else if show_clips && view.listening {
                                    let _ =
                                        w.update(cx, |p, _, cx| p.navigate(panel::Page::Clips, cx));
                                } else if std::mem::take(&mut open_more) {
                                    let section = if view.more.television.verification.is_some() {
                                        session::Section::Television
                                    } else if view.more.camera.prompt {
                                        session::Section::Camera
                                    } else {
                                        session::Section::Continuity
                                    };
                                    let share = !view.tools.incoming.is_empty()
                                        && view.more.notice_count() == 0;
                                    let _ = w.update(cx, |p, _, cx| {
                                        if view.controls.pad_requests() > 0 {
                                            p.navigate(panel::Page::Controls, cx);
                                        } else if share {
                                            p.navigate(panel::Page::Share, cx);
                                        } else {
                                            p.navigate(panel::Page::More, cx);
                                            p.select_more(section, cx);
                                        }
                                    });
                                }
                            }
                        }
                    }
                }
            })
            .detach();
        });
    drop(managed_guard);
    if let Some(flag) = maintenance.get() {
        if let Err(err) = managed::relaunch(Some(flag)) {
            managed::show_error(&format!("无法打开部署窗口：{err}"));
        }
    }
}

fn refresh_pending(busy: bool, last: Option<Instant>, was_listening: bool, view: &View) -> bool {
    busy && last != view.completed_refresh
        && (view.listening || (!was_listening && (view.updated.is_some() || view.failed)))
}

fn request_refresh(
    cmd: &Sender<Action>,
    busy: bool,
    last: &mut Option<Instant>,
    automatic: bool,
    now: Instant,
    view: &View,
) -> Result<bool, ()> {
    if busy || !sync_due(if automatic { *last } else { None }, now, view) {
        return Ok(false);
    }
    cmd.try_send(Action::Refresh(now)).map_err(|_| ())?;
    *last = Some(now);
    Ok(true)
}

fn sync_due(last: Option<Instant>, now: Instant, view: &View) -> bool {
    // Initial connection already requests a snapshot. A failed session needs a retry.
    // A disconnected host treats Refresh as a session restart.
    let interval = if view.failed && !view.listening {
        15
    } else {
        1
    };
    (view.listening || view.failed || view.updated.is_some())
        && last.is_none_or(|t| now.saturating_duration_since(t) >= Duration::from_secs(interval))
}

#[cfg(test)]
mod sync_tests {
    use super::*;

    #[test]
    fn unrelated_updates_cannot_finish_device_refresh() {
        let now = Instant::now();
        let mut view = View {
            listening: true,
            updated: Some(now),
            ..Default::default()
        };
        view.stopped = 1;
        let (cmd, rx) = async_channel::unbounded();
        let mut last = None;
        let busy = request_refresh(&cmd, false, &mut last, true, now, &view).unwrap();
        assert!(busy && refresh_pending(busy, last, true, &view));
        assert_eq!(
            request_refresh(&cmd, busy, &mut last, false, now, &view),
            Ok(false)
        );
        assert!(matches!(rx.try_recv(), Ok(Action::Refresh(at)) if at == now));
        assert!(rx.is_empty());
        view.failed = true;
        assert!(refresh_pending(true, last, true, &view));
        view.completed_refresh = Some(now - Duration::from_secs(1));
        assert!(refresh_pending(true, last, true, &view));
        view.completed_refresh = Some(now);
        assert!(!refresh_pending(true, last, true, &view));
        view.listening = false;
        view.completed_refresh = None;
        assert!(refresh_pending(true, last, false, &view));
        assert!(!refresh_pending(true, last, true, &view));
        assert!(!refresh_pending(true, last, false, &View::default()));
        rx.close();
        assert_eq!(
            request_refresh(
                &cmd,
                false,
                &mut last,
                false,
                now + Duration::from_secs(1),
                &view
            ),
            Err(())
        );
        assert_eq!(last, Some(now));
    }

    #[test]
    fn opening_with_live_cache_refreshes_but_rapid_navigation_coalesces() {
        let now = Instant::now();
        let mut view = View::default();
        assert!(!sync_due(None, now, &view));
        view.failed = true;
        assert!(sync_due(None, now, &view));
        assert!(!sync_due(Some(now), now + Duration::from_secs(2), &view));
        assert!(sync_due(Some(now), now + Duration::from_secs(15), &view));
        view.failed = false;
        view.updated = Some(now);
        assert!(sync_due(None, now, &view));
        view.listening = true;
        assert!(sync_due(None, now, &view));
        assert!(!sync_due(
            Some(now),
            now + Duration::from_millis(500),
            &view
        ));
        assert!(sync_due(Some(now), now + Duration::from_secs(1), &view));
    }
}
