use super::*;
use session::{ReceiveScope, Request, Target};
use std::path::PathBuf;
mod fluent;
mod more;
pub(super) use fluent::SettingsPage;
mod name_field;
mod share;

const ANSWER_RETRY: &str = "请求未提交，请重试或返回。";

fn refresh_receiver(tools: &mut session::Tools, cmd: &Sender<Action>) {
    if tools.receiver_loading {
        return;
    }
    if cmd.try_send(Action::Tool(Request::Receiver(true))).is_ok() {
        tools.receiver_loading = true;
        tools.receiver_note.clear();
    } else {
        tools.receiver_note = "刷新请求未提交，请检查连接后重试。".into();
    }
}

#[test]
fn receiver_refresh_skips_duplicates_and_recovers_after_failure() {
    let mut tools = session::Tools::default();
    let (cmd, rx) = async_channel::bounded(1);
    rx.close();
    refresh_receiver(&mut tools, &cmd);
    assert!(!tools.receiver_loading && tools.receiver_note.contains("重试"));
    let (cmd, rx) = async_channel::unbounded();
    refresh_receiver(&mut tools, &cmd);
    refresh_receiver(&mut tools, &cmd);
    assert!(tools.receiver_loading && tools.receiver_note.is_empty());
    assert!(matches!(
        rx.try_recv(),
        Ok(Action::Tool(Request::Receiver(true)))
    ));
    assert!(rx.is_empty());
}
type ShareConfirmation = std::rc::Rc<(String, Request)>;

#[derive(Clone, Copy, PartialEq, Default)]
pub enum Page {
    #[default]
    Devices,
    Share,
    Clips,
    Controls,
    More,
}

#[derive(Default)]
pub struct Selection {
    pub page: Page,
    pub(crate) route: fluent::Route,
    pub picking: bool,
    confirm: Option<(String, std::rc::Rc<session::Control>)>,
    files: Vec<PathBuf>,
    target: Option<Target>,
    answer: Option<(session::Incoming, bool)>,
    clip_delete: Option<session::Clip>,
    clip_paste: Option<session::Clip>,
    share_confirm: Option<ShareConfirmation>,
    pub more_section: session::Section,
    pub(super) feature_tab: usize,
    more_confirm: Option<(String, session::MoreRequest)>,
    name_editor: Option<(String, gpui::Entity<name_field::NameField>)>,
    key_focus: Option<gpui::FocusHandle>,
    shortcut: Option<(u8, String, Option<&'static str>)>,
    cast_code: String,
}
impl Selection {
    fn same_confirmation(&self, expected: Option<&std::rc::Rc<session::Control>>) -> bool {
        match (&self.confirm, expected) {
            (Some((_, active)), Some(expected)) => std::rc::Rc::ptr_eq(active, expected),
            (None, None) => true,
            _ => false,
        }
    }

    fn confirm_share(&mut self, question: String, request: Request) {
        self.share_confirm = Some(std::rc::Rc::new((question, request)));
    }

    fn confirming(&self, expected: &ShareConfirmation) -> bool {
        self.share_confirm
            .as_ref()
            .is_some_and(|active| std::rc::Rc::ptr_eq(active, expected))
    }

    fn submit_share(
        &mut self,
        expected: &ShareConfirmation,
        cmd: &Sender<Action>,
        tools: &mut session::Tools,
    ) {
        if !self.confirming(expected) {
            return;
        }
        if cmd.try_send(Action::Tool(expected.1.clone())).is_err() {
            tools.share_note = ANSWER_RETRY.into();
            return;
        }
        self.share_confirm = None;
        self.name_editor = None;
        if tools.share_note == ANSWER_RETRY {
            tools.share_note.clear();
        }
    }

    fn switch_page(&mut self, page: Page) {
        *self = Self {
            page,
            files: std::mem::take(&mut self.files),
            more_section: self.more_section,
            ..Default::default()
        };
    }

    fn add_files(&mut self, paths: impl Iterator<Item = PathBuf>, online: &[Target]) -> bool {
        let mut seen: std::collections::HashSet<_> = self.files.iter().cloned().collect();
        let mut accepted = false;
        for path in paths.filter(|path| path.is_absolute()) {
            accepted = true;
            if seen.insert(path.clone()) {
                self.files.push(path);
            }
        }
        if accepted {
            // A disconnect may clear the receiver while the native picker is open.
            let recipient = self.target.take();
            self.picked_target(recipient, online);
        }
        accepted
    }

    pub(super) fn dismiss_on_blur(&self) -> bool {
        // External drag starts in another window, before GPUI receives DragEnter.
        !self.picking && self.page != Page::Share
    }
    fn picked_target(&mut self, recipient: Option<Target>, online: &[Target]) {
        self.target = recipient.filter(|to| self.page == Page::Share && online.contains(to));
    }

