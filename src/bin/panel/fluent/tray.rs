use super::*;
use session::{Control, Device, Operation as Op, UtilityOperation as Util};

#[derive(Clone, Default)]
pub(crate) enum Route {
    #[default]
    Home,
    List(Filter),
    Detail(String, Option<Filter>),
}
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Filter {
    All,
    Desktop,
    Mouse,
    Network,
    Ring,
    Cast,
}
use Filter::*;

impl Filter {
    fn title(self) -> &'static str {
        match self {
            All => "融合设备中心",
            Desktop => "妙享桌面",
            Mouse => "键鼠共享",
            Network => "网络协同",
            Ring => "响铃查找",
            Cast => "投屏",
        }
    }
    fn accepts(self, op: Op) -> bool {
        self == All
            || self
                == match op {
                    Op::Desktop | Op::Close => Desktop,
                    Op::Mouse | Op::StopMouse => Mouse,
                    _ => Cast,
                }
    }
    fn utility(self, op: Util) -> bool {
        self == All
            || self
                == match op {
                    Util::Ring | Util::StopRing => Ring,
                    _ => Network,
                }
    }
}

#[derive(Clone, Copy)]
struct Theme(bool);
impl Theme {
    fn muted(self) -> gpui::Rgba {
        rgb(if self.0 { 0xc4c8d0 } else { 0x565d6b })
    }
    fn tile(self) -> gpui::Div {
        div()
            .flex_none()
            .rounded(px(16.))
            .border_1()
            .border_color(rgba(if self.0 { 0xffffff1a } else { 0x23395a10 }))
            .bg(rgba(if self.0 { 0xffffff16 } else { 0xffffffad }))
    }
    fn hover(self) -> gpui::Rgba {
        rgba(if self.0 { 0xffffff28 } else { 0xffffffff })
    }
    fn circle(self, code: &'static str) -> gpui::Div {
        self.tile()
            .size(px(46.))
            .rounded_full()
            .flex()
            .items_center()
            .justify_center()
            .child(glyph(code, 22.))
    }
}
fn screen(kind: &str, large: bool) -> gpui::Div {
    let (w, h) = match kind {
        "平板" => (48., 33.),
        "电视" => (50., 30.),
        "手机" => (21., 40.),
        _ => {
            return icon(if kind == "耳机" {
                "\u{e7f6}"
            } else {
                "\u{e772}"
            });
        }
    };
    let k = if large { 1.55 } else { 1. };
    div()
        .w(px(w * k))
        .h(px(h * k))
        .rounded(px(4. * k))
        .border_color(rgb(0x272a32))
        .border(px(if large { 3. } else { 1.6 }))
        .shadow_sm()
        .bg(linear_gradient(
            160.,
            linear_color_stop(rgb(0x92cfff), 0.),
            linear_color_stop(rgb(0xffe6c6), 1.),
        ))
}
fn only<T>(mut rows: impl Iterator<Item = T>) -> Option<T> {
    let first = rows.next()?;
    rows.next().is_none().then_some(first)
}

fn status(v: &View, d: &Device) -> String {
    let mut text = only(v.controls.links.iter().filter(|l| l.matches(&d.id)))
        .map(|l| l.note.as_str())
        .filter(|s| !matches!(*s, "" | "等待平板事件" | "未连接"))
        .unwrap_or(if d.connected { "在线" } else { "待确认" })
        .to_string();
    if let Some(b @ 0..=100) = d.battery
        && d.connected
    {
        text = format!("{b}%  ·  {text}");
    }
    text
}
pub(super) fn device_hint(d: &Device) -> String {
    let state = if d.connected { "在线" } else { "待确认" };
    match d.battery {
        Some(b @ 0..=100) if d.connected => format!("{b}%"),
        _ => state.into(),
    }
}
fn short_name(d: &Device) -> String {
    d.name
        .rsplit_once('的')
        .map(|(_, model)| model)
        .filter(|s| !s.is_empty())
        .unwrap_or(&d.name)
        .to_owned()
}
fn disabled(v: &View, op: Op) -> bool {
    let key = match op {
        Op::Mirror => "padMirrorClone",
        Op::Extend => "padMirrorExtend",
        Op::Desktop => "smartDesktop",
        Op::Mouse => "padShare",
        _ => return false,
    };
    v.more
        .settings
        .toggles
        .iter()
        .any(|t| !t.enabled && matches!(&t.kind,session::ToggleKind::Feature(k) if k==key))
}

