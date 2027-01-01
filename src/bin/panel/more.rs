use super::*;
use session::{AccountAction, CastMode, MoreRequest, Section};

impl Selection {
    fn submit_confirmation(&mut self, cmd: &Sender<Action>) {
        if let Some((_, request)) = &self.more_confirm
            && cmd.try_send(Action::More(request.clone())).is_ok()
        {
            self.more_confirm = None;
        }
    }
}

#[test]
fn shortcut_confirmation_is_consumed_only_after_submission() {
    let (cmd, rx) = async_channel::unbounded();
    rx.close();
    let mut selection = Selection {
        more_confirm: Some((
            "修改快捷键？".into(),
            MoreRequest::Shortcut(1, "Ctrl+A".into(), "Alt+B".into()),
        )),
        ..Default::default()
    };
    selection.submit_confirmation(&cmd);
    assert!(selection.more_confirm.is_some());
    let (cmd, rx) = async_channel::unbounded();
    selection.submit_confirmation(&cmd);
    selection.submit_confirmation(&cmd);
    assert!(selection.more_confirm.is_none());
    assert!(
        matches!(rx.try_recv(), Ok(Action::More(MoreRequest::Shortcut(1, old, new))) if old == "Ctrl+A" && new == "Alt+B")
    );
    assert!(rx.is_empty());
}

impl Panel {
    pub(super) fn page_request(&self, section: Section) -> MoreRequest {
        match (section, self.settings) {
            (Section::Settings, Some(SettingsPage::System)) => MoreRequest::ReadSystem,
            (Section::Settings, Some(SettingsPage::Shortcuts)) => MoreRequest::ReadShortcuts,
            _ => MoreRequest::Read(section),
        }
    }

    pub(crate) fn select_more(&mut self, section: Section, cx: &mut Context<Self>) {
        if self.selection.more_section == Section::Television && section != Section::Television {
            let _ = self
                .cmd
                .try_send(Action::More(MoreRequest::CloseCastWindows));
        }
        self.selection.more_section = section;
        self.selection.more_confirm = None;
        self.selection.shortcut = None;
        self.selection.cast_code.clear();
        self.apply_setting(MoreRequest::Read(section), cx);
        cx.notify();
    }

    fn more_action(
        &self,
        text: impl Into<gpui::SharedString>,
        id: impl Into<gpui::ElementId>,
        question: String,
        request: MoreRequest,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        button(text)
            .id(id)
            .on_click(cx.listener(move |p, _, _, cx| {
                p.selection.more_confirm = Some((question.clone(), request.clone()));
                cx.notify();
            }))
    }

    pub(super) fn toggle_group(kind: &session::ToggleKind) -> usize {
        use session::ToggleKind::*;
        match kind {
            Feature(key) => match key.as_str() {
                "miDrop" | "audioShare" | "nfcShareOpenDesktop" => 1,
                "smartDesktop" | "padMirrorClone" | "padMirrorExtend" | "padShare" => 2,
                "earphoneQuickConnect" | "cameraCooperation" | "telephoneCooperation" => 3,
                "lowPowerNotification" | "powerSavingMode" => 4,
                _ => 0,
            },
            AutoCar | PreferLan => 0,
            Handoff | Clipboard | RemoteFiles => 1,
            DesktopTaskbar | HideTitle | PadEdge => 2,
            Notification => 4,
        }
    }

    fn toggle_row(
        &self,
        toggle: &session::Toggle,
        index: usize,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let label = toggle.kind.title();
        let pending = self
            .view
            .more
            .settings
            .pending_toggle
            .as_ref()
            .filter(|p| p.kind == toggle.kind);
        let enabled = pending.unwrap_or(toggle).enabled;
        let status = if pending.is_some() {
            "保存中"
        } else if enabled {
            "已开启"
        } else {
            "已关闭"
        };
        let mut row = div()
            .flex()
            .items_center()
            .gap_2()
            .min_h(px(48.))
            .px_4()
            .py_2()
            .child(div().flex_1().min_w(px(0.)).child(label))
            .child(
                div()
                    .flex_none()
                    .w(px(54.))
                    .flex()
                    .justify_end()
                    .child(note(status)),
            );
        if self.view.listening {
            let toggle = toggle.clone();
            row = row.child(
                div()
                    .id(("switch", index))
                    .when(pending.is_some(), |d| d.opacity(0.65))
                    .flex()
                    .items_center()
                    .w(px(40.))
                    .h(px(21.))
                    .px(px(3.))
                    .rounded_full()
                    .border_1()
                    .border_color(rgb(if enabled { 0x0067c0 } else { 0x888888 }))
                    .bg(gpui::rgba(if enabled { 0x0067c0ff } else { 0x88888814 }))
                    .when(enabled, |d| d.justify_end())
                    .child(
                        dot(if enabled || self.dark {
                            0xffffff
                        } else {
                            0x606060
                        })
                        .size(px(13.)),
                    )
                    .when(pending.is_none(), |d| {
                        d.cursor_pointer().on_click(cx.listener(move |p, _, _, cx| {
                            p.apply_setting(MoreRequest::Toggle(toggle.clone(), !enabled), cx);
                        }))
                    }),
            );
        }
        row
    }

