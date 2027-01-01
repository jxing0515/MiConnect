use super::*;
use gpui::rgba;
use managed::deploy::{self, Account, Mode, Task};
mod uninstall;

pub(super) fn handle(args: &[String]) -> bool {
    let flag = args.get(1).map(String::as_str);
    if flag == Some("--runtime-unpack") {
        if args.len() != 4 {
            std::process::exit(2);
        }
        if let Err(e) = deploy::unpack(
            std::path::Path::new(&args[2]),
            std::path::Path::new(&args[3]),
        ) {
            println!("{e:#}");
            std::process::exit(1);
        }
        return true;
    }
    if flag == Some("--runtime-apply") {
        if let Err(e) = deploy::apply(args) {
            if deploy::cancelled(&e) {
                std::process::exit(1223);
            }
            managed::show_error(&format!("{e:#}"));
            std::process::exit(1);
        }
        return true;
    }
    if let Some(task) = match flag {
        Some("--runtime-status") => Some(Task::Status),
        Some("--runtime-self-test") => Some(Task::SelfTest),
        Some("--runtime-verify") => Some(Task::Verify),
        _ => None,
    } {
        let path = args.get(2).map(PathBuf::from);
        match deploy::run(
            task,
            path.as_deref(),
            args.get(3).is_some_and(|a| a == "--account"),
            None,
        ) {
            Ok(s) => println!("{s}"),
            Err(e) => {
                eprintln!("{e:#}");
                std::process::exit(1);
            }
        }
        return true;
    }
    if flag == Some("--uninstall") {
        if let Err(e) = uninstall::run(None) {
            if deploy::cancelled(&e) {
                return true;
            }
            managed::show_error(&format!("卸载未完成，已保留主程序。\n{e:#}"));
            std::process::exit(1);
        }
        return true;
    }
    if args.len() != 1 && flag != Some("--setup") {
        return false;
    }
    let state = deploy::inspect();
    if state.ready {
        uninstall::register();
    }
    if args.len() == 1 && state.ready {
        return false;
    }
    let cached = deploy::cached_package();
    let notes = deploy::dependency_notes();
    let package = std::env::current_exe()
        .ok()
        .and_then(|exe| {
            exe.parent()
                .map(|dir| dir.join("XiaomiPCManager_6.0.2.47.exe"))
        })
        .filter(|p| p.is_file());
    gpui_platform::application()
        .with_quit_mode(QuitMode::LastWindowClosed)
        .run(move |cx| {
            let mut dims = size(px(720.), px(630.));
            if let Some(display) = cx.primary_display() {
                let area = display.visible_bounds().size;
                dims.width = dims.width.min(area.width - px(32.));
                dims.height = dims.height.min(area.height - px(48.));
            }
            let options = WindowOptions {
                window_background: gpui::WindowBackgroundAppearance::MicaBackdrop,
                window_bounds: Some(WindowBounds::Windowed(Bounds::centered(None, dims, cx))),
                window_min_size: Some(size(px(530.), px(400.))),
                ..Default::default()
            };
            let opening = cx.open_window(options, move |w, cx| {
                super::extend_mica(w);
                w.set_window_title("MiConnect · 部署与维护");
                let app = cx.new(|_| Setup {
                    launching: false,
                    state,
                    package,
                    cached,
                    notes,
                    rejected: false,
                    download_ticket: None,
                    close_after_download: false,
                    busy: None,
                    message: String::new(),
                    failed: false,
                });
                let weak = app.downgrade();
                w.on_window_should_close(cx, move |_, cx| {
                    weak.upgrade().is_none_or(|app| {
                        app.update(cx, |s, cx| {
                            let close = s.request_close();
                            cx.notify();
                            close
                        })
                    })
                });
                app
            });
            cx.spawn(async move |cx| {
                if let Err(e) = opening.await {
                    managed::show_error(&format!("部署窗口打开失败：{e}"));
                    cx.update(|cx| cx.quit());
                }
            })
            .detach();
        });
    true
}

struct Setup {
    launching: bool,
    state: deploy::State,
    package: Option<PathBuf>,
    cached: Option<PathBuf>,
    rejected: bool,
    notes: Vec<String>,
    busy: Option<Task>,
    download_ticket: Option<tempfile::NamedTempFile>,
    close_after_download: bool,
    failed: bool,
    message: String,
}