fn detail_device<'a>(v: &'a View, id: &str) -> Result<&'a Device, &'static str> {
    let mut rows = v.devices.iter().filter(|d| d.id.eq_ignore_ascii_case(id));
    let d = rows.next().ok_or("设备已不在列表中，请返回刷新")?;
    if id.is_empty() || rows.next().is_some() {
        return Err("无法唯一识别设备，请返回刷新");
    }
    Ok(d)
}

impl Panel {
    pub(crate) fn can_control(&self, command: &Control) -> bool {
        if !self.view.listening || !self.view.controls.can_confirm(command) {
            return false;
        }
        if self.selection.page != Page::Devices {
            return true;
        }
        only(self.view.devices.iter().filter(|d| match command {
            Control::Run(l, _) => l.matches(&d.id),
            Control::Utility(u, _) => u.matches(&d.id),
            _ => false,
        }))
        .is_some()
    }

    fn route(&mut self, to: Route, cx: &mut Context<Self>) {
        if matches!(to, Route::Home | Route::List(_)) {
            let _ = self.tx.try_send(Msg::SyncDevices);
        }
        self.selection.route = to;
        self.selection.confirm = None;
        cx.notify();
    }
    pub(crate) fn preview_device(&mut self, kind: &str, cx: &mut Context<Self>) {
        if let Some(f) = match kind {
            "check-ring" => Some(Ring),
            "check-desktop" => Some(Desktop),
            "check-cast" => Some(Cast),
            _ => None,
        } {
            self.route(Route::List(f), cx);
            return;
        }
        let next = self
            .view
            .devices
            .iter()
            .find(|d| d.kind == kind)
            .map(|d| Route::Detail(d.id.clone(), None))
            .unwrap_or_default();
        self.route(next, cx);
    }
    fn shortcut(&mut self, f: Filter, cx: &mut Context<Self>) {
        if self.view.listening && matches!(f, Desktop | Mouse) {
            let mut choices = self
                .view
                .controls
                .links
                .iter()
                .filter(|l| l.options().iter().any(|op| f.accepts(*op)));
            if let Some(l) = choices.next()
                && choices.next().is_none()
                && l.requested().is_none()
                && let Some(op) = l
                    .options()
                    .into_iter()
                    .find(|op| f.accepts(*op) && matches!(op, Op::Desktop | Op::Mouse))
                && !disabled(&self.view, op)
                && let Some(d) = only(self.view.devices.iter().filter(|d| l.matches(&d.id)))
                && d.connected
                && self.view.controls.can_confirm(&Control::Run(l.clone(), op))
            {
                if self
                    .cmd
                    .try_send(Action::Control(Control::Run(l.clone(), op)))
                    .is_err()
                {
                    self.view.controls.note = ANSWER_RETRY.into();
                }
                self.route(Route::Detail(d.id.clone(), None), cx);
                return;
            }
        }
        self.route(Route::List(f), cx);
    }
    fn section(&mut self, section: Section, cx: &mut Context<Self>) {
        self.selection.more_section = section;
        self.navigate(Page::More, cx);
    }
    fn home(&self, t: Theme, cx: &mut Context<Self>) -> gpui::Div {
        let v = &self.view;
        let mut buttons = div().flex().gap_3().flex_none();
        for (cast, code, label) in [(true, "\u{e7f4}", "投屏"), (false, "\u{e898}", "互传")] {
            buttons = buttons.child(
                t.tile()
                    .id(label)
                    .flex_1()
                    .h(px(70.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .gap_3()
                    .cursor_pointer()
                    .hover(move |d| d.bg(if cast { t.hover() } else { rgb(0x0755af) }))
                    .when(!cast, |d| {
                        d.bg(linear_gradient(
                            115.,
                            linear_color_stop(rgb(0x1087fa), 0.),
                            linear_color_stop(rgb(0x064cb8), 1.),
                        ))
                        .text_color(rgb(0xffffff))
                        .border_0()
                    })
                    .child(glyph(code, 23.))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(
                                div()
                                    .text_size(px(16.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(label),
                            )
                            .child(
                                div()
                                    .text_size(px(12.))
                                    .when(cast, |s| s.text_color(t.muted()))
                                    .child(if cast {
                                        "平板与电视".to_owned()
                                    } else if !v.tools.incoming.is_empty() {
                                        format!("{} 个待接收", v.tools.incoming.len())
                                    } else if !self.selection.files.is_empty() {
                                        format!("{} 项待发送", self.selection.files.len())
                                    } else {
                                        "拖入文件发送".to_owned()
                                    }),
                            ),
                    )
                    .on_click(cx.listener(move |p, _, _, cx| {
                        if cast {
                            p.route(Route::List(Cast), cx)
                        } else {
                            p.navigate(Page::Share, cx)
                        }
                    })),
            );
        }
        let devices = v.devices.iter().filter(|d| !d.id.is_empty());
        let total = devices.clone().count();
        let online = devices.clone().filter(|d| d.connected).count();
        let mut strip = div().flex().items_center().h(px(100.));
        for (i, d) in devices.take(3).enumerate() {
            let id = d.id.clone();
            strip =
                strip.child(
                    div()
                        .id(("device", i))
                        .flex_1()
                        .min_w(px(0.))
                        .flex()
                        .flex_col()
                        .items_center()
                        .justify_center()
                        .gap_1()
                        .rounded(px(12.))
                        .h(px(96.))
                        .cursor_pointer()
                        .hover(move |s| s.bg(t.hover()))
                        .child(
                            div()
                                .flex()
                                .h(px(44.))
                                .items_center()
                                .child(screen(d.kind, false)),
                        )
                        .child(
                            div()
                                .w_full()
                                .truncate()
                                .text_center()
                                .text_size(px(12.))
                                .child(short_name(d)),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_1()
                                .text_size(px(11.))
                                .text_color(t.muted())
                                .child(dot(if d.connected { 0x16ac78 } else { 0x969ba5 }))
                                .child(device_hint(d)),
                        )
                        .on_click(cx.listener(move |p, _, _, cx| {
                            p.route(Route::Detail(id.clone(), None), cx)
                        })),
                );
        }
        if total == 0 {
            let empty = "未发现设备，请检查设备连接";
            strip = strip
                .gap_2()
                .px_2()
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.))
                        .text_size(px(13.))
                        .text_color(t.muted())
                        .child(device_notice(v, self.busy, true, empty).unwrap_or(empty)),
                )
                .when(!self.busy, |s| {
                    s.child(button("刷新").id("empty-refresh").on_click(cx.listener(
                        |p, _, _, _| {
                            let _ = p.tx.try_send(Msg::Refresh);
                        },
                    )))
                });
        }
        let directory = t
            .tile()
            .flex()
            .flex_col()
            .p_2()
            .child(
                div()
                    .flex()
                    .items_center()
                    .px_2()
                    .h(px(28.))
                    .gap_2()
                    .child(div().font_weight(FontWeight::SEMIBOLD).child("我的设备"))
                    .when(total > 0 && !v.failed && v.cached != Some(true), |row| {
                        row.child(note(format!("{online} 台在线")))
                    })
                    .child(div().flex_1())
                    .child(
                        div()
                            .id("all")
                            .flex()
                            .items_center()
                            .gap_1()
                            .py_1()
                            .cursor_pointer()
                            .text_size(px(12.))
                            .text_color(rgb(if t.0 { 0x99d3ff } else { 0x0058ac }))
                            .hover(|s| s.underline())
                            .child(format!("全部设备 ({total})"))
                            .child(glyph("\u{e76c}", 10.))
                            .on_click(cx.listener(|p, _, _, cx| p.route(Route::List(All), cx))),
                    ),
            )
            .child(strip);
        let mut grid = div().flex().flex_col().gap_3().flex_none();
        let items = [
            ("\u{e8ea}", "妙享桌面", Some(Desktop)),
            ("\u{e701}", "网络协同", Some(Network)),
            ("\u{e765}", "键鼠共享", Some(Mouse)),
            ("\u{e77f}", "剪贴板", None),
            ("\u{e714}", "摄像头", None),
            ("\u{e7f6}", "耳机", None),
            ("\u{e721}", "响铃查找", Some(Ring)),
            ("\u{e772}", "设备协同", None),
        ];
        for chunk in items.chunks(4) {
            let mut row = div().flex();
            for &(code, label, filter) in chunk {
                let active = filter.is_some_and(|f| {
                    v.listening
                        && match f {
                            Ring => v.controls.utilities.iter().any(|u| u.is_active(Util::Ring)),
                            Network => v
                                .controls
                                .utilities
                                .iter()
                                .any(|u| u.is_active(Util::Hotspot)),
                            _ => v
                                .controls
                                .links
                                .iter()
                                .any(|l| l.confirmed_operation().is_some_and(|o| f.accepts(o))),
                        }
                });
                row = row.child(
                    div()
                        .id(label)
                        .flex_1()
                        .flex()
                        .flex_col()
                        .items_center()
                        .gap_1()
                        .rounded(px(12.))
                        .py_1()
                        .cursor_pointer()
                        .hover(move |s| s.bg(t.hover()))
                        .child(
                            t.circle(code)
                                .when(active, |d| d.bg(rgb(0x0964ce)).text_color(rgb(0xffffff)))
                                .when(
                                    label == "设备协同" && v.controls.pad_requests() > 0,
                                    |d| {
                                        d.relative().child(
                                            dot(0x1676f3).absolute().top(px(2.)).right(px(2.)),
                                        )
                                    },
                                ),
                        )
                        .child(div().text_size(px(13.)).child(label))
                        .on_click(cx.listener(move |p, _, _, cx| {
                            if let Some(f) = filter {
                                p.shortcut(f, cx);
                            } else {
                                match label {
                                    "剪贴板" => p.navigate(Page::Clips, cx),
                                    "摄像头" => p.section(Section::Camera, cx),
                                    "耳机" => p.section(Section::Earphones, cx),
                                    _ => p.navigate(Page::Controls, cx),
                                }
                            }
                        })),
                );
            }
            grid = grid.child(row);
        }
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(buttons)
            .child(directory)
            .child(grid)
    }

