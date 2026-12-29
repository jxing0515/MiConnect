use super::*;
use gpui::{linear_color_stop, linear_gradient, rgba};
use session::{MoreRequest, Section};
mod tray;
pub(crate) use tray::Route;

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum SettingsPage {
    Features,
    Receive,
    Devices,
    System,
    Shortcuts,
    Account,
    Headphones,
}
use SettingsPage::*;

fn device_notice(
    v: &View,
    busy: bool,
    empty: bool,
    fallback: &'static str,
) -> Option<&'static str> {
    if busy {
        Some("正在刷新设备…")
    } else if v.failed && empty {
        Some("无法读取设备，请刷新重试")
    } else if v.failed {
        Some("刷新失败，显示上次的设备列表")
    } else if v.updated.is_none() {
        Some("正在查找设备…")
    } else if v.cached == Some(true) && empty {
        Some("缓存中未找到设备，请刷新")
    } else if v.cached == Some(true) {
        Some("显示缓存的设备列表")
    } else {
        empty.then_some(fallback)
    }
}

#[test]
fn only_fresh_empty_devices_show_the_empty_message() {
    let mut v = View::default();
    let notice = |v: &View, empty| device_notice(v, false, empty, "暂无设备");
    assert_eq!(notice(&v, true), Some("正在查找设备…"));
    v.updated = Some(std::time::Instant::now());
    assert_eq!(notice(&v, true), Some("暂无设备"));
    assert_eq!(notice(&v, false), None);
    v.cached = Some(true);
    assert!(notice(&v, true).unwrap().contains("缓存"));
    v.failed = true;
    assert!(notice(&v, true).unwrap().contains("无法读取"));
    assert!(notice(&v, false).unwrap().contains("上次"));
    assert_eq!(
        device_notice(&v, true, true, "暂无设备"),
        Some("正在刷新设备…")
    );
}

const NAV: [(SettingsPage, &str, &str); 7] = [
    (Features, "\u{e774}", "互联功能"),
    (Devices, "\u{e772}", "设备管理"),
    (Headphones, "\u{e7f6}", "耳机管理"),
    (Receive, "\u{e896}", "文件接收"),
    (Shortcuts, "\u{e765}", "快捷键"),
    (System, "\u{e770}", "系统集成"),
    (Account, "\u{e77b}", "小米账号"),
];

pub(super) fn card(dark: bool) -> gpui::Div {
    div()
        .flex_none()
        .rounded(px(12.))
        .bg(layer(dark))
        .border_1()
        .border_color(rgba(if dark { 0xffffff18 } else { 0x293b560f }))
}
fn title(text: impl Into<gpui::SharedString>) -> gpui::Div {
    div()
        .text_size(px(19.))
        .font_weight(FontWeight::SEMIBOLD)
        .child(text.into())
}
pub(super) fn identity(code: &'static str, name: String, detail: String, dark: bool) -> gpui::Div {
    div()
        .flex_none()
        .flex()
        .items_center()
        .gap_3()
        .child(
            icon(code)
                .flex_none()
                .rounded_full()
                .bg(rgba(0x509dff22))
                .text_color(rgb(if dark { 0x8bccff } else { 0x0067c0 })),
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
                        .font_weight(FontWeight::SEMIBOLD)
                        .truncate()
                        .child(name),
                )
                .when(!detail.is_empty(), |d| d.child(note(detail))),
        )
}
fn icon(code: &'static str) -> gpui::Div {
    div()
        .flex()
        .items_center()
        .justify_center()
        .size(px(36.))
        .rounded(px(6.))
        .child(glyph(code, 17.))
}
fn base(dark: bool) -> gpui::Div {
    div()
        .size_full()
        .flex()
        .font_family("Microsoft YaHei UI")
        .text_size(px(14.))
        .text_color(rgb(if dark { 0xf5f5f5 } else { 0x1b1b1b }))
        .bg(linear_gradient(
            148.,
            linear_color_stop(rgba(if dark { 0x25436455 } else { 0xcde8ff73 }), 0.),
            linear_color_stop(rgba(if dark { 0x1d192849 } else { 0xf6eff957 }), 1.),
        ))
}

impl Selection {
    fn switch_settings(&mut self, current: Option<SettingsPage>, page: SettingsPage) {
        if current == Some(page) {
            return;
        }
        let section = if page == Headphones {
            Section::Earphones
        } else if page == Account {
            Section::Account
        } else {
            Section::Settings
        };
        *self = Selection {
            page: if page == Receive {
                Page::Share
            } else {
                Page::More
            },
            more_section: section,
            feature_tab: self.feature_tab,
            name_editor: self.name_editor.take(),
            ..Default::default()
        };
    }
}

#[test]
fn settings_navigation_preserves_tabs_but_not_cross_page_confirmations() {
    let mut s = Selection::default();
    s.switch_settings(None, Features);
    s.feature_tab = 3;
    s.switch_settings(Some(Features), Receive);
    s.confirm_share(
        "更改范围".into(),
        Request::SetScope(ReceiveScope::Off, ReceiveScope::Account),
    );
    s.switch_settings(Some(Receive), Receive);
    assert!(s.share_confirm.is_some());
    s.switch_settings(Some(Receive), Headphones);
    assert!(s.share_confirm.is_none() && s.more_section == Section::Earphones);
    s.switch_settings(Some(Headphones), Features);
    assert!(s.page == Page::More && s.more_section == Section::Settings);
    assert_eq!(s.feature_tab, 3);
}