    pub(super) fn apply_setting(&mut self, request: MoreRequest, cx: &mut Context<Self>) -> bool {
        if self.cmd.try_send(Action::More(request)).is_err() {
            self.view.more.note = "未连接到互联服务，设置未提交".into();
            cx.notify();
            return false;
        }
        true
    }

    pub(super) fn more(&self, cx: &mut Context<Self>) -> gpui::Div {
        let state = &self.view.more;
        let section = self.selection.more_section;
        let features = self.settings == Some(SettingsPage::Features);
        let tab = self.selection.feature_tab;
        let mut body = div()
            .id((
                "more-list",
                if features {
                    100 + tab
                } else {
                    self.settings.map_or(section as usize, |p| 10 + p as usize)
                },
            ))
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(0.))
            .overflow_y_scroll()
            .gap_2();
        if let Some((question, _)) = &self.selection.more_confirm {
            let closed = self.cmd.is_closed();
            body =
                body.child(fluent::card(self.dark).p_4().child(question.clone()))
                    .when(closed, |body| {
                        body.child(note("互联已断开，操作未提交。请返回并重新打开 MiConnect。"))
                    })
                    .child(
                        div()
                            .flex()
                            .gap_2()
                            .child(button("返回").id("more-no").on_click(cx.listener(
                                |p, _, _, cx| {
                                    p.selection.more_confirm = None;
                                    cx.notify();
                                },
                            )))
                            .when(!closed, |row| {
                                row.child(button("确认").id("more-yes").on_click(cx.listener(
                                    |p, _, _, cx| {
                                        p.selection.submit_confirmation(&p.cmd);
                                        cx.notify();
                                    },
                                )))
                            }),
                    );
        } else {
            if !features {
                body = body.child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .flex_none()
                        .child(note(match section {
                            Section::Camera => "视频来源",
                            Section::Earphones => "蓝牙与耳机控制",
                            Section::Television => "可用显示设备",
                            Section::Continuity => "设备动态",
                            Section::Account => "登录状态",
                            Section::Settings => match self.settings {
                                Some(SettingsPage::Shortcuts) => "管理键盘组合与冲突",
                                Some(SettingsPage::System) => {
                                    "管理开机启动、右键菜单与 Windows 显示设置"
                                }
                                _ => "选择要启用的跨设备功能",
                            },
                        }))
                        .child(button("刷新").id("more-refresh").on_click(cx.listener(
                            move |p, _, _, cx| {
                                p.apply_setting(p.page_request(section), cx);
                            },
                        ))),
                );
            }
            let status = if section == Section::Settings
                && self.settings == Some(SettingsPage::Features)
                && !state.settings.loaded
                && state.note.is_empty()
            {
                "正在读取功能设置…"
            } else {
                state.note.as_str()
            };
            // Keep a fixed status line so saving a toggle never shifts the controls.
            body = body.child(div().flex_none().h(px(18.)).flex().items_center().child(
                if status.is_empty() {
                    div()
                } else {
                    div()
                        .truncate()
                        .text_size(px(12.))
                        .opacity(0.76)
                        .child(status.to_owned())
                },
            ));
            if !self.view.listening && section != Section::Account {
                body = body.child(note("未连接到互联服务，暂时无法操作").flex_none());
            }
            match section {
                Section::Camera => {
                    if let Some(error) = &state.camera.last_error {
                        body = body.child(note(format!("上次连接失败：{error}")).flex_none());
                    }
                    if state.camera.prompt {
                        body = body.child(note("有应用正在请求协同摄像头").flex_none());
                    }
                    if !state.camera.note.is_empty() {
                        body = body.child(note(state.camera.note.clone()).flex_none());
                    }
                    let mut sources = state.camera.sources.clone();
                    if let Some(selected) = &state.camera.selected
                        && !sources.contains(selected)
                    {
                        sources.push(selected.clone());
                    }
                    for (i, source) in sources.iter().enumerate() {
                        let selected = state.camera.selected.as_ref() == Some(source);
                        let mut row = div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .p_2()
                            .rounded_md()
                            .bg(layer(self.dark))
                            .child(div().flex_1().child(source.label()))
                            .child(note(if selected && state.camera.connected {
                                "已连接"
                            } else if selected && state.camera.last_error.is_some() {
                                "未连接"
                            } else if selected {
                                "等待确认"
                            } else {
                                "可用"
                            }));
                        if self.view.listening && (selected || state.camera.can_select(source)) {
                            row = row.child(self.more_action(
                                if selected { "断开" } else { "连接" },
                                ("camera", i),
                                format!(
                                    "确认{}「{}」？{}",
                                    if selected { "断开" } else { "连接" },
                                    source.label(),
                                    if selected {
                                        ""
                                    } else {
                                        "连接后可供当前视频应用使用。"
                                    }
                                ),
                                MoreRequest::SelectCamera(source.clone(), !selected),
                                cx,
                            ));
                        }
                        body = body.child(row);
                    }
                }
                Section::Television => {
                    if !state.television.note.is_empty() {
                        body = body.child(note(state.television.note.clone()));
                    }
                    if let Some(verify) = &state.television.verification {
                        body = body
                            .child(note(format!(
                                "请输入电视显示的四位数字（剩余 {} 秒）",
                                verify.seconds()
                            )))
                            .child(
                                div()
                                    .text_size(px(24.))
                                    .child("●".repeat(self.selection.cast_code.len())),
                            );
                        let mut keypad = div().flex().flex_wrap().gap_2();
                        for digit in 0..=9u8 {
                            keypad = keypad.child(
                                button(digit.to_string())
                                    .id(("cast-digit", digit as usize))
                                    .on_click(cx.listener(move |p, _, _, cx| {
                                        if p.selection.cast_code.len() < 4 {
                                            p.selection.cast_code.push(char::from(b'0' + digit));
                                            cx.notify();
                                        }
                                    })),
                            );
                        }
                        body = body.child(keypad).child(
                            div()
                                .flex()
                                .gap_2()
                                .child(button("退格").id("cast-digit-back").on_click(cx.listener(
                                    |p, _, _, cx| {
                                        p.selection.cast_code.pop();
                                        cx.notify();
                                    },
                                )))
                                .child({
                                    let verify = verify.clone();
                                    button("验证").id("cast-verify").on_click(cx.listener(
                                        move |p, _, _, cx| {
                                            if p.selection.cast_code.len() == 4 {
                                                let request = MoreRequest::VerifyCast(
                                                    verify.clone(),
                                                    p.selection.cast_code.clone(),
                                                );
                                                if p.apply_setting(request, cx) {
                                                    p.selection.cast_code.clear();
                                                    cx.notify();
                                                }
                                            }
                                        },
                                    ))
                                })
                                .child(self.more_action(
                                    "取消验证",
                                    "cast-verify-cancel",
                                    "确认取消电视验证？".into(),
                                    MoreRequest::CancelVerification(verify.clone()),
                                    cx,
                                )),
                        );
                    } else if let Some(target) = &state.television.picker {
                        body = body
                            .child(note(format!("选择要投到 {} 的窗口", target.name)))
                            .child(
                                div()
                                    .flex()
                                    .gap_2()
                                    .child({
                                        let target = target.clone();
                                        button("刷新窗口").id("cast-windows-refresh").on_click(
                                            cx.listener(move |p, _, _, cx| {
                                                p.apply_setting(
                                                    MoreRequest::CastWindows(target.clone()),
                                                    cx,
                                                );
                                            }),
                                        )
                                    })
                                    .child(button("返回").id("cast-windows-close").on_click(
                                        cx.listener(|p, _, _, cx| {
                                            p.apply_setting(MoreRequest::CloseCastWindows, cx);
                                        }),
                                    )),
                            );
                        for (i, window) in state.television.windows.iter().enumerate() {
                            body = body.child(self.more_action(
                                window.title.clone(),
                                ("cast-window", i),
                                format!("将窗口「{}」投到「{}」？", window.title, target.name),
                                MoreRequest::Cast(
                                    target.clone(),
                                    CastMode::Window,
                                    Some(window.clone()),
                                ),
                                cx,
                            ));
                        }
                    } else {
                        if state.television.devices.is_empty() {
                            body = body.child(note("暂无可用电视，请连接同账号电视并刷新"));
                        }
                        if state.television.cached {
                            body = body.child(note("电视列表尚未更新，请刷新后重试"));
                        }
                        for (i, device) in state.television.devices.iter().enumerate() {
                            body = body.child(div().child(device.name.clone()).child(note(
                                if device.connected {
                                    device.mode.map_or("已连接", |m| m.label())
                                } else {
                                    "未连接"
                                },
                            )));
                            if self.view.listening && state.television.can_cast(device) {
                                let mut row = div().flex().flex_wrap().gap_1();
                                for mode in device.options() {
                                    if mode == CastMode::Window {
                                        let device = device.clone();
                                        row = row.child(
                                            button(mode.label()).id(("cast-pick", i)).on_click(
                                                cx.listener(move |p, _, _, cx| {
                                                    p.apply_setting(
                                                        MoreRequest::CastWindows(device.clone()),
                                                        cx,
                                                    );
                                                }),
                                            ),
                                        );
                                    } else {
                                        row = row.child(self.more_action(
                                            mode.label(),
                                            (mode.label(), i),
                                            format!(
                                                "确认对「{}」执行{}？",
                                                device.name,
                                                mode.label()
                                            ),
                                            MoreRequest::Cast(device.clone(), mode, None),
                                            cx,
                                        ));
                                    }
                                }
                                body = body.child(row);
                            }
                        }
                    }
                }
                Section::Continuity => {
                    body = body.child(note(if state.continuity.phone_ready {
                        "电话协同已就绪"
                    } else {
                        "电话协同尚未初始化，可在互联设置中核对开关"
                    }));
                    for (i, call) in state.continuity.calls.iter().enumerate() {
                        let mut row = div().flex().flex_wrap().gap_2();
                        for action in call.options() {
                            row = row.child(self.more_action(
                                action.label(),
                                (action.label(), i),
                                format!("确认对当前来电执行{}？", action.label()),
                                MoreRequest::Call(call.clone(), action),
                                cx,
                            ));
                        }
                        body = body.child(
                            div()
                                .p_2()
                                .rounded_md()
                                .bg(layer(self.dark))
                                .child(call.name.clone())
                                .child(note(format!(
                                    "{} {}",
                                    if call.answered { "通话中" } else { "来电" },
                                    call.duration
                                )))
                                .child(row),
                        );
                    }
                    for (i, request) in state.continuity.requests.iter().enumerate() {
                        let mut row = div().flex().flex_wrap().gap_1();
                        for action in request.options() {
                            row = row.child(self.more_action(
                                action.label(),
                                (action.label(), i),
                                format!("{} · 确认{}？", request.detail, action.label()),
                                MoreRequest::Notice(request.clone(), action),
                                cx,
                            ));
                        }
                        body = body.child(
                            div()
                                .p_2()
                                .rounded_md()
                                .bg(layer(self.dark))
                                .child(request.title.clone())
                                .child(note(request.detail.clone()))
                                .child(row),
                        );
                    }
                    if let Some((revision, current, total)) = state.continuity.drag {
                        let percent = if total > 0 {
                            (100u128 * current as u128 / total as u128) as u8
                        } else {
                            0
                        };
                        body = body.child(
                            div()
                                .p_2()
                                .rounded_md()
                                .bg(layer(self.dark))
                                .child(format!("平板拖拽传输 · {percent}%"))
                                .child(self.more_action(
                                    "取消拖拽",
                                    "drag-cancel",
                                    "确认取消当前平板拖拽传输？".into(),
                                    MoreRequest::CancelDrag(revision),
                                    cx,
                                )),
                        );
                    }
                    if let Some((current, total)) = state.continuity.clipboard_progress {
                        body = body.child(note(format!(
                            "剪贴板内容接收 {}%",
                            100u128 * current as u128 / total as u128
                        )));
                    }
                    if state.continuity.notices.is_empty() {
                        body = body.child(note("暂无互联通知"));
                    }
                    for (i, notice) in state.continuity.notices.iter().enumerate() {
                        let revision = notice.revision;
                        body = body.child(
                            div()
                                .flex()
                                .items_center()
                                .gap_2()
                                .p_2()
                                .rounded_md()
                                .bg(layer(self.dark))
                                .child(
                                    div()
                                        .flex_1()
                                        .child(notice.title.clone())
                                        .child(note(notice.detail.clone())),
                                )
                                .child(button("关闭").id(("dismiss-notice", i)).on_click(
                                    cx.listener(move |p, _, _, cx| {
                                        p.apply_setting(MoreRequest::DismissNotice(revision), cx);
                                    }),
                                )),
                        );
                    }
                }
                Section::Earphones => {
                    for name in state.earphones.bluetooth_only() {
                        body = body.child(fluent::card(self.dark).p_3().child(fluent::identity(
                            "\u{e7f6}",
                            name.clone(),
                            "Windows 蓝牙已连接 · 暂无小米耳机控制".into(),
                            self.dark,
                        )));
                    }
                    if state.earphones.devices.is_empty() && state.earphones.bluetooth.is_empty() {
                        body =
                            body.child(note("暂无小米耳机，请打开耳机盒或在系统蓝牙中完成配对。"));
                    }
                    for (i, earphone) in state.earphones.devices.iter().enumerate() {
                        let mut row = div().flex().flex_wrap().gap_1();
                        if self.view.listening {
                            for action in earphone.actions().into_iter().filter(|a| {
                                matches!(
                                    a,
                                    session::EarphoneAction::Auto(_)
                                        | session::EarphoneAction::Unpair
                                        | session::EarphoneAction::Noise(_)
                                ) == self.settings.is_some()
                            }) {
                                row = row.child(self.more_action(
                                    action.label(),
                                    (action.label(), i),
                                    format!("对「{}」执行{}？", earphone.name, action.label()),
                                    MoreRequest::Earphone(earphone.clone(), action),
                                    cx,
                                ));
                            }
                        }
                        body = body.child(
                            fluent::card(self.dark)
                                .flex()
                                .flex_col()
                                .gap_2()
                                .p_3()
                                .child(fluent::identity(
                                    "\u{e7f6}",
                                    earphone.name.clone(),
                                    earphone.status().into(),
                                    self.dark,
                                ))
                                .child(note(earphone.battery()).pl_3())
                                .child(row),
                        );
                    }
                }
                Section::Settings => {
                    let page = self.settings;
                    if page == Some(SettingsPage::Shortcuts) {
                        if let Some((id, old, key)) = &state.settings.conflict {
                            body = body.child(self.more_action(
                                "仍要覆盖冲突快捷键",
                                "override-key",
                                format!(
                                    "{} 已被占用，继续可能影响其他功能，仍要设置？",
                                    session::shortcuts::label(key)
                                ),
                                MoreRequest::Override(*id, old.clone(), key.clone()),
                                cx,
                            ));
                        }
                    }
                    if page == Some(SettingsPage::Features) {
                        let mut rows = fluent::card(self.dark).flex().flex_col();
                        let mut empty = true;
                        for (i, toggle) in state
                            .settings
                            .toggles
                            .iter()
                            .enumerate()
                            .filter(|(_, t)| Self::toggle_group(&t.kind) == tab)
                        {
                            rows = rows.child(self.toggle_row(toggle, i, cx).when(!empty, |r| {
                                r.border_t_1().border_color(gpui::rgba(0x88888825))
                            }));
                            empty = false;
                        }
                        if tab == 5 {
                            for (i, choice) in state.settings.choices.iter().enumerate() {
                                let pending = state
                                    .settings
                                    .pending_choice
                                    .as_ref()
                                    .filter(|p| p.kind == choice.kind);
                                let mut options = div()
                                    .flex()
                                    .gap_1()
                                    .p_1()
                                    .rounded(px(9.))
                                    .bg(gpui::rgba(0x80808018));
                                for (value, label) in
                                    choice.kind.options().iter().copied().enumerate()
                                {
                                    let active = pending.unwrap_or(choice).value == value as u8;
                                    let mut segment = div()
                                        .id(("choice", i * 8 + value))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .h(px(30.))
                                        .min_w(px(54.))
                                        .px_2()
                                        .text_size(px(13.))
                                        .rounded(px(6.))
                                        .child(label);
                                    if active {
                                        segment =
                                            segment.bg(rgb(0x0067c0)).text_color(rgb(0xffffff));
                                    } else if self.view.listening && pending.is_none() {
                                        let choice = choice.clone();
                                        segment = segment
                                            .cursor_pointer()
                                            .hover(|s| s.bg(gpui::rgba(0x88888826)))
                                            .on_click(cx.listener(move |p, _, _, cx| {
                                                p.apply_setting(
                                                    MoreRequest::Choice(
                                                        choice.clone(),
                                                        value as u8,
                                                    ),
                                                    cx,
                                                );
                                            }));
                                    } else {
                                        segment = segment.opacity(0.55);
                                    }
                                    options = options.child(segment);
                                }
                                rows = rows.child(
                                    div()
                                        .flex_none()
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .px_4()
                                        .py_2()
                                        .when(!empty, |r| {
                                            r.border_t_1().border_color(gpui::rgba(0x88888825))
                                        })
                                        .child(
                                            div().flex_1().min_w(px(0.)).child(choice.kind.title()),
                                        )
                                        .child(
                                            div()
                                                .flex_none()
                                                .w(px(48.))
                                                .flex()
                                                .justify_end()
                                                .when(pending.is_some(), |slot| {
                                                    slot.child(note("保存中"))
                                                }),
                                        )
                                        .child(options),
                                );
                                empty = false;
                            }
                        }
                        if !empty {
                            body = body.child(rows);
                        } else if state.settings.loaded {
                            body = body.child(
                                fluent::card(self.dark)
                                    .p_4()
                                    .child(note("当前设备未提供这类选项")),
                            );
                        }
                    }
                    if page == Some(SettingsPage::System) {
                        let block = |title: &'static str| {
                            div()
                                .flex()
                                .flex_none()
                                .flex_col()
                                .gap_2()
                                .p_3()
                                .rounded_md()
                                .bg(layer(self.dark))
                                .child(div().font_weight(FontWeight::SEMIBOLD).child(title))
                        };
                        let current = *cx.global::<Appearance>();
                        let mut choices = div().flex().gap_1().flex_wrap();
                        for (mode, label) in [
                            (Appearance::System, "跟随系统"),
                            (Appearance::Light, "浅色"),
                            (Appearance::Dark, "深色"),
                        ] {
                            let option = if mode == current {
                                primary_button(label)
                            } else {
                                button(label)
                            };
                            choices =
                                choices.child(option.id(("appearance", mode as usize)).on_click(
                                    cx.listener(move |p, _, _, cx| {
                                        if mode == *cx.global::<Appearance>() {
                                            return;
                                        }
                                        if mode.save().is_err() {
                                            p.view.more.note = "无法保存外观设置".into();
                                            cx.notify();
                                            return;
                                        }
                                        p.view.more.note.clear();
                                        cx.set_global(mode);
                                        cx.refresh_windows();
                                    }),
                                ));
                        }
                        body = body.child(block("外观").child(choices));
                        let mut group = block("无线连接与地区");
                        group = group.child(note(state.settings.region.clone()).flex_none());
                        let radio_label = |value: Option<bool>| match value {
                            Some(true) => "已开启",
                            Some(false) => "已关闭",
                            None => "尚未读取",
                        };
                        let radio = &state.settings.radio;
                        group = group.child(note(format!(
                            "Wi-Fi {} · 蓝牙 {}",
                            radio_label(radio.wifi),
                            radio_label(radio.bluetooth)
                        )));
                        if !radio.note.is_empty() {
                            group = group.child(note(radio.note.clone()));
                        }
                        let mut radio_row = div().flex().gap_1().flex_wrap();
                        radio_row = radio_row.child(button("重新检查").id("radio-check").on_click(
                            cx.listener(|p, _, _, cx| {
                                p.apply_setting(MoreRequest::ReadRadio, cx);
                            }),
                        ));
                        if self.view.listening
                            && (radio.wifi == Some(false) || radio.bluetooth == Some(false))
                        {
                            radio_row = radio_row.child(self.more_action(
                                "开启蓝牙和 Wi-Fi",
                                "radio-repair",
                                "使用 MiConnect 开启蓝牙和 Wi-Fi？".into(),
                                MoreRequest::RepairRadio,
                                cx,
                            ));
                        }
                        group = group.child(radio_row);
                        body = body.child(group);
                        let mut group = block("文件发送入口");
                        let send_to = &state.settings;
                        let send_state = match send_to.send_to {
                            Some(true) => "已添加",
                            Some(false) => "未添加",
                            None if !send_to.send_to_note.is_empty() => "未读取",
                            None if self.view.listening => "正在读取…",
                            None => "无法读取",
                        };
                        group = group.child(note(format!("「发送到」菜单 · {send_state}")));
                        if !send_to.send_to_note.is_empty() {
                            group = group.child(note(send_to.send_to_note.clone()));
                        }
                        if self.view.listening && !send_to.send_to_blocked {
                            if send_to.send_to == Some(true) {
                                group = group.child(self.more_action(
                                    "从「发送到」菜单移除",
                                    "sendto-remove",
                                    "从当前用户的「发送到」菜单移除 MiConnect？".into(),
                                    MoreRequest::SendTo(false),
                                    cx,
                                ));
                            } else if send_to.send_to == Some(false) {
                                group = group.child(self.more_action(
                                    "添加到「发送到」菜单",
                                    "sendto-add",
                                    "在当前用户的「发送到」菜单添加 MiConnect？".into(),
                                    MoreRequest::SendTo(true),
                                    cx,
                                ));
                            }
                        }
                        use session::shell::SendTo;
                        match state.settings.explorer {
                            Some(status @ (SendTo::Installed | SendTo::Absent)) => {
                                let installed = status == SendTo::Installed;
                                group = group.child(note(if installed {
                                    "经典右键菜单 · 已添加"
                                } else {
                                    "经典右键菜单 · 未添加"
                                }));
                                group = group.child(self.more_action(
                                    if installed {
                                        "移除经典右键菜单"
                                    } else {
                                        "添加经典右键菜单"
                                    },
                                    "explorer-verb",
                                    format!(
                                        "为当前用户{}「通过 MiConnect 发送」经典右键菜单？",
                                        if installed { "移除" } else { "添加" }
                                    ),
                                    MoreRequest::Explorer(!installed),
                                    cx,
                                ));
                            }
                            Some(SendTo::Other) => {
                                group = group
                                    .child(note("经典右键菜单 · 名称已被其他程序占用，未修改"));
                            }
                            None if self.view.listening => {
                                group = group.child(note("经典右键菜单 · 正在读取…"));
                            }
                            None => {
                                group = group.child(note("经典右键菜单 · 无法读取"));
                            }
                        }
                        group = group.child(note(
                            "支持一次发送多个文件；文件较多时建议使用「发送到」菜单。",
                        ));
                        body = body.child(group);
                        let mut group = block("开机启动");
                        let startup = &state.settings;
                        let startup_state = match startup.startup {
                            Some(true) => "已开启",
                            Some(false) => "已关闭",
                            None if !startup.startup_note.is_empty() => "未读取",
                            None if self.view.listening => "正在读取…",
                            None => "无法读取",
                        };
                        group = group.child(note(format!("开机自启 · {startup_state}")));
                        if !startup.startup_note.is_empty() {
                            group = group.child(note(startup.startup_note.clone()));
                        }
                        if self.view.listening && !startup.startup_blocked {
                            if startup.startup == Some(true) {
                                group = group.child(self.more_action(
                                    "关闭开机自启",
                                    "startup-remove",
                                    "关闭 MiConnect 开机自启？".into(),
                                    MoreRequest::Startup(false),
                                    cx,
                                ));
                            } else if startup.startup == Some(false) {
                                group = group.child(self.more_action(
                                    "开启开机自启",
                                    "startup-add",
                                    "开启 MiConnect 开机自启（登录后静默驻留托盘）？".into(),
                                    MoreRequest::Startup(true),
                                    cx,
                                ));
                            }
                        }
                        body = body.child(group);
                        let mut group = block("显示");
                        group =
                            group.child(note("扩展屏的排列与分辨率在 Windows 显示设置中调整。"));
                        group = group.child(self.more_action(
                            "打开 Windows 显示设置",
                            "display-settings",
                            "打开 Windows 显示设置调整扩展屏排列？".into(),
                            MoreRequest::DisplaySettings,
                            cx,
                        ));
                        body = body.child(group);
                        body = body.child(block("维护与卸载")
                            .child(note("修复运行时或仅移除运行环境，请选择「维护运行时」。完整卸载会移除程序及系统入口，但保留个人文件。"))
                            .child(button("维护运行时…").id("maintain-app").on_click(cx.listener(|p, _, _, _| {
                                let _ = p.tx.try_send(Msg::Setup);
                            })))
                            .child(button("卸载 MiConnect…").id("uninstall-app").on_click(cx.listener(|p, _, _, _| {
                                let _ = p.tx.try_send(Msg::Uninstall);
                            }))));
                    }
                    if page == Some(SettingsPage::Shortcuts) {
                        body = body.child(
                            button(if self.clipboard_shortcut.get() {
                                "本次运行 · 关闭剪贴板快捷键唤起"
                            } else {
                                "本次运行 · 允许快捷键打开剪贴板记录"
                            })
                            .id("allow-clipboard-shortcut")
                            .on_click(cx.listener(|p, _, _, cx| {
                                p.clipboard_shortcut.set(!p.clipboard_shortcut.get());
                                cx.notify();
                            })),
                        );
                        let mut system_row = div().flex().gap_1().flex_wrap();
                        if self.view.listening {
                            system_row = system_row.child(self.more_action(
                                "恢复妙享桌面默认快捷键",
                                "reset-desktop-shortcuts",
                                "恢复妙享桌面的全部默认快捷键？".into(),
                                MoreRequest::ResetShortcuts(false),
                                cx,
                            ));
                            system_row = system_row.child(self.more_action(
                                "恢复剪贴板默认快捷键",
                                "reset-clipboard-shortcuts",
                                "恢复剪贴板的全部默认快捷键？".into(),
                                MoreRequest::ResetShortcuts(true),
                                cx,
                            ));
                        }
                        use session::shortcuts::{ACTIONS, MOUSE, label};
                        for (id, title) in ACTIONS {
                            let Some(value) = state.settings.shortcuts.get(&id) else {
                                body = body.child(note(format!("{title} · 正在读取…")));
                                continue;
                            };
                            let Some(old) = value else {
                                body = body.child(note(format!("{title} · 未设置快捷键")));
                                continue;
                            };
                            let mut row = div()
                                .flex()
                                .flex_none()
                                .items_center()
                                .gap_3()
                                .rounded_md()
                                .bg(layer(self.dark))
                                .p_3()
                                .child(div().flex_1().child(title))
                                .child(
                                    note(label(old))
                                        .bg(gpui::rgba(0x88888829))
                                        .rounded_md()
                                        .px_2()
                                        .py_1(),
                                );
                            if self.view.listening {
                                let current = old.clone();
                                row = row.child(
                                    button("编辑").id(("edit-key", id as usize)).on_click(
                                        cx.listener(move |p, _, w, cx| {
                                            let focus = cx.focus_handle();
                                            focus.focus(w, cx);
                                            p.selection.key_focus = Some(focus);
                                            p.selection.shortcut =
                                                Some((id, current.clone(), None));
                                            cx.notify();
                                        }),
                                    ),
                                );
                            }
                            body = body.child(row);
                            if let Some((selected, previous, modifier)) = &self.selection.shortcut
                                && *selected == id
                                && previous == old
                                && self.view.listening
                            {
                                if let Some(focus) = &self.selection.key_focus {
                                    let current = old.clone();
                                    body = body.child(
                                        note("按组合键录入，退格清除，Esc 取消；也可点选下方按钮")
                                            .track_focus(focus)
                                            .on_key_down(cx.listener(
                                                move |p, e: &gpui::KeyDownEvent, _, cx| {
                                                    let mods = &e.keystroke.modifiers;
                                                    let k = e.keystroke.key.to_ascii_uppercase();
                                                    if k == "ESCAPE" {
                                                        p.selection.shortcut = None;
                                                        cx.notify();
                                                        return;
                                                    }
                                                    if mods.platform {
                                                        return;
                                                    }
                                                    let key = match (
                                                        mods.control,
                                                        mods.alt,
                                                        mods.shift,
                                                    ) {
                                                        (false, false, false)
                                                            if k == "BACKSPACE" =>
                                                        {
                                                            String::new()
                                                        }
                                                        (true, false, false) => format!("Ctrl+{k}"),
                                                        (false, true, false) => format!("Alt+{k}"),
                                                        (false, false, true) => {
                                                            format!("Shift+{k}")
                                                        }
                                                        _ => return,
                                                    };
                                                    if !key.is_empty()
                                                        && !(matches!(
                                                            k.as_bytes(),
                                                            [b'A'..=b'Z' | b'0'..=b'9']
                                                        ) || (1..=12)
                                                            .any(|n| k == format!("F{n}")))
                                                    {
                                                        return;
                                                    }
                                                    if key != current {
                                                        p.selection.more_confirm = Some((
                                                            format!(
                                                                "将「{title}」改为 {}？",
                                                                label(&key)
                                                            ),
                                                            MoreRequest::Shortcut(
                                                                id,
                                                                current.clone(),
                                                                key,
                                                            ),
                                                        ));
                                                        cx.stop_propagation();
                                                        cx.notify();
                                                    }
                                                },
                                            )),
                                    );
                                }
                                let mut keys = div().flex().flex_wrap().flex_none().gap_1();
                                for m in ["Ctrl", "Alt", "Shift"] {
                                    keys = keys.child(
                                        button(m)
                                            .id(m)
                                            .when(*modifier == Some(m), |d| {
                                                d.bg(rgb(0x195dd4)).text_color(rgb(0xffffff))
                                            })
                                            .on_click(cx.listener(move |p, _, _, cx| {
                                                if let Some((_, _, choice)) =
                                                    &mut p.selection.shortcut
                                                {
                                                    *choice = Some(m);
                                                }
                                                cx.notify();
                                            })),
                                    );
                                }
                                keys = keys.child(button("收起").id("close-key").on_click(
                                    cx.listener(|p, _, _, cx| {
                                        p.selection.shortcut = None;
                                        cx.notify();
                                    }),
                                ));
                                body = body.child(keys);
                                let mut options: Vec<(String, String)> = Vec::new();
                                if let Some(m) = modifier {
                                    for k in ('A'..='Z')
                                        .chain('0'..='9')
                                        .map(|v| v.to_string())
                                        .chain((1..=12).map(|n| format!("F{n}")))
                                    {
                                        options.push((format!("{m}+{k}"), k));
                                    }
                                }
                                options.extend(MOUSE.map(|(key, name)| (key.into(), name.into())));
                                options.push((String::new(), "清除".into()));
                                let mut picker = div().flex().flex_wrap().flex_none().gap_1();
                                for (i, (key, text)) in options.into_iter().enumerate() {
                                    if &key == old {
                                        continue;
                                    }
                                    picker = picker.child(self.more_action(
                                        text,
                                        ("shortcut-option", i),
                                        format!(
                                            "将「{title}」从 {} 改为 {}？",
                                            label(old),
                                            label(&key)
                                        ),
                                        MoreRequest::Shortcut(id, old.clone(), key),
                                        cx,
                                    ));
                                }
                                body = body.child(picker);
                            }
                        }
                        body = body.child(system_row);
                    }
                }
                Section::Account => {
                    let account = &state.account;
                    body = body.child(fluent::card(self.dark).p_4().child(fluent::identity(
                        "\u{e77b}",
                        account.name.clone().unwrap_or_else(|| "小米账号".into()),
                        account.status.clone(),
                        self.dark,
                    )));
                    if account.busy {
                        body = body.child(note("正在等待小米账号服务响应…"));
                    } else {
                        if account.logged_in.is_none() {
                            body = body.child(self.more_action(
                                "启动小米账号服务",
                                "account-start",
                                "启动小米账号服务以读取登录状态？".into(),
                                MoreRequest::Account(AccountAction::StartBusiness),
                                cx,
                            ));
                        }
                        if account.logged_in != Some(true) {
                            body = body.child(self.more_action(
                                "登录小米账号",
                                "account-login",
                                "将在小米官方登录窗口完成登录。".into(),
                                MoreRequest::Account(AccountAction::Login),
                                cx,
                            ));
                        }
                        if account.logged_in == Some(true) && self.view.listening {
                            body = body.child(self.more_action(
                                "退出小米账号",
                                "account-logout",
                                "退出本机账号会影响同账号设备和互联功能，确认退出？".into(),
                                MoreRequest::Account(AccountAction::Logout(account.clone())),
                                cx,
                            ));
                        }
                        body = body
                            .child(button("管理小米账号").id("account-manage").on_click(
                                cx.listener(|p, _, _, cx| {
                                    p.apply_setting(
                                        MoreRequest::Account(AccountAction::Manage),
                                        cx,
                                    );
                                }),
                            ))
                            .child(button("查看电脑信息").id("computer-info").on_click(
                                cx.listener(|p, _, _, cx| {
                                    p.apply_setting(
                                        MoreRequest::Account(AccountAction::ComputerInfo),
                                        cx,
                                    );
                                }),
                            ));
                    }
                }
            }
        }
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(0.))
            .gap_3()
            .when(features && self.selection.more_confirm.is_none(), |root| {
                let mut tabs = div()
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap_1()
                    .border_b_1()
                    .border_color(gpui::rgba(0x88888830));
                for (idx, label) in [
                    "连接",
                    "文件与接力",
                    "桌面与平板",
                    "通话影音",
                    "通知省电",
                    "投屏布局",
                ]
                .into_iter()
                .enumerate()
                {
                    let selected = idx == tab;
                    tabs = tabs.child(
                        div()
                            .id(("feature-tab", idx))
                            .flex()
                            .flex_col()
                            .items_center()
                            .flex_1()
                            .cursor_pointer()
                            .rounded_t(px(6.))
                            .hover(|d| d.bg(gpui::rgba(0x88888817)))
                            .child(
                                div()
                                    .py_2()
                                    .text_size(px(13.))
                                    .when(selected, |d| d.font_weight(FontWeight::SEMIBOLD))
                                    .when(!selected, |d| d.opacity(0.76))
                                    .child(label),
                            )
                            .child(
                                div()
                                    .h(px(3.))
                                    .w(px(24.))
                                    .rounded_full()
                                    .when(selected, |d| {
                                        d.bg(rgb(if self.dark { 0x75c6ff } else { 0x0067c0 }))
                                    }),
                            )
                            .on_click(cx.listener(move |p, _, _, cx| {
                                p.selection.feature_tab = idx;
                                p.view.more.note.clear();
                                cx.notify();
                            })),
                    );
                }
                root.child(tabs)
            })
            .child(body)
    }
}