    fn device_actions(
        &self,
        d: &Device,
        f: Filter,
        t: Theme,
        cx: &mut Context<Self>,
    ) -> (gpui::Div, usize) {
        let inline = f != All;
        if detail_device(&self.view, &d.id).is_err() {
            return (div(), 0);
        }
        let mut group = div()
            .flex()
            .gap_2()
            .flex_none()
            .when(!inline, |g| g.flex_col())
            .when(inline, |g| g.flex_wrap());
        let mut count = 0usize;
        let slot = |code, caption: &'static str| {
            if inline {
                return div()
                    .flex_none()
                    .flex()
                    .justify_center()
                    .items_center()
                    .min_w(px(70.))
                    .px_3()
                    .h(px(34.))
                    .rounded(px(8.))
                    .text_size(px(13.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .bg(rgba(if t.0 { 0x5caaff23 } else { 0x0067c014 }))
                    .text_color(rgb(if t.0 { 0x96d3ff } else { 0x0058ac }))
                    .when(self.view.listening, |s| s.cursor_pointer())
                    .child(caption);
            }
            t.tile()
                .flex()
                .px_3()
                .gap_3()
                .h(px(56.))
                .items_center()
                .when(self.view.listening, |s| s.cursor_pointer())
                .child(icon(code).rounded_full().bg(rgba(0x80808016)))
                .child(div().flex_1().child(caption))
        };
        let hover = if inline { rgba(0x529aff38) } else { t.hover() };
        if let Some(u) = only(
            self.view
                .controls
                .utilities
                .iter()
                .filter(|u| u.matches(&d.id)),
        ) {
            for op in u.options().into_iter().filter(|o| f.utility(*o)) {
                let u = u.clone();
                count += 1;
                let code = if matches!(op, Util::Ring | Util::StopRing) {
                    "\u{ea8f}"
                } else {
                    "\u{e701}"
                };
                let caption = if inline {
                    match op {
                        Util::Ring => "响铃",
                        Util::StopRing => "停止",
                        Util::Hotspot => "连接",
                        Util::StopHotspot => "断开",
                    }
                } else {
                    op.label()
                };
                if !self.view.listening {
                    group = group.child(slot(code, caption).opacity(0.6));
                    continue;
                }
                group = group.child(
                    slot(code, caption)
                        .id(gpui::SharedString::from(format!("{}-{}", op.label(), d.id)))
                        .hover(move |s| s.bg(hover))
                        .on_click(cx.listener(move |p, _, _, cx| {
                            let hint = match op {
                                Util::Hotspot => "将开启手机热点，可能使用移动数据。",
                                Util::Ring => "设备将发出铃声。",
                                _ => "",
                            };
                            p.selection.confirm = Some((
                                format!("对「{}」执行{}？{hint}", u.name, op.label()),
                                Control::Utility(u.clone(), op).into(),
                            ));
                            cx.notify();
                        })),
                );
            }
        }
        if let Some(l) = only(self.view.controls.links.iter().filter(|l| l.matches(&d.id))) {
            if l.requested().is_some() && matches!(f, All | Cast | Mouse) {
                return (
                    group.child(
                        button("查看协同请求")
                            .id(gpui::SharedString::from(format!("request-{}", d.id)))
                            .on_click(cx.listener(|p, _, _, cx| p.navigate(Page::Controls, cx))),
                    ),
                    count + 1,
                );
            }
            for op in l.options().into_iter().filter(|o| f.accepts(*o)) {
                let l = l.clone();
                count += 1;
                let off = disabled(&self.view, op);
                let active = l.confirmed_operation().is_some()
                    && matches!(op, Op::Close | Op::StopMouse | Op::StopCast);
                let code = match op {
                    Op::Mouse | Op::StopMouse => "\u{e765}",
                    Op::Mirror | Op::StopCast => "\u{e7f4}",
                    Op::Extend => "\u{e8a7}",
                    _ => "\u{e8ea}",
                };
                let caption = if !inline {
                    op.label()
                } else if off {
                    match op {
                        Op::Extend => "启用扩展",
                        Op::Mirror => "启用镜像",
                        _ => "去启用",
                    }
                } else {
                    match op {
                        Op::Desktop => "打开",
                        Op::Close => "关闭",
                        Op::Mouse => "共享",
                        Op::Mirror => "镜像",
                        Op::Extend => "扩展",
                        Op::StopMouse | Op::StopCast => "停止",
                    }
                };
                if !self.view.listening {
                    group = group.child(slot(code, caption).opacity(0.6));
                    continue;
                }
                group = group.child(
                    slot(code, caption)
                        .id(gpui::SharedString::from(format!("{}-{}", op.label(), d.id)))
                        .when(off && !inline, |b| {
                            b.child("已关闭  ›").text_color(t.muted())
                        })
                        .when(active, |b| b.bg(rgb(0x126ff1)).text_color(rgb(0xffffff)))
                        .hover(move |b| b.bg(if active { rgb(0x115dda) } else { hover }))
                        .on_click(cx.listener(move |p, _, _, cx| {
                            let command = Control::Run(l.clone(), op);
                            if !p.can_control(&command) {
                                p.view.controls.note = "设备状态已变化，请刷新后重试".into();
                                cx.notify();
                                return;
                            }
                            if off {
                                let _ = p.tx.try_send(Msg::Features(Panel::toggle_group(
                                    &session::ToggleKind::DesktopTaskbar,
                                )));
                            } else if p.cmd.try_send(Action::Control(command)).is_err() {
                                p.view.controls.note = ANSWER_RETRY.into();
                                cx.notify();
                            }
                        })),
                );
            }
        }
        (group, count)
    }

    fn center(&self, t: Theme, cx: &mut Context<Self>) -> gpui::Div {
        if self.selection.confirm.is_some() {
            return self.controls(cx);
        }
        let mut body = div().flex().flex_col().gap_3();
        let v = &self.view;
        match &self.selection.route {
            Route::Home => return self.home(t, cx),
            Route::Detail(id, _) => {
                let d = match detail_device(v, id) {
                    Ok(d) => d,
                    Err(message) => {
                        return body.child(
                            t.tile()
                                .p_4()
                                .flex()
                                .flex_col()
                                .gap_3()
                                .child(message)
                                .child(button("返回设备列表").id("recover-device").on_click(
                                    cx.listener(|p, _, _, cx| {
                                        p.route(Route::List(All), cx);
                                    }),
                                )),
                        );
                    }
                };
                body = body.child(
                    t.tile()
                        .flex()
                        .items_center()
                        .p_4()
                        .gap_3()
                        .child(
                            div()
                                .w(px(80.))
                                .flex_none()
                                .flex()
                                .justify_center()
                                .child(screen(d.kind, true)),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(0.))
                                .flex()
                                .flex_col()
                                .gap_1()
                                .child(note(if d.pinned {
                                    format!("{} · 已置顶", d.kind)
                                } else {
                                    d.kind.to_owned()
                                }))
                                .child(title(d.name.clone()).truncate())
                                .child(
                                    div()
                                        .flex()
                                        .gap_2()
                                        .items_center()
                                        .child(
                                            dot(if d.connected { 0x16ac78 } else { 0x969ba5 })
                                                .flex_none(),
                                        )
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w(px(0.))
                                                .text_size(px(12.))
                                                .text_color(t.muted())
                                                .child(status(v, d)),
                                        ),
                                ),
                        ),
                );
                let (actions, n) = self.device_actions(d, All, t, cx);
                if let Some(u) = only(v.controls.utilities.iter().filter(|u| u.matches(&d.id)))
                    && v.listening
                    && u.has_activity()
                {
                    body = body.child(
                        div()
                            .text_color(t.muted())
                            .text_size(px(12.))
                            .child(u.detail()),
                    );
                }
                if n > 0 {
                    body = body.child(note("设备协同").pl_2()).child(actions);
                } else if v.listening {
                    body = body.child("当前没有可用的协同操作");
                }
            }
            Route::List(f) => {
                let f = *f;
                if f == Cast {
                    body = body.child(
                        t.tile()
                            .id("tv")
                            .flex()
                            .items_center()
                            .p_3()
                            .gap_2()
                            .child(icon("\u{e7f4}"))
                            .child("电视投屏")
                            .cursor_pointer()
                            .hover(move |s| s.bg(t.hover()))
                            .on_click(
                                cx.listener(|p, _, _, cx| p.section(Section::Television, cx)),
                            ),
                    );
                }
                let mut count = 0;
                let mut rows = fluent::card(t.0).flex().flex_col().overflow_hidden();
                for (i, d) in v.devices.iter().enumerate() {
                    let (actions, n) = self.device_actions(d, f, t, cx);
                    if f != All && n == 0 {
                        continue;
                    }
                    let id = d.id.clone();
                    let info = div()
                        .id(("list-row", i))
                        .flex()
                        .when(f != All && n > 1, |r| r.w_full().flex_none())
                        .when(f == All || n <= 1, |r| r.flex_1())
                        .min_w(px(0.))
                        .items_center()
                        .gap_3()
                        .cursor_pointer()
                        .rounded(px(8.))
                        .py_2()
                        .hover(|s| s.bg(rgba(0x80808014)))
                        .child(
                            div()
                                .flex_none()
                                .w(px(52.))
                                .flex()
                                .justify_center()
                                .child(screen(d.kind, false)),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(0.))
                                .flex()
                                .flex_col()
                                .gap_1()
                                .child(
                                    div()
                                        .truncate()
                                        .font_weight(FontWeight::MEDIUM)
                                        .child(d.name.clone()),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .gap_2()
                                        .items_center()
                                        .child(
                                            dot(if d.connected { 0x24b785 } else { 0x969ba5 })
                                                .flex_none(),
                                        )
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w(px(0.))
                                                .truncate()
                                                .text_size(px(12.))
                                                .text_color(t.muted())
                                                .child(status(v, d)),
                                        ),
                                ),
                        )
                        .when(f == All, |r| {
                            r.child(glyph("\u{e76c}", 12.).text_color(t.muted()))
                        })
                        .on_click(cx.listener(move |p, _, _, cx| {
                            p.route(Route::Detail(id.clone(), Some(f)), cx)
                        }));
                    let stacked = f != All && n > 1;
                    rows = rows.child(
                        div()
                            .flex_none()
                            .flex()
                            .gap_2()
                            .px_3()
                            .py_2()
                            .when(count > 0, |r| r.border_t_1().border_color(rgba(0x88888828)))
                            .when(stacked, |r| r.flex_col().pb_3())
                            .when(!stacked, |r| r.items_center())
                            .child(info)
                            .when(f != All, |r| {
                                r.child(actions.when(stacked, |g| g.justify_end()))
                            }),
                    );
                    count += 1;
                }
                if count > 0 {
                    body = body.child(rows);
                }
                if f == All {
                    for (i, name) in v.more.earphones.bluetooth_only().enumerate() {
                        count += 1;
                        body = body.child(
                            t.tile()
                                .id(("buds", i))
                                .p_3()
                                .flex()
                                .gap_2()
                                .items_center()
                                .cursor_pointer()
                                .hover(move |s| s.bg(t.hover()))
                                .child(div().flex_1().min_w(px(0.)).child(identity(
                                    "\u{e7f6}",
                                    name.clone(),
                                    "蓝牙已连接".into(),
                                    self.dark,
                                )))
                                .child(glyph("\u{e76c}", 13.))
                                .on_click(
                                    cx.listener(|p, _, _, cx| p.section(Section::Earphones, cx)),
                                ),
                        );
                    }
                }
                let empty = if f == Cast {
                    "暂无支持投屏的平板"
                } else {
                    "暂无可用设备，请检查连接后刷新"
                };
                if let Some(message) = device_notice(v, self.busy, count == 0, empty) {
                    body = body.child(note(message));
                }
            }
        }
        if !v.listening && v.updated.is_some() {
            body = body.child(
                div()
                    .text_size(px(13.))
                    .text_color(t.muted())
                    .child("共存模式仅供查看，请在独立模式中操作设备。"),
            );
        }
        if v.listening && !matches!(v.controls.note.as_str(), "" | "已订阅状态事件") {
            body = body.child(t.tile().p_3().child(v.controls.note.clone()));
        }
        body
    }

    pub(crate) fn surface(&self, cx: &mut Context<Self>) -> gpui::Div {
        if let Some(page) = self.settings {
            return self.settings_view(page, cx);
        }
        let devices = self.selection.page == Page::Devices;
        let home = devices && matches!(self.selection.route, Route::Home);
        let t = Theme(self.dark);
        let v = &self.view;
        let mut header = div().flex_none().flex().items_center().gap_1().h(px(48.));
        let tool = |code| {
            icon(code)
                .cursor_pointer()
                .rounded_full()
                .hover(move |d| d.bg(t.hover()))
        };
        if home {
            let (status, tint) = if self.busy {
                ("正在刷新…", 0x3484ff)
            } else if v.failed {
                (
                    if v.devices.is_empty() {
                        "连接异常"
                    } else {
                        "刷新失败，显示上次列表"
                    },
                    0xe38039,
                )
            } else if v.stopped > 0 {
                ("部分服务未运行", 0xe38039)
            } else if v.cached == Some(true) {
                ("显示缓存的设备列表", 0x3484ff)
            } else if v.listening {
                ("互联服务运行中", 0x20b578)
            } else if v.updated.is_some() {
                ("共存模式", 0x3484ff)
            } else {
                ("正在连接", 0x999999)
            };

            header = header
                .child(
                    t.circle("\u{e77b}")
                        .size(px(44.))
                        .bg(rgb(0x1676f3))
                        .text_color(rgb(0xffffff)),
                )
                .child(
                    div()
                        .flex_1()
                        .pl_2()
                        .min_w(px(0.))
                        .child(
                            title(
                                v.more
                                    .account
                                    .name
                                    .clone()
                                    .unwrap_or_else(|| "MiConnect".into()),
                            )
                            .truncate(),
                        )
                        .child(
                            div()
                                .flex()
                                .gap_1()
                                .items_center()
                                .text_size(px(12.))
                                .text_color(t.muted())
                                .child(dot(tint))
                                .child(status),
                        ),
                );
        } else {
            let name = match &self.selection.route {
                Route::Home => match self.selection.page {
                    Page::Devices => "MiConnect",
                    Page::Share => "小米互传",
                    Page::Clips => "剪贴板",
                    Page::Controls => "设备协同",
                    Page::More => self.selection.more_section.title(),
                },
                Route::List(f) => f.title(),
                Route::Detail(..) => "设备详情",
            };
            let confirmation = self.selection.confirm.as_ref().map(|(_, cmd)| cmd.clone());
            let answer = self.selection.answer.clone();
            let share = self.selection.share_confirm.clone();
            header = header
                .child(
                    tool("\u{e72b}")
                        .id("back")
                        .on_click(cx.listener(move |p, _, _, cx| {
                            if !p.selection.same_confirmation(confirmation.as_ref()) {
                                return;
                            }
                            if p.selection.answer != answer {
                                return;
                            }
                            if let Some(expected) = &share {
                                if !p.selection.confirming(expected) {
                                    return;
                                }
                                p.selection.share_confirm = None;
                            } else if p.selection.share_confirm.is_some() {
                                return;
                            }
                            if share.is_some() || p.selection.answer.take().is_some() {
                                if p.view.tools.share_note == ANSWER_RETRY {
                                    p.view.tools.share_note.clear();
                                }
                                cx.notify();
                            } else if p.selection.confirm.take().is_some()
                                || p.selection.more_confirm.take().is_some()
                                || p.selection.clip_delete.take().is_some()
                                || p.selection.clip_paste.take().is_some()
                            {
                                cx.notify();
                            } else if p.selection.page != Page::Devices {
                                p.navigate(Page::Devices, cx);
                            } else if let Route::Detail(_, Some(f)) = p.selection.route {
                                p.route(Route::List(f), cx);
                            } else {
                                p.route(Route::Home, cx);
                            }
                        })),
                )
                .child(div().flex_1().child(title(name)));
        }
        if devices && self.busy && !home {
            header = header.child(note("刷新中…"));
        } else if devices && !self.busy {
            header = header.child(tool("\u{e72c}").id("refresh").on_click(cx.listener(
                |p, _, _, _| {
                    let _ = p.tx.try_send(Msg::Refresh);
                },
            )));
        }
        let notices = v.more.notice_count() + v.controls.pad_requests() + v.tools.incoming.len();
        header = header
            .child(
                tool("\u{ea8f}")
                    .relative()
                    .id("notifications")
                    .when(notices > 0, |b| {
                        b.child(dot(0x1676f3).absolute().top(px(5.)).right(px(5.)))
                    })
                    .on_click(cx.listener(|p, _, _, _| {
                        let _ = p.tx.try_send(Msg::OpenMore);
                    })),
            )
            .child(
                tool("\u{e713}")
                    .id("settings")
                    .on_click(cx.listener(|p, _, _, _| {
                        let _ = p.tx.try_send(Msg::Settings);
                    })),
            )
            .child(
                tool("\u{e711}")
                    .id("close")
                    .on_click(cx.listener(|p, _, _, _| {
                        let _ = p.tx.try_send(Msg::Close);
                    })),
            );
        let mut root = base(self.dark)
            .flex_col()
            .p_5()
            .gap(px(if home { 18. } else { 12. }))
            .text_color(rgb(if t.0 { 0xf5f5f5 } else { 0x1e2026 }))
            .on_drop(cx.listener(|p, paths: &gpui::ExternalPaths, _, cx| {
                if !p.selection.picking && matches!(p.selection.page, Page::Devices | Page::Share) {
                    p.drop_files(paths.0.iter().cloned(), cx);
                }
            }))
            .child(header);
        if devices {
            let key = match self.selection.route {
                Route::Home => "tray",
                Route::List(_) => "directory",
                Route::Detail(..) => "detail",
            };
            root = root.child(
                div()
                    .id(key)
                    .flex_1()
                    .min_h(px(0.))
                    .overflow_y_scroll()
                    .child(self.center(t, cx)),
            );
        } else {
            root = root.child(self.tools(cx));
        }
        root
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn device_hint_omits_stale_or_invalid_battery() {
        let mut d = Device {
            name: "我的K50".into(),
            kind: "手机",
            connected: false,
            battery: Some(88),
            id: "id".into(),
            pin_id: String::new(),
            pinned: false,
        };
        assert_eq!(short_name(&d), "K50");
        let mut v = View::default();
        assert!(detail_device(&v, "id").is_err());
        v.devices.push(d.clone());
        assert!(detail_device(&v, "id").is_ok());
        v.devices.push(Device {
            id: "ID".into(),
            ..d.clone()
        });
        assert!(detail_device(&v, "id").is_err());
        assert_eq!(status(&v, &d), "待确认");
        assert_eq!(device_hint(&d), "待确认");
        d.connected = true;
        assert_eq!(device_hint(&d), "88%");
        d.battery = Some(255);
        assert_eq!(device_hint(&d), "在线");
        assert_eq!(status(&v, &d), "在线");
    }
    #[test]
    fn quick_lists_keep_start_and_stop_together() {
        for (filter, start, stop) in [
            (Desktop, Op::Desktop, Op::Close),
            (Mouse, Op::Mouse, Op::StopMouse),
            (Cast, Op::Mirror, Op::StopCast),
            (Cast, Op::Extend, Op::StopCast),
        ] {
            assert!(filter.accepts(start) && filter.accepts(stop));
            assert!(!filter.utility(Util::Ring));
            assert!(All.accepts(start));
        }
        assert!(Ring.utility(Util::StopRing) && Network.utility(Util::Hotspot));
        assert!(!Network.utility(Util::Ring) && !Mouse.accepts(Op::Desktop));
    }
    #[test]
    fn disabled_feature_does_not_hide_disconnect() {
        let mut v = View::default();
        v.more.settings.toggles.push(session::Toggle {
            kind: session::ToggleKind::Feature("padMirrorClone".into()),
            enabled: false,
        });
        assert!(disabled(&v, Op::Mirror));
        assert!(!disabled(&v, Op::StopCast));
        assert!(!disabled(&v, Op::Extend));
    }
}