impl Panel {
    pub(crate) fn settings_page(&mut self, page: SettingsPage, cx: &mut Context<Self>) {
        if self.selection.picking {
            return;
        }
        if self.settings == Some(Receive) && page != Receive {
            let _ = self.cmd.try_send(Action::Tool(Request::Receiver(false)));
        }
        let entering = self.settings != Some(page);
        self.selection.switch_settings(self.settings, page);
        self.settings = Some(page);
        if page == Receive {
            // Reopening after a queued close must always register the settings window again.
            if entering {
                self.view.tools.receiver_loading = false;
            }
            refresh_receiver(&mut self.view.tools, &self.cmd);
            cx.notify();
            return;
        }
        let failed = match page {
            Devices => {
                !self.busy
                    && self
                        .tx
                        .try_send(if entering {
                            Msg::SyncDevices
                        } else {
                            Msg::RefreshDevices
                        })
                        .is_err()
            }
            _ => self
                .cmd
                .try_send(Action::More(self.page_request(self.selection.more_section)))
                .is_err(),
        };
        if failed {
            self.view.more.note = "未能加载最新设置，请重新连接后刷新。".into();
        }
        cx.notify();
    }

    fn settings_view(&self, page: SettingsPage, cx: &mut Context<Self>) -> gpui::Div {
        let mut nav = div()
            .w(px(200.))
            .bg(rgba(if self.dark { 0x0c111921 } else { 0xffffff26 }))
            .border_r_1()
            .border_color(rgba(0x80808020))
            .flex_none()
            .flex()
            .flex_col()
            .gap_1()
            .p_3()
            .pt_6()
            .child(div().px_3().pb_4().child(title("设置")));
        let mut heading = "";
        for (idx, (item, code, label)) in NAV.into_iter().enumerate() {
            let active = page == item;
            if active {
                heading = label;
            }
            nav = nav.child(
                div()
                    .id(("settings-nav", idx))
                    .flex()
                    .items_center()
                    .h(px(40.))
                    .gap_3()
                    .rounded(px(6.))
                    .cursor_pointer()
                    .hover(|d| d.bg(gpui::rgba(0x88888821)))
                    .when(active, |d| {
                        d.bg(rgba(if self.dark { 0xffffff18 } else { 0x12396910 }))
                            .font_weight(FontWeight::SEMIBOLD)
                    })
                    .child(div().w(px(3.)).h(px(17.)).rounded_full().when(active, |d| {
                        d.bg(rgb(if self.dark { 0x62b7ff } else { 0x0067c0 }))
                    }))
                    .child(glyph(code, 16.))
                    .child(label)
                    .on_click(cx.listener(move |p, _, _, cx| p.settings_page(item, cx))),
            );
        }
        let content = if page == Devices {
            let mut list = div()
                .id("managed-devices")
                .flex_1()
                .min_h(px(0.))
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .gap_2();
            list = list.child(note("置顶的设备会优先显示在托盘面板中。"));
            if self.view.more.pin_busy {
                list = list.child(note("正在核对置顶状态…"));
            }
            if !self.view.more.note.is_empty() {
                list = list.child(note(self.view.more.note.clone()));
            }
            if let Some(message) = device_notice(
                &self.view,
                self.busy,
                self.view.devices.is_empty(),
                "暂无可管理的设备",
            ) {
                list = list.child(card(self.dark).p_3().child(note(message)));
            }
            for (i, d) in self.view.devices.iter().enumerate() {
                let id = d.pin_id.clone();
                let pinned = d.pinned;
                list = list.child(
                    card(self.dark)
                        .flex()
                        .items_center()
                        .p_3()
                        .gap_3()
                        .child(
                            icon(match d.kind {
                                "手机" => "\u{e8ea}",
                                "耳机" => "\u{e7f6}",
                                "平板" => "\u{e70a}",
                                _ => "\u{e772}",
                            })
                            .rounded_full()
                            .bg(gpui::rgba(0x80808018)),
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
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .child(d.name.clone()),
                                )
                                .child(note(format!("{} · {}", d.kind, tray::device_hint(d)))),
                        )
                        .when(
                            self.view.listening && !self.view.more.pin_busy && !id.is_empty(),
                            |row| {
                                row.child(
                                    button(if pinned { "取消置顶" } else { "置顶" })
                                        .id(("pin", i))
                                        .on_click(cx.listener(move |p, _, _, cx| {
                                            if !p.view.listening || p.view.more.pin_busy {
                                                return;
                                            }
                                            if p.apply_setting(
                                                MoreRequest::PinDevice(id.clone(), !pinned),
                                                cx,
                                            ) {
                                                p.view.more.pin_busy = true;
                                                cx.notify();
                                            }
                                        })),
                                )
                            },
                        ),
                );
            }
            div().flex().flex_col().flex_1().min_h(px(0.)).child(list)
        } else {
            self.tools(cx)
        };
        base(self.dark).child(nav).child(
            div()
                .p_6()
                .flex()
                .flex_col()
                .min_w(px(0.))
                .flex_1()
                .gap_4()
                .child(
                    div()
                        .flex_none()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_size(px(24.))
                                .child(heading),
                        )
                        .when(page == Devices && !self.busy, |h| {
                            h.child(
                                button("刷新").id("refresh-devices").on_click(
                                    cx.listener(|p, _, _, cx| p.settings_page(Devices, cx)),
                                ),
                            )
                        })
                        .when(
                            page == Features && self.selection.more_confirm.is_none(),
                            |h| {
                                h.child(button("刷新").id("refresh-features").on_click(
                                    cx.listener(|p, _, _, cx| {
                                        p.apply_setting(MoreRequest::Read(Section::Settings), cx);
                                    }),
                                ))
                            },
                        ),
                )
                .child(content),
        )
    }
}