fn control(label: &'static str) -> gpui::Div {
    div()
        .flex_none()
        .rounded(px(7.))
        .px_4()
        .py_2()
        .text_size(px(14.))
        .bg(rgba(0x8899aa21))
        .border_1()
        .border_color(rgba(0x88888830))
        .cursor_pointer()
        .hover(|s| s.bg(rgba(0x8899aa46)))
        .child(label)
}

fn needs_download(task: Task, has_source: bool, rejected: bool) -> bool {
    (!has_source || rejected) && matches!(task, Task::Install | Task::Repair)
}

fn can_continue_download(next: Task, state: &deploy::State, cached: bool) -> bool {
    cached && matches!(next, Task::Install | Task::Repair) && next.check(state).is_ok()
}

#[test]
fn download_handoff_rechecks_runtime_and_source_before_continuing() {
    let mut state = mock_setup().state;
    for (task, mode) in [(Task::Install, Mode::Fresh), (Task::Repair, Mode::Owned)] {
        state.mode = mode;
        state.account = Account::Missing;
        assert!(can_continue_download(task, &state, true));
        state.account = Account::External;
        assert!(can_continue_download(task, &state, true));
        state.account = Account::Conflict;
        assert!(!can_continue_download(task, &state, true));
        state.account = Account::Managed;
        assert!(!can_continue_download(task, &state, false));
        state.mode = Mode::External;
        assert!(!can_continue_download(task, &state, true));
    }
    state.mode = Mode::Owned;
    assert!(!can_continue_download(Task::Install, &state, true));
    assert!(!can_continue_download(Task::Uninstall, &state, true));
    state.automatic_services.push("MAFSvr");
    assert!(!can_continue_download(Task::Repair, &state, true));
}

#[test]
fn missing_local_package_offers_download_without_retrying_it() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("gone.exe");
    let error = deploy::run(Task::Install, Some(&file), false, None).unwrap_err();
    let rejected = error.is::<deploy::PackageUnavailable>();
    assert!(needs_download(Task::Install, true, rejected));
    assert!(needs_download(Task::Repair, true, rejected));
    assert!(!needs_download(Task::Verify, true, rejected));
    assert!(error.to_string().contains("下载原厂包"));
}

#[test]
fn download_only_for_missing_deployment_source() {
    for task in [Task::Install, Task::Repair] {
        assert!(needs_download(task, false, false));
        assert!(!needs_download(task, true, false));
    }
    for task in [
        Task::Uninstall,
        Task::FullUninstall,
        Task::Verify,
        Task::Status,
    ] {
        assert!(!needs_download(task, false, false));
    }
}

#[cfg(test)]
fn mock_setup() -> Setup {
    Setup {
        launching: false,
        state: deploy::State {
            mode: Mode::Fresh,
            account: Account::Missing,
            store_blocked: false,
            blocked_services: vec![],
            automatic_services: vec![],
            registered: 0,
            ready: false,
            root: None,
        },
        package: None,
        cached: None,
        rejected: false,
        notes: vec![],
        busy: None,
        download_ticket: None,
        close_after_download: false,
        failed: false,
        message: String::new(),
    }
}

#[test]
fn maintenance_requires_manual_owned_services_but_keeps_diagnostics() {
    let mut state = mock_setup().state;
    state.mode = Mode::Owned;
    for task in [Task::Repair, Task::Uninstall, Task::FullUninstall] {
        assert!(task.check(&state).is_ok());
        state.blocked_services.push("MAFSvr");
        assert!(
            task.check(&state)
                .unwrap_err()
                .to_string()
                .contains("MAFSvr")
        );
        state.blocked_services.clear();
        state.automatic_services.push("XiaomiService");
        assert!(task.check(&state).is_err());
        assert!(Task::Status.check(&state).is_ok());
        assert!(Task::Verify.check(&state).is_ok());
        state.automatic_services.clear();
    }
    state.account = Account::Conflict;
    assert!(Task::Repair.check(&state).is_err());
    state.account = Account::External;
    assert!(Task::Repair.check(&state).is_ok());
}