    fn ready(&self, online: &[Target]) -> bool {
        self.page == Page::Share
            && !self.picking
            && !self.files.is_empty()
            && self.target.as_ref().is_some_and(|to| online.contains(to))
    }
}

#[cfg(test)]
#[test]
fn replaced_control_confirmation_rejects_old_buttons() {
    let mut selection = Selection::default();
    let old = std::rc::Rc::new(session::Control::Read);
    let current = std::rc::Rc::new(session::Control::Read);
    selection.confirm = Some(("确认".into(), current.clone()));
    assert!(!selection.same_confirmation(None));
    assert!(!selection.same_confirmation(Some(&old)));
    assert!(selection.same_confirmation(Some(&current)));
}

#[cfg(test)]
#[test]
fn share_confirmation_preserves_edits_and_rejects_stale_clicks() {
    let mut s = Selection::default();
    let mut tools = session::Tools::default();
    let (cmd, rx) = async_channel::unbounded();
    rx.close();
    s.confirm_share(
        "确认".into(),
        Request::SetReceiverName {
            previous: "电脑".into(),
            requested: "工作电脑".into(),
        },
    );
    let first = s.share_confirm.clone().unwrap();
    s.submit_share(&first, &cmd, &mut tools);
    assert!(s.share_confirm.is_some());
    assert_eq!(tools.share_note, ANSWER_RETRY);
    let (cmd, rx) = async_channel::unbounded();
    s.confirm_share(
        "确认".into(),
        Request::SetScope(ReceiveScope::Off, ReceiveScope::Account),
    );
    let next = s.share_confirm.clone().unwrap();
    s.submit_share(&first, &cmd, &mut tools);
    assert!(rx.is_empty());
    s.submit_share(&next, &cmd, &mut tools);
    s.submit_share(&next, &cmd, &mut tools);
    assert!(s.share_confirm.is_none());
    assert!(tools.share_note.is_empty());
    assert!(matches!(
        rx.try_recv(),
        Ok(Action::Tool(Request::SetScope(
            ReceiveScope::Off,
            ReceiveScope::Account
        )))
    ));
    assert!(rx.is_empty());
}

#[test]
fn navigating_back_keeps_the_draft_but_not_the_receiver() {
    let phone = Target {
        id: 7,
        name: "手机".into(),
    };
    let mut s = Selection {
        page: Page::Share,
        files: vec![r"D:\选中的文件.txt".into()],
        target: Some(phone.clone()),
        ..Default::default()
    };
    s.switch_page(Page::Devices);
    s.switch_page(Page::Share);
    assert_eq!(s.files, [PathBuf::from(r"D:\选中的文件.txt")]);
    let picked = [
        r"D:\选中的文件.txt",
        r"D:\新增.txt",
        "relative.txt",
        r"D:\新增.txt",
    ]
    .map(PathBuf::from);
    assert!(s.add_files(picked.into_iter(), std::slice::from_ref(&phone)));
    assert_eq!(s.files.len(), 2);
    assert_eq!(s.files[1], PathBuf::from(r"D:\新增.txt"));
    assert!(!s.ready(&[phone]));
}

#[cfg(test)]
#[test]
fn share_stays_open_before_drag_and_home_dismisses_normally() {
    let mut s = Selection::default();
    assert!(s.dismiss_on_blur());
    s.page = Page::Share;
    assert!(!s.dismiss_on_blur());
    s.files.push("example.txt".into());
    assert!(!s.dismiss_on_blur());
    s.page = Page::Devices;
    assert!(s.dismiss_on_blur());
    s.picking = true;
    assert!(!s.dismiss_on_blur());
}

#[cfg(test)]
#[test]
fn recipient_first_requires_files_and_a_current_match() {
    let phone = Target {
        id: 7,
        name: "K50".into(),
    };
    let online = std::slice::from_ref(&phone);
    let mut s = Selection {
        page: Page::Share,
        ..Default::default()
    };
    s.picked_target(Some(phone.clone()), online);
    assert!(!s.ready(online));
    s.files.push("test.txt".into());
    assert!(s.ready(online));
    assert!(!s.ready(&[]));
    assert!(!s.ready(&[Target {
        id: 7,
        name: "renamed".into()
    }]));
    s.picking = true;
    assert!(!s.ready(online));
}

#[cfg(test)]
#[test]
fn picker_keeps_files_but_never_redirects_to_a_different_receiver() {
    let phone = Target {
        id: 7,
        name: "测试手机".into(),
    };
    let mut s = Selection {
        page: Page::Share,
        files: vec!["test.txt".into()],
        ..Default::default()
    };
    s.picked_target(Some(phone.clone()), std::slice::from_ref(&phone));
    assert!(s.target.as_ref() == Some(&phone));
    for list in [
        vec![],
        vec![Target {
            id: 8,
            ..phone.clone()
        }],
        vec![Target {
            id: 7,
            name: "changed".into(),
        }],
    ] {
        s.picked_target(Some(phone.clone()), &list);
        assert!(s.target.is_none());
        assert_eq!(s.files.len(), 1);
    }
}

fn layer(dark: bool) -> gpui::Rgba {
    gpui::rgba(if dark { 0xffffff13 } else { 0xffffffbc })
}
fn note(text: impl Into<gpui::SharedString>) -> gpui::Div {
    div().text_size(px(12.)).opacity(0.76).child(text.into())
}
fn button(text: impl Into<gpui::SharedString>) -> gpui::Div {
    button_base(text).hover(|s| s.bg(gpui::rgba(0x8ca5c348)))
}

fn primary_button(text: impl Into<gpui::SharedString>) -> gpui::Div {
    button_base(text)
        .bg(rgb(0x0964ce))
        .text_color(rgb(0xffffff))
        .hover(|s| s.bg(rgb(0x0755af)))
}

fn button_base(text: impl Into<gpui::SharedString>) -> gpui::Div {
    div()
        .flex_none()
        .px_3()
        .py_2()
        .rounded(px(8.))
        .border_1()
        .border_color(gpui::rgba(0x88888844))
        .bg(gpui::rgba(0x8ca5c31c))
        .text_size(px(13.))
        .cursor_pointer()
        .child(text.into())
}
impl Drop for Panel {
    fn drop(&mut self) {
        if let Some(page) = self.settings {
            if page == SettingsPage::Receive {
                let _ = self.cmd.try_send(Action::Tool(Request::Receiver(false)));
            }
            return;
        }
        if self.selection.page == Page::More {
            let _ = self
                .cmd
                .try_send(Action::More(session::MoreRequest::CloseCastWindows));
        }
        if self.selection.page != Page::Devices {
            let _ = self.cmd.try_send(Action::Tool(Request::Close));
        }
    }
}
impl Panel {
    pub(super) fn disconnect(&mut self) {
        self.selection.confirm = None;
        self.selection.answer = None;
        self.selection.target = None;
        self.selection.share_confirm = None;
        self.selection.more_confirm = None;
        self.selection.name_editor = None;
        self.selection.clip_delete = None;
        self.selection.clip_paste = None;
        self.selection.shortcut = None;
        self.selection.cast_code.clear();
        self.paste_target = None;
    }
    pub(super) fn drop_files(
        &mut self,
        paths: impl Iterator<Item = PathBuf>,
        cx: &mut Context<Self>,
    ) {
        if self.selection.add_files(paths, &self.view.tools.targets) {
            self.navigate(Page::Share, cx);
            self.selection.share_confirm = None;
            self.selection.answer = None;
            cx.notify();
        }
    }
    pub(super) fn set_send_files(&mut self, files: Vec<PathBuf>, cx: &mut Context<Self>) {
        self.navigate(Page::Share, cx);
        self.selection.files = files;
        self.selection.name_editor = None;
        self.selection.target = None;
        self.selection.answer = None;
        self.selection.share_confirm = None;
        cx.notify();
    }
    pub fn navigate(&mut self, page: Page, cx: &mut Context<Self>) {
        if self.selection.page == page || self.selection.picking {
            return;
        }
        if self.selection.page == Page::More {
            let _ = self
                .cmd
                .try_send(Action::More(session::MoreRequest::CloseCastWindows));
        }
        self.selection.switch_page(page);
        let request = match page {
            Page::Devices | Page::Controls | Page::More => Request::Close,
            Page::Share => Request::Share,
            Page::Clips => Request::Clipboard,
        };
        let _ = self.cmd.try_send(Action::Tool(request));
        if page == Page::Devices {
            let _ = self.tx.try_send(Msg::SyncDevices);
        }
        if page == Page::Controls {
            let _ = self.cmd.try_send(Action::Control(session::Control::Read));
        }
        if page == Page::More {
            let _ = self.cmd.try_send(Action::More(session::MoreRequest::Read(
                self.selection.more_section,
            )));
        }
        cx.notify();
    }
    fn pick_paths(&mut self, w: &mut Window, cx: &mut Context<Self>, folders: bool) {
        if self.selection.picking {
            return;
        }
        self.selection.picking = true;
        cx.notify();
        let (tx, rx) = async_channel::bounded(1);
        thread::spawn(move || {
            let dialog = rfd::FileDialog::new().set_title(if folders {
                "选择要发送的文件夹"
            } else {
                "选择要发送的文件"
            });
            let picked = if folders {
                dialog.pick_folders()
            } else {
                dialog.pick_files()
            };
            let _ = tx.send_blocking(picked);
        });
        cx.spawn_in(w, async move |this, cx| {
            let picked = rx.recv().await.ok().flatten();
            let _ = this.update_in(cx, |p, w, cx| {
                p.selection.picking = false;
                if let Some(files) = picked {
                    p.drop_files(files.into_iter(), cx);
                }
                w.activate_window();
                cx.notify();
            });
        })
        .detach();
    }
    pub(super) fn check_editor(&mut self, w: &mut Window, cx: &mut Context<Self>) -> bool {
        use gpui::EntityInputHandler;
        let base = std::env::temp_dir();
        let one = base.join("MiConnect-test-A");
        let two = base.join("MiConnect-test-B");
        self.drop_files([one.clone(), one.clone(), two.clone()].into_iter(), cx);
        let merged = self.selection.files == [one, two];
        self.selection.files.clear();
        self.edit_receiver("本机".into(), w, cx);
        let field = self.selection.name_editor.as_ref().unwrap().1.clone();
        field.update(cx, |input, cx| {
            input.replace_text_in_range(None, "A📱B", w, cx);
            input.replace_and_mark_text_in_range(Some(1..3), "拼", Some(1..1), w, cx);
            if input.value().is_some() {
                return false;
            }
            input.replace_text_in_range(None, "手机", w, cx);
            merged && input.value().as_deref() == Some("A手机B")
        })
    }
    fn edit_receiver(&mut self, previous: String, w: &mut Window, cx: &mut Context<Self>) {
        let field = cx.new(|cx| name_field::NameField::new(previous.clone(), cx));
        field.read(cx).focus.clone().focus(w, cx);
        self.selection.name_editor = Some((previous, field));
        cx.notify();
    }
    fn pick_receive_folder(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.selection.picking {
            return;
        }
        let Some(previous) = self.view.tools.download_folder.clone() else {
            return;
        };
        self.selection.picking = true;
        let (tx, rx) = async_channel::bounded(1);
        let initial = previous.clone();
        thread::spawn(move || {
            let picked = rfd::FileDialog::new()
                .set_title("选择互传接收目录")
                .set_directory(initial)
                .pick_folder();
            let _ = tx.send_blocking(picked);
        });
        cx.spawn_in(w, async move |this, cx| {
            let picked = rx.recv().await.ok().flatten();
            let _ = this.update_in(cx, |p, w, cx| {
                p.selection.picking = false;
                if p.view.tools.download_folder.as_deref() != Some(previous.as_str()) {
                    if p.view.tools.download_folder.is_none() {
                        refresh_receiver(&mut p.view.tools, &p.cmd);
                    }
                    if picked.is_some() {
                        p.view.tools.share_note = "接收目录已变化或暂不可用，请重新选择".into();
                    }
                } else if let Some(path) = picked {
                    p.selection.confirm_share(
                        format!("将互传接收目录更改为 {}？", path.display()),
                        Request::SetDownloadFolder(previous, path),
                    );
                }
                w.activate_window();
                cx.notify();
            });
        })
        .detach();
    }
    pub fn tools(&self, cx: &mut Context<Self>) -> gpui::Div {
        if self.selection.page == Page::More {
            return self.more(cx);
        }
        if self.selection.page == Page::Controls {
            return self.controls(cx);
        }
        let t = &self.view.tools;
        let share = self.selection.page == Page::Share;
        let receiver = self.settings == Some(SettingsPage::Receive);
        let mut list = div()
            .id(if self.selection.share_confirm.is_some() {
                "share-confirm"
            } else if self.selection.name_editor.is_some() {
                "receiver-name-editor"
            } else if share && self.selection.answer.is_some() {
                "incoming-confirm"
            } else if share {
                "share-list"
            } else {
                "clips-list"
            })
            .flex_1()
            .min_h(px(0.))
            .flex()
            .flex_col()
            .gap_2()
            .overflow_y_scroll();
        let mut footer = None;
        let mut header = div()
            .flex_none()
            .flex()
            .items_center()
            .justify_between()
            .child(div().font_weight(FontWeight::SEMIBOLD).child(if receiver {
                "接收选项"
            } else if share && self.selection.answer.is_some() {
                "确认文件请求"
            } else if share {
                if self.selection.share_confirm.is_some() {
                    "确认操作"
                } else if t.incoming.iter().any(|item| t.can_answer(item)) {
                    "待接收文件"
                } else {
                    "选择接收设备"
                }
            } else {
                "跨设备历史记录"
            }));
        if receiver && t.receiver_loading {
            header = header.child(note("正在刷新接收设置…"));
        } else if !share && t.clip_loading() {
            header = header.child(note("刷新中…"));
        } else {
            header = header.child(button("刷新").id("refresh-tool").on_click(cx.listener(
                move |p, _, _, cx| {
                    if receiver {
                        refresh_receiver(&mut p.view.tools, &p.cmd);
                        cx.notify();
                        return;
                    }
                    let request = if share {
                        Request::Share
                    } else {
                        Request::Clipboard
                    };
                    if p.cmd.try_send(Action::Tool(request)).is_err() {
                        let t = &mut p.view.tools;
                        let message = if share {
                            &mut t.share_note
                        } else {
                            &mut t.clip_note
                        };
                        *message = "刷新请求未提交，请检查连接后重试。".into();
                        cx.notify();
                    }
                },
            )));
        }
        if share {
            if let Some((original, field)) = &self.selection.name_editor
                && self.selection.share_confirm.is_none()
            {
                if let Some(current) = &t.receiver_name
                    && current != original
                {
                    list = list.child(note(format!(
                        "当前接收名称已变为「{current}」。草稿已保留，请核对后再继续。"
                    )));
                }
                list=list.child(note("输入新的接收名称（1–128 字符），【】表示选区")).child(field.clone())
                    .child(note(t.receiver_note.clone()))
                    .child(div().flex().gap_2().child(button("取消").id("name-back").on_click(cx.listener(|p,_,_,cx|{
                        p.selection.name_editor=None;cx.notify();
                    }))).child(button("下一步").id("name-save").on_click(cx.listener(|p,_,_,cx|{
                        if let Some((_,input))=p.selection.name_editor.clone(){
                            let Some(previous) = p.view.tools.receiver_name.clone() else {
                                p.view.tools.receiver_note="暂时无法核对当前名称，草稿已保留，请刷新。".into();
                                cx.notify();
                                return;
                            };
                            if let Some(requested)=input.read(cx).value().filter(|v|v!=&previous){
                                p.view.tools.receiver_note.clear();
                                p.selection.confirm_share(format!("将接收名称从「{previous}」改为「{requested}」？"),Request::SetReceiverName{previous,requested});
                            }else{p.view.tools.receiver_note="请完成输入并填写不同的有效名称".into();}
                            cx.notify();
                        }
                    }))));
            } else if let Some(expected) = self.selection.share_confirm.clone() {
                let back = expected.clone();
                let action = match &expected.1 {
                    Request::SetReceiverName { .. } => "保存名称",
                    Request::SetDownloadFolder(..) => "更改目录",
                    Request::SetScope(..) => "更改范围",
                    Request::OpenReceived(_) => "打开文件",
                    Request::Cancel(_) => "取消传输",
                    _ => "确认",
                };
                list = list.child(
                    fluent::card(self.dark)
                        .p_4()
                        .flex_none()
                        .child(expected.0.clone()),
                );
                if t.share_note == ANSWER_RETRY {
                    list = list.child(note(ANSWER_RETRY));
                }
                footer = Some(
                    div()
                        .flex()
                        .flex_none()
                        .justify_end()
                        .pt_3()
                        .gap_2()
                        .child(
                            button(if self.selection.name_editor.is_some() {
                                "继续编辑"
                            } else {
                                "返回"
                            })
                            .id("share-confirm-back")
                            .on_click(cx.listener(
                                move |p, _, w, cx| {
                                    if !p.selection.confirming(&back) {
                                        return;
                                    }
                                    p.selection.share_confirm = None;
                                    if p.view.tools.share_note == ANSWER_RETRY {
                                        p.view.tools.share_note.clear();
                                    }
                                    if let Some((_, field)) = &p.selection.name_editor {
                                        field.read(cx).focus.clone().focus(w, cx);
                                    }
                                    cx.notify();
                                },
                            )),
                        )
                        .child(primary_button(action).id("share-confirm-yes").on_click(
                            cx.listener(move |p, _, _, cx| {
                                p.selection
                                    .submit_share(&expected, &p.cmd, &mut p.view.tools);
                                cx.notify();
                            }),
                        )),
                );
            } else if receiver {
                if t.receiver_name.is_none()
                    && t.receive_scope.is_none()
                    && t.download_folder.is_none()
                    && t.receiver_note.is_empty()
                    && !t.receiver_loading
                {
                    list = list.child(fluent::card(self.dark).p_4().child(fluent::identity(
                        "\u{e896}",
                        "等待接收信息".into(),
                        "若长时间没有显示，请点击刷新。".into(),
                        self.dark,
                    )));
                }
                if !t.share_note.is_empty() {
                    list = list.child(note(t.share_note.clone()));
                }
                if !t.receiver_note.is_empty() {
                    list = list.child(note(t.receiver_note.clone()).flex_none());
                }
                if let Some(name) = t.receiver_name.clone() {
                    let mut row = fluent::card(self.dark)
                        .p_4()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(div().flex_1().min_w(px(0.)).child(fluent::identity(
                            "\u{e770}",
                            "接收名称".into(),
                            name.clone(),
                            self.dark,
                        )));
                    let previous = name.clone();
                    row = row.child(button("自定义").id("receiver-custom").on_click(
                        cx.listener(move |p, _, w, cx| p.edit_receiver(previous.clone(), w, cx)),
                    ));
                    if std::env::var("COMPUTERNAME").is_ok() {
                        let current = name.clone();
                        row = row.child(
                            button("使用电脑名").id("receiver-computer-name").on_click(
                                cx.listener(move |p, _, _, cx| {
                                    let Ok(computer) = std::env::var("COMPUTERNAME") else {
                                        return;
                                    };
                                    let computer = computer.trim().to_owned();
                                    if computer.is_empty()
                                        || p.view.tools.receiver_name.as_deref()
                                            == Some(computer.as_str())
                                    {
                                        p.view.tools.receiver_note =
                                            "电脑名称为空或与当前接收名称相同".into();
                                    } else {
                                        p.selection.confirm_share(
                                            format!(
                                                "将本机小米互传接收名称从“{current}”改为电脑名“{computer}”？"
                                            ),
                                            Request::SetReceiverName { previous:current.clone(), requested:computer },
                                        );
                                    }
                                    cx.notify();
                                }),
                            ),
                        );
                    }
                    list = list.child(row);
                }
                if let Some(current) = t.receive_scope {
                    let mut ranges = div().flex().gap_1().flex_wrap().flex_none();
                    for scope in [
                        ReceiveScope::Off,
                        ReceiveScope::Account,
                        ReceiveScope::Everyone,
                    ] {
                        if current == scope {
                            ranges = ranges.child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .px_3()
                                    .py_2()
                                    .rounded(px(8.))
                                    .text_size(px(13.))
                                    .bg(rgb(0x0067c0))
                                    .text_color(rgb(0xffffff))
                                    .child(glyph("\u{e73e}", 14.))
                                    .child(scope.label()),
                            );
                        } else {
                            ranges =
                                ranges.child(button(scope.label()).id(scope.label()).on_click(
                                    cx.listener(move |p, _, _, cx| {
                                        let hint = if scope == ReceiveScope::Everyone {
                                            "附近设备可发现本机并请求发送文件。"
                                        } else {
                                            "将立即更改本机互传接收范围。"
                                        };
                                        p.selection.confirm_share(
                                            format!("切换接收范围为「{}」？{hint}", scope.label()),
                                            Request::SetScope(current, scope),
                                        );
                                        cx.notify();
                                    }),
                                ));
                        }
                    }
                    list = list.child(
                        fluent::card(self.dark)
                            .p_4()
                            .flex()
                            .flex_col()
                            .gap_3()
                            .child(fluent::identity(
                                "\u{e716}",
                                "接收范围".into(),
                                "选择哪些设备可以向这台电脑发送文件".into(),
                                self.dark,
                            ))
                            .child(ranges),
                    );
                }
                if let Some(folder) = &t.download_folder {
                    list = list.child(
                        fluent::card(self.dark)
                            .p_4()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(div().flex_1().min_w(px(0.)).child(fluent::identity(
                                "\u{e8b7}",
                                "接收目录".into(),
                                folder.clone(),
                                self.dark,
                            )))
                            .child(
                                button("更改").id("change-download-folder").on_click(
                                    cx.listener(|p, _, w, cx| p.pick_receive_folder(w, cx)),
                                ),
                            )
                            .child(button("打开").id("download-folder").on_click(cx.listener(
                                |p, _, _, _| {
                                    let _ =
                                        p.cmd.try_send(Action::Tool(Request::OpenDownloadFolder));
                                },
                            ))),
                    );
                }
            } else if let Some((item, accept)) = &self.selection.answer {
                let action = if *accept { "接收" } else { "拒绝" };
                let current = t.can_answer(item);
                list = list.child(fluent::card(self.dark).flex_none().p_3().child(
                    fluent::identity(
                        if *accept { "\u{e896}" } else { "\u{e711}" },
                        format!("{} · {} 个文件", item.sender, item.count),
                        if !current {
                            "请求已失效，请返回查看最新请求。".into()
                        } else if *accept {
                            "请确认发送方和文件名，只接收可信文件。".into()
                        } else {
                            "拒绝后，发送方需要重新发起传输。".into()
                        },
                        self.dark,
                    ),
                ));
                for name in &item.files {
                    list = list.child(note(name.clone()).flex_none())
                }
                if item.count as usize > item.files.len() {
                    list = list.child(note(format!(
                        "还有 {} 个文件未列出",
                        item.count as usize - item.files.len()
                    )))
                }
                if current && t.share_note == ANSWER_RETRY {
                    list = list.child(note(ANSWER_RETRY));
                }
                let expected = (item.clone(), *accept);
                let back = expected.clone();
                footer = Some(
                    div()
                        .flex()
                        .gap_2()
                        .justify_end()
                        .pt_3()
                        .flex_none()
                        .child(
                            button("返回")
                                .id("no")
                                .on_click(cx.listener(move |p, _, _, cx| {
                                    if p.selection.answer.as_ref() != Some(&back) {
                                        return;
                                    }
                                    p.selection.answer = None;
                                    if p.view.tools.share_note == ANSWER_RETRY {
                                        p.view.tools.share_note.clear();
                                    }
                                    cx.notify()
                                })),
                        )
                        .when(current, |row| {
                            row.child(primary_button(format!("确认{action}")).id("yes").on_click(
                                cx.listener(move |p, _, _, cx| {
                                    let tools = &mut p.view.tools;
                                    if p.selection.answer.as_ref() != Some(&expected)
                                        || !tools.can_answer(&expected.0)
                                    {
                                        return;
                                    }
                                    if p.cmd
                                        .try_send(Action::Tool(Request::Answer(
                                            expected.0.clone(),
                                            expected.1,
                                        )))
                                        .is_err()
                                    {
                                        tools.share_note = ANSWER_RETRY.into();
                                    } else {
                                        tools.incoming.retain(|q| q != &expected.0);
                                        tools.share_note = format!("正在提交{action}请求…");
                                        p.selection.answer = None;
                                    }
                                    cx.notify()
                                }),
                            ))
                        }),
                );
            } else {
                footer = Some(self.send_bar(cx));
                if !t.preparing_send && !t.share_note.is_empty() {
                    list = list.child(note(t.share_note.clone()).flex_none())
                }
                let mut has_incoming = false;
                for (i, item) in t.incoming.iter().enumerate() {
                    if !t.can_answer(item) {
                        continue;
                    }
                    has_incoming = true;
                    let mut options = fluent::card(self.dark)
                        .flex()
                        .items_center()
                        .gap_2()
                        .p_3()
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(0.))
                                .child(
                                    div()
                                        .truncate()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .child(item.sender.clone()),
                                )
                                .child(note(format!("{} 个文件", item.count))),
                        );
                    for (accept, id, label) in [(true, "accept", "接收"), (false, "reject", "拒绝")]
                    {
                        let incoming = item.clone();
                        options = options.child(
                            (if accept {
                                primary_button(label)
                            } else {
                                button(label)
                            })
                            .id((id, i))
                            .on_click(cx.listener(
                                move |p, _, _, cx| {
                                    if !p.view.tools.can_answer(&incoming) {
                                        return;
                                    }
                                    p.selection.answer = Some((incoming.clone(), accept));
                                    cx.notify();
                                },
                            )),
                        );
                    }
                    list = list.child(options);
                }
                list = list
                    .when(has_incoming, |l| {
                        l.child(
                            div()
                                .pt_2()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child("选择接收设备"),
                        )
                    })
                    .child(self.recipient_list(cx))
                    .child(self.payload_card(cx));
                if let Some(received) = t
                    .received
                    .clone()
                    .filter(|row| row.at.elapsed() < std::time::Duration::from_secs(600))
                {
                    list = list.child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .flex_none()
                            .child(note(format!("最近收到：{}", received.name)).flex_1().truncate())
                            .child(button("查看文件").id("open-received").on_click(cx.listener(
                                move |p, _, _, cx| {
                                    p.selection.confirm_share(
                                        format!(
                                            "打开收到的文件“{}”？小米互传将调用系统关联的应用，请确认来源可信。",
                                            received.name
                                        ),
                                        Request::OpenReceived(received.clone()),
                                    );
                                    cx.notify();
                                },
                            ))),
                    );
                }
                if !t.tasks.is_empty() {
                    list = list.child(note(format!("传输任务  {}", t.tasks.len())).flex_none());
                }
                for (i, task) in t.tasks.iter().enumerate() {
                    let mut row = div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .flex_none()
                        .p_2()
                        .rounded_md()
                        .bg(layer(self.dark));
                    let mut heading = div()
                        .flex()
                        .gap_2()
                        .items_center()
                        .child(div().flex_1().child(task.label.clone()));
                    if task.can_cancel() {
                        let task = task.clone();
                        heading =
                            heading.child(button("取消").id(("cancel-transfer", i)).on_click(
                                cx.listener(move |p, _, _, cx| {
                                    p.selection.confirm_share(
                                        format!("取消此传输？{}", task.label),
                                        Request::Cancel(task.clone()),
                                    );
                                    cx.notify();
                                }),
                            ));
                    } else if task.removable() {
                        let selected = task.clone();
                        heading =
                            heading.child(button("移除记录").id(("hide-transfer", i)).on_click(
                                cx.listener(move |p, _, _, _| {
                                    let _ = p.cmd.try_send(Action::Tool(Request::HideTask(
                                        selected.clone(),
                                    )));
                                }),
                            ));
                    } else if task.cancelling {
                        heading = heading.child(note("取消中…"));
                    } else if task.active {
                        row = row.child(note("无法唯一识别此任务，暂不能取消"));
                    }
                    row = row.child(heading);
                    if let (Some((current, total)), Some(percent)) = (task.progress, task.percent())
                    {
                        let mib = 1024.0 * 1024.0;
                        row = row
                            .child(note(format!(
                                "{percent}% · {:.2} / {:.2} MiB",
                                current as f64 / mib,
                                total as f64 / mib
                            )))
                            .child(
                                div()
                                    .h(px(4.))
                                    .w_full()
                                    .rounded_full()
                                    .bg(rgb(0xe4ebf4))
                                    .child(
                                        div()
                                            .h_full()
                                            .rounded_full()
                                            .w(gpui::relative(percent as f32 / 100.))
                                            .bg(rgb(0x326bcb)),
                                    ),
                            );
                    }
                    list = list.child(row);
                }
            }
        } else if let Some(item) = self
            .selection
            .clip_paste
            .clone()
            .or_else(|| self.selection.clip_delete.clone())
        {
            let paste = self.selection.clip_paste.is_some();
            let target = self.paste_target.clone();
            let current = t.can_use_clip(&item) && (!paste || target.is_some());
            let question = if !current {
                "记录或目标已变化，请返回重新选择。".into()
            } else if let Some(window) = target.as_ref().filter(|_| paste) {
                format!(
                    "粘贴到「{}」的当前输入位置？请核对窗口和光标。",
                    window.title()
                )
            } else {
                "从原设备的剪贴板历史中删除这条记录？".into()
            };
            list = list
                .child(fluent::card(self.dark).p_3().child(fluent::identity(
                    "\u{e77f}",
                    item.source.clone(),
                    item.preview.clone(),
                    self.dark,
                )))
                .child(note(question));
            if current && t.clip_note == ANSWER_RETRY {
                list = list.child(note(ANSWER_RETRY));
            }
            footer = Some(
                div()
                    .flex_none()
                    .flex()
                    .gap_2()
                    .justify_end()
                    .pt_3()
                    .child(
                        button("返回")
                            .id("clip-back")
                            .on_click(cx.listener(|p, _, _, cx| {
                                p.selection.clip_paste = None;
                                p.selection.clip_delete = None;
                                if p.view.tools.clip_note == ANSWER_RETRY {
                                    p.view.tools.clip_note.clear();
                                }
                                cx.notify();
                            })),
                    )
                    .when(current, |row| {
                        row.child(
                            button(if paste {
                                "确认粘贴"
                            } else {
                                "确认删除"
                            })
                            .id("clip-confirm")
                            .on_click(cx.listener(
                                move |p, _, _, cx| {
                                    let selected = if paste {
                                        &mut p.selection.clip_paste
                                    } else {
                                        &mut p.selection.clip_delete
                                    };
                                    let tools = &mut p.view.tools;
                                    if selected.as_ref() != Some(&item)
                                        || !tools.can_use_clip(&item)
                                    {
                                        return;
                                    }
                                    if p.cmd.is_closed() {
                                        tools.clip_note = ANSWER_RETRY.into();
                                        cx.notify();
                                        return;
                                    }
                                    let request = if paste {
                                        let Some(window) = target.as_ref().filter(|w| {
                                            p.paste_target.as_ref() == Some(*w) && w.activate()
                                        }) else {
                                            *selected = None;
                                            tools.clip_note =
                                                "目标窗口已变化或无法激活，未粘贴".into();
                                            cx.notify();
                                            return;
                                        };
                                        Request::Paste(item.clone(), window.clone(), Instant::now())
                                    } else {
                                        Request::DeleteClip(item.clone())
                                    };
                                    if p.cmd.try_send(Action::Tool(request)).is_ok() {
                                        *selected = None;
                                        if paste {
                                            let _ = p.tx.try_send(Msg::Close);
                                        } else {
                                            tools.clip_note = "正在请求删除…".into();
                                        }
                                    } else {
                                        tools.clip_note = ANSWER_RETRY.into();
                                    }
                                    cx.notify();
                                },
                            )),
                        )
                    }),
            );
        } else {
            if t.clips.is_empty() {
                list = list.child(fluent::card(self.dark).p_4().child(fluent::identity(
                    "\u{e77f}",
                    t.clip_heading().into(),
                    t.clip_note.clone(),
                    self.dark,
                )));
            } else if !t.clip_note.is_empty() {
                list = list.child(note(t.clip_note.clone()).flex_none());
            }
            if self.view.listening && !t.clip_open && !t.clip_loading() {
                list = list.child(button("打开互联功能设置").id("clip-settings").on_click(
                    cx.listener(|p, _, _, _| {
                        let _ = p.tx.try_send(Msg::Features(Panel::toggle_group(
                            &session::ToggleKind::Clipboard,
                        )));
                    }),
                ));
            }
            if self.paste_target.is_none() && !t.clips.is_empty() {
                list = list.child(note("未识别目标窗口，可先复制再手动粘贴。"));
            }
            for (i, item) in t.clips.iter().enumerate() {
                let entry = item.clone();
                let remove = item.clone();
                let paste = item.clone();
                list = list.child(
                    fluent::card(self.dark)
                        .flex()
                        .flex_col()
                        .p_3()
                        .gap_2()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_2()
                                .when(item.image.is_some(), |row| {
                                    row.child(
                                        gpui::img(item.image.as_ref().unwrap().clone())
                                            .size(px(40.)),
                                    )
                                })
                                .when(item.image.is_none() && !item.icons.is_empty(), |row| {
                                    row.child(note(item.icons.join("")).max_w(px(56.)).truncate())
                                })
                                .child(
                                    div()
                                        .id(("clip", i))
                                        .flex()
                                        .flex_col()
                                        .flex_1()
                                        .min_w(px(0.))
                                        .cursor_pointer()
                                        .hover(|s| s.bg(gpui::rgba(0x7799bb44)))
                                        .gap_1()
                                        .child(div().truncate().child(item.preview.clone()))
                                        .child(note("点击内容复制到本机"))
                                        .on_click(cx.listener(move |p, _, _, cx| {
                                            if p.view.tools.can_use_clip(&entry) {
                                                p.view.tools.clip_note = if p
                                                    .cmd
                                                    .try_send(Action::Tool(Request::Copy(
                                                        entry.clone(),
                                                    )))
                                                    .is_ok()
                                                {
                                                    "已请求复制…"
                                                } else {
                                                    "复制请求未提交，请重试。"
                                                }
                                                .into();
                                                cx.notify();
                                            }
                                        })),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_2()
                                .border_t_1()
                                .border_color(gpui::rgba(0x88888826))
                                .pt_2()
                                .child(note(item.source.clone()).flex_1().min_w(px(0.)).truncate())
                                .when(self.paste_target.is_some(), |row| {
                                    row.child(button("粘贴").id(("clip-paste", i)).on_click(
                                        cx.listener(move |p, _, _, cx| {
                                            if !p.view.tools.can_use_clip(&paste) {
                                                return;
                                            }
                                            p.selection.clip_delete = None;
                                            p.selection.clip_paste = Some(paste.clone());
                                            cx.notify();
                                        }),
                                    ))
                                })
                                .child(button("删除").id(("clip-delete", i)).on_click(
                                    cx.listener(move |p, _, _, cx| {
                                        if !p.view.tools.can_use_clip(&remove) {
                                            return;
                                        }
                                        p.selection.clip_paste = None;
                                        p.selection.clip_delete = Some(remove.clone());
                                        cx.notify();
                                    }),
                                )),
                        ),
                );
            }
        }
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(0.))
            .gap_2()
            .child(header)
            .child(list)
            .children(footer)
    }
}