#[test]
fn launch_rechecks_runtime_before_handoff() {
    let mut setup = mock_setup();
    setup.state.ready = true;
    setup.state.mode = Mode::Owned;
    assert!(setup.begin_launch());
    assert!(setup.request_close());
    assert!(!setup.finish_launch_check(
        Some(deploy::State {
            ready: true,
            mode: Mode::Owned,
            ..mock_setup().state
        }),
        || panic!("closed window")
    ));
    assert!(setup.begin_launch());
    let mut changed = mock_setup().state;
    changed.ready = true;
    changed.mode = Mode::External;
    assert!(!setup.finish_launch_check(Some(changed), || panic!("stale launch")));
    assert_eq!(setup.state.mode, Mode::External);
    assert!(setup.failed && !setup.launching);
    assert!(setup.begin_launch());
    assert!(!setup.finish_launch_check(None, || panic!("missing state")));
    assert!(!setup.launching);
    assert!(setup.begin_launch());
    assert!(!setup.finish_launch_check(Some(mock_setup().state), || panic!("not ready")));
    assert!(!setup.state.ready);
}

#[test]
fn launch_failure_keeps_setup_open_for_retry() {
    let mut setup = mock_setup();
    assert!(!setup.begin_launch());
    setup.state.ready = true;
    setup.busy = Some(Task::Repair);
    assert!(!setup.begin_launch());
    setup.busy = None;
    let ready = || deploy::State {
        ready: true,
        ..mock_setup().state
    };
    assert!(setup.begin_launch());
    assert!(!setup.begin_launch());
    assert!(!setup.finish_launch_check(Some(ready()), || anyhow::bail!("模拟启动失败")));
    assert!(setup.failed && setup.message.contains("模拟启动失败"));
    assert!(setup.begin_launch());
    assert!(setup.finish_launch_check(Some(ready()), || Ok(())));
    assert!(!setup.begin_launch());
}

#[test]
fn closing_during_download_revokes_ticket_but_waits_for_cleanup() -> Result<()> {
    let ticket = tempfile::NamedTempFile::new()?;
    let path = ticket.path().to_owned();
    let mut setup = mock_setup();
    assert!(setup.request_close());
    for task in [
        Task::Install,
        Task::Repair,
        Task::Uninstall,
        Task::FullUninstall,
    ] {
        setup.busy = Some(task);
        assert!(!setup.request_close());
        assert!(!setup.close_after_download);
    }
    setup.busy = Some(Task::Download);
    setup.download_ticket = Some(ticket);
    assert!(!setup.request_close());
    assert!(!path.exists() && setup.download_ticket.is_none());
    assert!(!setup.request_close());
    assert!(setup.close_after_download);
    assert!(setup.finish_cancelled_download(Err(std::io::Error::from_raw_os_error(1223).into())));
    assert!(!setup.close_after_download);
    setup.cancel_download();
    assert!(!setup.finish_cancelled_download(Ok(Some("已下载".into()))));
    assert!(setup.message.contains("未找到缓存"));
    setup.request_close();
    assert!(!setup.finish_cancelled_download(Err(anyhow::anyhow!("模拟校验失败"))));
    assert!(setup.failed && setup.message.contains("模拟校验失败"));
    assert!(!setup.close_after_download);
    Ok(())
}

impl Setup {
    fn begin_launch(&mut self) -> bool {
        if self.launching || self.busy.is_some() || !self.state.ready {
            return false;
        }
        self.launching = true;
        true
    }

    fn finish_launch_check(
        &mut self,
        state: Option<deploy::State>,
        start: impl FnOnce() -> Result<()>,
    ) -> bool {
        if !self.launching {
            return false;
        }
        self.launching = false;
        let Some(state) = state else {
            self.failed = true;
            self.message = "启动检查中断，未启动 MiConnect。请重试。".into();
            return false;
        };
        let changed = state.mode != self.state.mode
            || state.root != self.state.root
            || state.account != self.state.account;
        self.state = state;
        if !self.state.ready || changed {
            self.failed = true;
            self.message = "运行时或账号服务状态已变化，未启动 MiConnect。请核对最新状态。".into();
            return false;
        }
        if let Err(error) = start() {
            self.failed = true;
            self.message =
                format!("无法启动 MiConnect，可重新点击启动或检查运行时状态。\n{error:#}");
            return false;
        }
        self.launching = true;
        true
    }

    fn request_close(&mut self) -> bool {
        self.launching = false;
        if self.busy == Some(Task::Download) {
            self.close_after_download = true;
            self.cancel_download();
        }
        self.busy.is_none()
    }

    fn cancel_download(&mut self) {
        self.download_ticket = None;
        self.message = if self.close_after_download {
            "正在取消下载，清理完成后将自动关闭。不会继续安装或修复。"
        } else {
            "正在取消，等待当前网络请求或校验结束。不会继续安装或修复。"
        }
        .into();
    }

    fn finish_cancelled_download(&mut self, result: Result<Option<String>>) -> bool {
        let close = std::mem::take(&mut self.close_after_download);
        self.message = match result {
            Ok(_) if self.cached.is_some() => {
                if self.package.is_none() {
                    self.rejected = false;
                }
                "已取消后续操作。下载已完成，安装包已缓存。".into()
            }
            Ok(_) => "已取消后续操作。下载结束后未找到缓存，请重新检查。".into(),
            Err(e) if deploy::cancelled(&e) => "已取消下载，未继续安装或修复。".into(),
            Err(e) => {
                self.failed = true;
                format!("未继续安装或修复。下载期间发生错误：{e:#}")
            }
        };
        close && !self.failed
    }

    fn run(
        &mut self,
        task: Task,
        after_download: Option<Task>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.busy.is_some() || self.launching {
            return;
        }
        let ticket = if task == Task::Download {
            match tempfile::NamedTempFile::new() {
                Ok(file) => {
                    let path = file.path().to_owned();
                    self.download_ticket = Some(file);
                    Some(path)
                }
                Err(e) => {
                    self.failed = true;
                    self.message = format!("无法准备下载，请检查临时目录：{e}");
                    cx.notify();
                    return;
                }
            }
        } else {
            None
        };
        self.busy = Some(task);
        self.failed = false;
        self.message.clear();
        cx.notify();
        let package = self.package.clone();
        let account = matches!(self.state.account, Account::Missing | Account::Managed);
        let (tx, rx) = async_channel::bounded(1);
        let (progress, updates) = async_channel::bounded(1);
        thread::spawn(move || {
            let result = if let Some(ticket) = ticket {
                after_download
                    .map_or(Ok(()), |next| next.check(&deploy::inspect()))
                    .and_then(|_| deploy::download(&ticket, progress))
                    .map(Some)
            } else if task == Task::FullUninstall {
                uninstall::run(Some(&progress))
                    .map(|removed| (!removed).then(|| "已取消卸载。".to_string()))
            } else {
                deploy::run(task, package.as_deref(), account, Some(&progress)).map(Some)
            };
            if result.is_ok() && matches!(task, Task::Install | Task::Repair) {
                uninstall::register();
            }
            let snapshot = (!matches!(result, Ok(None))).then(|| {
                (
                    deploy::inspect(),
                    deploy::dependency_notes(),
                    deploy::cached_package(),
                )
            });
            let _ = tx.send_blocking((result, snapshot));
        });
        cx.spawn_in(w, async move |this, cx| {
            while let Ok(status) = updates.recv().await {
                let _ = this.update_in(cx, |s, _, cx| {
                    if task != Task::Download || s.download_ticket.is_some() {
                        s.message = status;
                        cx.notify();
                    }
                });
            }
            let (result, snapshot) = rx
                .recv()
                .await
                .unwrap_or_else(|_| (Err(anyhow::anyhow!("维护进程意外退出")), None));
            let _ = this.update_in(cx, |s, w, cx| {
                s.busy = None;
                if let Some(snapshot) = snapshot {
                    (s.state, s.notes, s.cached) = snapshot;
                }
                if task == Task::Download && s.download_ticket.take().is_none() {
                    if s.finish_cancelled_download(result) {
                        cx.quit();
                    } else {
                        cx.notify();
                    }
                    return;
                }
                s.failed = result.as_ref().is_err_and(|e| !deploy::cancelled(e));
                match &result {
                    Err(e) if e.is::<deploy::PackageUnavailable>() => s.rejected = true,
                    Ok(_)
                        if matches!(
                            task,
                            Task::Verify | Task::Download | Task::Install | Task::Repair
                        ) =>
                    {
                        s.rejected = false
                    }
                    _ => {}
                }
                s.message = match result {
                    Ok(None) => {
                        cx.quit();
                        return;
                    }
                    Ok(Some(text)) if task == Task::Download => {
                        s.package = None;
                        if let Some(next) = after_download {
                            if can_continue_download(next, &s.state, s.cached.is_some()) {
                                s.run(next, None, w, cx);
                                return;
                            }
                            s.failed = true;
                            if s.cached.is_none() {
                                "下载后未找到缓存，未继续部署。请检查下载目录或选择本地包。".into()
                            } else {
                                "已缓存安装包，但运行时或账号服务状态已变化。未继续部署，请核对当前状态。".into()
                            }
                        } else {
                            text
                        }
                    }
                    Ok(Some(_)) if task == Task::Verify => {
                        "安装包校验通过。已检查版本、组件清单与签名，未注册服务。".into()
                    }
                    Ok(Some(text)) if task == Task::Status => text
                        .replace("Stopped Manual", "已停止 · 手动")
                        .replace("Running Manual", "运行中 · 手动"),
                    Ok(Some(text)) => text,
                    Err(e) if deploy::cancelled(&e) => "已取消，未执行维护操作。".into(),
                    Err(e) => format!("{e:#}"),
                };
                w.activate_window();
                cx.notify();
            });
        })
        .detach();
    }