impl Panel {
    fn controls(&self, cx: &mut Context<Self>) -> gpui::Div {
        use session::{Control, Operation, UtilityOperation};
        let state = &self.view.controls;
        let mut body = div()
            .id("controls")
            .flex_1()
            .min_h(px(0.))
            .flex()
            .flex_col()
            .gap_2()
            .overflow_y_scroll();
        if let Some((question, expected)) = &self.selection.confirm {
            let current = self.can_control(expected);
            let cancel = expected.clone();
            let expected = expected.clone();
            let label = match expected.as_ref() {
                Control::Run(_, op) => op.label(),
                Control::Utility(_, op) => op.label(),
                _ => "确认",
            };
            return fluent::card(self.dark)
                .p_4()
                .flex()
                .flex_col()
                .gap_3()
                .child(note(if current {
                    "确认设备操作"
                } else {
                    "操作已失效"
                }))
                .child(question.clone())
                .when(!current, |body| {
                    body.child(note("设备或请求已变化，请返回重新选择。"))
                })
                .when(current && state.note == ANSWER_RETRY, |body| {
                    body.child(note(ANSWER_RETRY))
                })
                .child(
                    div()
                        .flex()
                        .justify_end()
                        .gap_2()
                        .child(
                            button(if current { "取消" } else { "返回" })
                                .id("cancel-control")
                                .on_click(cx.listener(move |p, _, _, cx| {
                                    if p.selection.same_confirmation(Some(&cancel)) {
                                        p.selection.confirm = None;
                                        if p.view.controls.note == ANSWER_RETRY {
                                            p.view.controls.note.clear();
                                        }
                                        cx.notify();
                                    }
                                })),
                        )
                        .when(current, |row| {
                            row.child(primary_button(label).id("run-control").on_click(
                                cx.listener(move |p, _, _, cx| {
                                    if !p.selection.same_confirmation(Some(&expected)) {
                                        return;
                                    }
                                    if p.can_control(&expected) {
                                        if p.cmd
                                            .try_send(Action::Control((*expected).clone()))
                                            .is_ok()
                                        {
                                            if p.view.controls.note == ANSWER_RETRY {
                                                p.view.controls.note.clear();
                                            }
                                            p.selection.confirm = None;
                                        } else {
                                            p.view.controls.note = ANSWER_RETRY.into();
                                        }
                                    }
                                    cx.notify();
                                }),
                            ))
                        }),
                );
        }
        body =
            body.child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_between()
                    .child(note("桌面、投屏与键鼠共享"))
                    .child(button("刷新").id("control-refresh").on_click(cx.listener(
                        |p, _, _, _| {
                            let _ = p.cmd.try_send(Action::Control(Control::Read));
                        },
                    ))),
            );
        if !matches!(state.note.as_str(), "" | "已订阅状态事件") {
            body = body.child(note(state.note.clone()).flex_none());
        }
        for (i, device) in state.links.iter().enumerate() {
            let mut card = fluent::card(self.dark)
                .flex()
                .flex_col()
                .gap_3()
                .p_3()
                .child(fluent::identity(
                    "\u{e7f4}",
                    device.name.clone(),
                    device.note.clone(),
                    self.dark,
                ));
            if self.view.listening {
                let mut row = div().flex().flex_none().gap_1().flex_wrap();
                if device.requested().is_some() {
                    let link = device.clone();
                    row = row.child(button("忽略").id(("pad-ignore", i)).on_click(cx.listener(
                        move |p, _, _, _| {
                            let _ = p
                                .cmd
                                .try_send(Action::Control(Control::Ignore(link.clone())));
                        },
                    )));
                }
                for op in device
                    .options()
                    .into_iter()
                    .filter(|op| device.requested().is_none_or(|wanted| wanted == *op))
                {
                    let link = device.clone();
                    row = row.child(button(op.label()).id((op.label(), i)).on_click(cx.listener(
                        move |p, _, _, cx| {
                            let hint = match op {
                                Operation::Mirror | Operation::Extend => "平板将显示电脑画面。",
                                Operation::Mouse => "键盘和鼠标将可操控平板。",
                                Operation::Desktop => "手机画面将显示在本机。",
                                _ => "当前协同会话将结束。",
                            };
                            p.selection.confirm = Some((
                                format!("向「{}」请求{}？{}", link.name, op.label(), hint),
                                Control::Run(link.clone(), op).into(),
                            ));
                            cx.notify();
                        },
                    )));
                }
                card = card.child(row);
            }
            body = body.child(card);
        }
        if !state.utilities.is_empty() {
            body = body.child(note("响铃与手机网络").flex_none().pt_2());
        }
        for (i, device) in state.utilities.iter().enumerate() {
            let mut card = fluent::card(self.dark)
                .flex()
                .flex_col()
                .gap_3()
                .p_3()
                .child(fluent::identity(
                    "\u{e8ea}",
                    device.name.clone(),
                    device.detail(),
                    self.dark,
                ));
            if self.view.listening {
                let mut row = div().flex().flex_none().gap_1().flex_wrap();
                for op in device.options() {
                    let device = device.clone();
                    row = row.child(button(op.label()).id((op.label(), i)).on_click(cx.listener(
                        move |p, _, _, cx| {
                            let hint = match op {
                                UtilityOperation::Ring => "手机将发出查找铃声。",
                                UtilityOperation::StopRing => "将停止手机查找铃声。",
                                UtilityOperation::Hotspot => {
                                    "将开启并连接手机热点，可能使用移动数据。"
                                }
                                UtilityOperation::StopHotspot => "将断开手机网络并请求关闭热点。",
                            };
                            p.selection.confirm = Some((
                                format!("对「{}」执行{}？{hint}", device.name, op.label()),
                                Control::Utility(device.clone(), op).into(),
                            ));
                            cx.notify();
                        },
                    )));
                }
                card = card.child(row);
            }
            body = body.child(card);
        }
        if state.links.is_empty() && state.utilities.is_empty() {
            body = body.child(fluent::card(self.dark).p_4().child(fluent::identity(
                "\u{e772}",
                "暂无可协同的设备".into(),
                "请检查设备连接后刷新".into(),
                self.dark,
            )));
        }
        div().flex().flex_col().flex_1().min_h(px(0.)).child(body)
    }
}