    fn action(
        &self,
        task: Task,
        primary: bool,
        download: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let label = match task {
            Task::Install if download => "下载并安装 · 770 MiB",
            Task::Repair if download => "下载并修复 · 770 MiB",
            Task::Verify if self.rejected => "重新校验",
            Task::Uninstall => "仅卸载运行时…",
            Task::FullUninstall => "卸载 MiConnect…",
            _ => task.label(),
        };
        control(label)
            .id(task.label())
            .when(primary, |d| {
                d.bg(rgb(0x0067c0))
                    .text_color(rgb(0xffffff))
                    .hover(|s| s.bg(rgb(0x075aa5)))
            })
            .on_click(cx.listener(move |s, _, w, cx| {
                if download {
                    s.run(Task::Download, Some(task), w, cx);
                } else {
                    s.run(task, None, w, cx);
                }
            }))
    }
}

impl Render for Setup {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let dark = matches!(
            w.appearance(),
            gpui::WindowAppearance::Dark | gpui::WindowAppearance::VibrantDark
        );
        let card = || {
            div()
                .flex_none()
                .flex()
                .flex_col()
                .gap_3()
                .p_4()
                .rounded(px(12.))
                .bg(rgba(if dark { 0xffffff12 } else { 0xffffffaf }))
                .border_1()
                .border_color(rgba(0x88888826))
        };
        let row = || div().flex().items_center().gap_2().flex_wrap();
        let heading = |label: &'static str| {
            div()
                .text_size(px(16.))
                .font_weight(FontWeight::SEMIBOLD)
                .child(label)
        };
        let (title, hint) = match self.state.mode {
            Mode::Fresh => (
                "尚未安装互联运行时",
                "下载或选择小米电脑管家安装包。安装会同步部署小米虚拟驱动，并在 NVIDIA 独显环境应用显卡兼容修正；.NET 仅检测，不自动安装。",
            ),
            Mode::Owned if self.state.store_blocked && Task::Repair.check(&self.state).is_err() => {
                (
                    "旧版运行时需要更新",
                    "为避免拉起应用宝，已暂停启动。请先核对服务配置，再修复运行时。",
                )
            }
            Mode::Owned
                if !self.state.automatic_services.is_empty()
                    && self.state.blocked_services.is_empty() =>
            {
                (
                    if self.state.ready {
                        "自管运行时可启动"
                    } else {
                        "自管运行时暂不可用"
                    },
                    "部分自管服务已改为自动启动，暂不能修复或卸载。请核对配置后点击“检查运行时”。",
                )
            }
            Mode::Owned if self.state.store_blocked => (
                "旧版运行时需要更新",
                "请选用原厂安装包并点击“修复运行时”，移除应用宝组件后再启动互联。",
            ),
            Mode::External if self.state.store_blocked => (
                "外部运行时包含应用宝组件或无法检查",
                "已暂停启动，避免拉起应用宝。请先通过原管理程序移除该运行时，再安装 MiConnect 自管运行时。",
            ),
            Mode::External if !self.state.blocked_services.is_empty() => (
                "外部运行时服务不可用",
                "请通过原管理程序检查服务配置，恢复后点击“检查运行时”。MiConnect 不会修改外部服务。",
            ),
            Mode::Owned if !self.state.blocked_services.is_empty() => (
                "自管运行时服务不可用",
                "请先核对服务启动配置和访问权限，恢复后点击“检查运行时”。MiConnect 不会自动启用被禁用的服务。",
            ),
            Mode::External if self.state.ready => (
                "正在使用已有运行时",
                "当前服务由其他软件管理。可直接双击程序使用，维护工具不会覆盖或卸载它们。",
            ),
            Mode::External => (
                "外部运行时缺少必要文件",
                "请使用原安装程序修复。此处不修改其他软件的服务。",
            ),
            Mode::Owned if self.state.ready => (
                "已安装自管运行时",
                "修复会保留上一版目录并同步补齐小米虚拟驱动与显卡兼容修正。卸载只清理自管服务和清单中未改动的文件，已安装的共享虚拟驱动会保留。",
            ),
            Mode::Owned => (
                "自管运行时需要修复",
                "请选择对应版本的原厂包，再点击修复运行时。",
            ),
            Mode::Conflict => (
                "现有服务或目录冲突",
                "请检查运行时了解服务路径。为避免覆盖其他软件，已停用安装和卸载。",
            ),
        };
        let mut root = div()
            .size_full()
            .font_family("Microsoft YaHei UI")
            .text_size(px(14.))
            .text_color(rgb(if dark { 0xf6f7fa } else { 0x20232a }))
            .id("setup-body")
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap_4()
            .p_6()
            .child(
                div()
                    .text_size(px(25.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("部署与维护"),
            )
            .child(
                card()
                    .child(
                        row()
                            .child(dot(if self.state.ready { 0x20b578 } else { 0xdf9b38 }))
                            .child(heading(title))
                            .child(div().flex_1())
                            .child(format!("已注册 {}/6 项服务", self.state.registered)),
                    )
                    .when_some(self.state.root, |d, path| {
                        d.child(div().text_size(px(12.)).opacity(0.8).child(path))
                    })
                    .when(!self.state.blocked_services.is_empty(), |d| {
                        d.child(format!(
                            "服务已禁用、启动类型异常或无法读取：{}",
                            self.state.blocked_services.join("、")
                        ))
                    })
                    .child(hint),
            );
        if self.launching {
            return root.child(
                card()
                    .child(heading("正在检查启动条件…"))
                    .child("正在核对运行时文件和服务配置。"),
            );
        }
        if let Some(task) = self.busy {
            if task == Task::Download {
                return root.child(
                    card()
                        .child(heading(task.label()))
                        .child(if self.message.is_empty() {
                            "正在连接小米服务器，安装包约 770 MiB。".to_string()
                        } else {
                            self.message.clone()
                        })
                        .when(self.download_ticket.is_some(), |d| {
                            d.child(
                                row().child(control("取消下载").id("cancel-download").on_click(
                                    cx.listener(|s, _, _, cx| {
                                        s.cancel_download();
                                        cx.notify();
                                    }),
                                )),
                            )
                        }),
                );
            }
            let message = if self.message.is_empty() {
                "正在检查服务与安装记录，请稍候。".to_owned()
            } else {
                self.message.clone()
            };
            return root.child(
                card()
                    .child(heading(task.label()))
                    .child(message)
                    .child("操作完成前请勿关闭窗口。"),
            );
        }
        if !self.message.is_empty() {
            root = root.child(
                card()
                    .when(self.failed, |c| c.border_color(rgb(0xd76553)))
                    .child(div().text_size(px(13.)).child(self.message.clone())),
            );
        }
        let cached = &self.cached;
        let has_source = self.package.is_some() || cached.is_some();
        let label = self
            .package
            .as_ref()
            .map(|p| p.display().to_string())
            .unwrap_or_else(|| {
                if let Some(path) = cached {
                    format!("已缓存：{}", path.display())
                } else {
                    "尚未选择安装包，可从小米下载或选择本地 EXE".into()
                }
            });
        let source = card()
            .child(heading("小米电脑管家 6.0.2.47"))
            .when(self.rejected, |c| {
                c.child("当前安装包未通过检查。可重新选择，或在文件恢复后重新校验。")
            })
            .child(div().text_size(px(13.)).opacity(0.8).child(label))
            .child(
                row()
                    .child(
                        control("选择本地包")
                            .id("select-package")
                            .on_click(cx.listener(|s, _, w, cx| {
                                if let Some(path) = rfd::FileDialog::new()
                                    .add_filter("原厂安装包", &["exe"])
                                    .pick_file()
                                {
                                    s.package = Some(path);
                                    s.rejected = false;
                                    s.message.clear();
                                }
                                w.activate_window();
                                cx.notify();
                            })),
                    )
                    .when(has_source, |r| {
                        r.child(self.action(Task::Verify, false, false, cx))
                    })
                    .child(self.action(Task::Download, false, false, cx))
                    .when(self.package.is_some() && cached.is_some(), |r| {
                        r.child(control("改用缓存").id("cache").on_click(cx.listener(
                            |s, _, _, cx| {
                                s.package = None;
                                s.rejected = false;
                                s.message.clear();
                                cx.notify();
                            },
                        )))
                    }),
            )
            .child(match self.state.account {
                Account::Missing if matches!(self.state.mode, Mode::Fresh | Mode::Owned) => {
                    "未检测到小米账号服务，安装或修复时将自动补齐。"
                }
                Account::Missing => "未检测到小米账号服务，请通过原管理程序修复。",
                Account::Managed => "小米账号服务已由 MiConnect 管理。",
                Account::External => "检测到独立小米账号服务，保留原安装，不迁移账号。",
                Account::Conflict => "账号服务已禁用、路径异常或归属冲突，请先修复原服务。",
            });
        if matches!(self.state.mode, Mode::Fresh | Mode::Owned) {
            root = root.child(source);
        }
        let mut commands = row();
        if self.state.ready {
            commands = commands.child(
                control("启动 MiConnect")
                    .id("launch")
                    .bg(rgb(0x0067c0))
                    .text_color(rgb(0xffffff))
                    .on_click(cx.listener(|s, _, w, cx| {
                        if !s.begin_launch() {
                            return;
                        }
                        cx.notify();
                        let (tx, rx) = async_channel::bounded(1);
                        thread::spawn(move || {
                            let _ = tx.send_blocking(deploy::inspect());
                        });
                        cx.spawn_in(w, async move |this, cx| {
                            let state = rx.recv().await.ok();
                            let _ = this.update_in(cx, |s, _, cx| {
                                if s.finish_launch_check(state, || managed::relaunch(None)) {
                                    cx.quit();
                                } else {
                                    cx.notify();
                                }
                            });
                        })
                        .detach();
                    })),
            );
        }
        for task in [Task::Install, Task::Repair] {
            if task.check(&self.state).is_ok() {
                commands = commands.child(self.action(
                    task,
                    !self.state.ready,
                    needs_download(task, has_source, self.rejected),
                    cx,
                ));
            }
        }
        root = root.child(commands.child(self.action(Task::Status, false, false, cx)));
        if !self.notes.is_empty() {
            root = root.child(
                card()
                    .child(heading("可选依赖 · 不影响基础安装"))
                    .children(self.notes.clone()),
            );
        }
        if self.state.mode == Mode::Owned
            && let Err(reason) = Task::Uninstall.check(&self.state)
        {
            root = root.child(
                card()
                    .child(heading("暂不能修复或卸载"))
                    .child(reason.to_string())
                    .child("请核对配置后点击“检查运行时”。"),
            );
        } else if self.state.mode != Mode::Conflict {
            root = root.child(
                card()
                    .child(heading("卸载"))
                    .child(if self.state.mode == Mode::Owned {
                        "仅卸载运行时会保留主程序。完整卸载还会删除当前程序及其系统入口。"
                    } else {
                        "只删除当前程序及其系统入口，不改动其他软件的服务。"
                    })
                    .child(
                        row()
                            .when(self.state.mode == Mode::Owned, |r| {
                                r.child(self.action(Task::Uninstall, false, false, cx))
                            })
                            .child(self.action(Task::FullUninstall, false, false, cx)),
                    ),
            );
        }
        root
    }
}
