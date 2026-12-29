use super::*;
use fluent::card;
use gpui::rgba;
use std::sync::Arc;

fn dismiss_unsent(
    tools: &mut session::Tools,
    previous: &Arc<[PathBuf]>,
    cmd: &Sender<Action>,
) -> bool {
    if !tools
        .unsent
        .as_ref()
        .is_some_and(|v| Arc::ptr_eq(v, previous))
    {
        return false;
    }
    const RETRY: &str = "操作未提交，已保留未发送的文件记录，请重试。";
    if cmd
        .try_send(Action::Tool(Request::DismissUnsent(previous.clone())))
        .is_err()
    {
        tools.share_note = RETRY.into();
        return false;
    }
    if tools.share_note == RETRY {
        tools.share_note.clear();
    }
    tools.unsent = None;
    true
}

#[test]
fn dismiss_only_consumes_the_current_batch_after_queueing() {
    let mut tools = session::Tools::default();
    let files: Arc<[PathBuf]> = [r"D:\draft.txt".into()].into();
    tools.unsent = Some(files.clone());
    let (cmd, rx) = async_channel::unbounded();
    rx.close();
    assert!(!dismiss_unsent(&mut tools, &files, &cmd));
    assert!(Arc::ptr_eq(tools.unsent.as_ref().unwrap(), &files));
    assert!(tools.share_note.contains("重试"));
    let (cmd, rx) = async_channel::unbounded();
    let stale: Arc<[PathBuf]> = files.to_vec().into();
    assert!(!dismiss_unsent(&mut tools, &stale, &cmd));
    assert!(dismiss_unsent(&mut tools, &files, &cmd));
    assert!(!dismiss_unsent(&mut tools, &files, &cmd));
    assert!(tools.unsent.is_none());
    assert!(tools.share_note.is_empty());
    assert!(
        matches!(rx.try_recv(), Ok(Action::Tool(Request::DismissUnsent(batch))) if Arc::ptr_eq(&batch, &files))
    );
    assert!(rx.is_empty());
}

impl Panel {
    fn accent(&self) -> gpui::Rgba {
        rgb(if self.dark { 0x75c6ff } else { 0x005fb8 })
    }

    pub(super) fn recipient_list(&self, cx: &mut Context<Self>) -> gpui::Div {
        let targets = &self.view.tools.targets;
        let mut grid = div().flex_none().flex().flex_col().gap_2();
        if targets.is_empty() {
            return grid.child(
                card(self.dark)
                    .p_3()
                    .child(note("未发现设备，请在接收端打开小米互传")),
            );
        }
        for (r, chunk) in targets.chunks(3).enumerate() {
            let mut row = div().flex().gap_2();
            for (i, target) in chunk.iter().enumerate() {
                let selected = self.selection.target.as_ref() == Some(target);
                let to = target.clone();
                let duplicate = targets.iter().any(|t| t.name == to.name && t.id != to.id);
                let label = if duplicate {
                    format!("{} · {}", to.id, to.name)
                } else {
                    to.name.clone()
                };
                row = row.child(
                    card(self.dark)
                        .id(("recipient", r * 3 + i))
                        .flex_1()
                        .min_w(px(0.))
                        .flex()
                        .flex_col()
                        .items_center()
                        .gap_2()
                        .p_2()
                        .cursor_pointer()
                        .hover(|s| s.bg(rgba(0x639fed28)))
                        .when(selected, |s| {
                            s.border_color(self.accent())
                                .bg(rgba(0x438fff24))
                                .text_color(self.accent())
                        })
                        .child(
                            div()
                                .size(px(36.))
                                .rounded_full()
                                .flex()
                                .items_center()
                                .justify_center()
                                .bg(rgba(0x639fed20))
                                .when(selected, |s| s.bg(rgb(0x096bd9)).text_color(rgb(0xffffff)))
                                .child(glyph(if selected { "\u{e73e}" } else { "\u{e772}" }, 18.)),
                        )
                        .child(
                            div()
                                .w_full()
                                .truncate()
                                .text_center()
                                .text_size(px(12.))
                                .child(label),
                        )
                        .on_click(cx.listener(move |p, _, _, cx| {
                            if p.selection.picking {
                                return;
                            }
                            let choice =
                                (p.selection.target.as_ref() != Some(&to)).then(|| to.clone());
                            p.selection.picked_target(choice, &p.view.tools.targets);
                            cx.notify();
                        })),
                );
            }
            grid = grid.child(row);
        }
        grid
    }

    pub(super) fn payload_card(&self, cx: &mut Context<Self>) -> gpui::Div {
        let files = &self.selection.files;
        let mut body = card(self.dark).flex().flex_col().gap_2().p_3();
        if files.is_empty() {
            if let Some(unsent) = &self.view.tools.unsent {
                let mut actions = div().flex().gap_2();
                for (restore, label) in [(true, "恢复文件选择"), (false, "忽略")] {
                    let previous = unsent.clone();
                    actions = actions.child(button(label).id(label).on_click(cx.listener(
                        move |p, _, _, cx| {
                            if p.selection.picking || !p.selection.files.is_empty() {
                                return;
                            }
                            if dismiss_unsent(&mut p.view.tools, &previous, &p.cmd) && restore {
                                p.set_send_files(previous.to_vec(), cx);
                            }
                            cx.notify();
                        },
                    )));
                }
                body = body
                    .child(note(format!(
                        "上次有 {} 项未发送。恢复后请重新选择接收设备。",
                        unsent.len()
                    )))
                    .child(actions);
            }
            body = body.child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .py_3()
                    .gap_2()
                    .child(glyph("\u{e898}", 26.).text_color(self.accent()))
                    .child("拖入文件或文件夹"),
            );
        } else {
            body = body.child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(format!("已选 {} 项", files.len()))
                    .child(button("清空").id("clear-files").on_click(cx.listener(
                        |p, _, _, cx| {
                            p.selection.files.clear();
                            cx.notify();
                        },
                    ))),
            );
        }
        let mut actions = div().flex().gap_2();
        for (folders, code, label) in [
            (false, "\u{e8a5}", "选择文件"),
            (true, "\u{e8b7}", "选择文件夹"),
        ] {
            actions = actions.child(
                button("")
                    .id(label)
                    .flex_1()
                    .flex()
                    .items_center()
                    .justify_center()
                    .gap_1()
                    .child(glyph(code, 15.))
                    .child(label)
                    .on_click(cx.listener(move |p, _, w, cx| p.pick_paths(w, cx, folders))),
            );
        }
        body = body.child(actions);
        for (i, path) in files.iter().enumerate() {
            let file = path.clone();
            let name = path
                .file_name()
                .unwrap_or(path.as_os_str())
                .to_string_lossy()
                .into_owned();
            body = body.child(
                div()
                    .flex()
                    .gap_2()
                    .items_center()
                    .pt_2()
                    .border_t_1()
                    .border_color(rgba(0x88888830))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .child(div().truncate().child(name))
                            .child(note(path.display().to_string()).truncate()),
                    )
                    .child(button("移除").id(("remove-file", i)).on_click(cx.listener(
                        move |p, _, _, cx| {
                            p.selection.files.retain(|f| f != &file);
                            cx.notify();
                        },
                    ))),
            );
        }
        if !files.is_empty() {
            body = body.child(note("文件夹或不同目录的文件将打包为 ZIP"));
        }
        body
    }

    pub(super) fn send_bar(&self, cx: &mut Context<Self>) -> gpui::Div {
        if self.view.tools.preparing_send {
            let mut bar = div().flex_none().flex().items_center().gap_3().pt_3();
            if let Some(cancel) = self.view.tools.preparation_cancel() {
                bar = bar
                    .child(note(self.view.tools.share_note.clone()).flex_1())
                    .child(
                        button("取消准备")
                            .id("cancel-preparation")
                            .on_click(cx.listener(move |_, _, _, cx| {
                                if cancel() {
                                    cx.notify();
                                }
                            })),
                    );
            } else {
                bar = bar.child(note(if self.view.tools.cancelling_preparation() {
                    "正在取消准备…".into()
                } else {
                    self.view.tools.share_note.clone()
                }));
            }
            return bar;
        }
        let s = &self.selection;
        let targets = &self.view.tools.targets;
        let ready = s.ready(targets);
        let text = match &s.target {
            None => "请选择接收设备".into(),
            Some(t) if !targets.contains(t) => "设备已变化，请重新选择".into(),
            Some(t) => t.name.clone(),
        };
        let mut send = button("确认发送")
            .id("send-selected")
            .px_5()
            .py_3()
            .text_color(rgb(0xffffff))
            .bg(rgb(0x086bd5))
            .hover(|s| s.bg(rgb(0x075bb4)));
        if ready {
            send = send.on_click(cx.listener(|p, _, _, cx| {
                if p.view.tools.preparing_send || !p.selection.ready(&p.view.tools.targets) {
                    return;
                }
                if let Some(to) = p.selection.target.clone() {
                    let request = Request::Send(to, p.selection.files.as_slice().into());
                    if p.cmd.try_send(Action::Tool(request)).is_ok() {
                        p.selection.files.clear();
                        p.selection.target = None;
                        p.view.tools.unsent = None;
                        p.view.tools.share_note = "正在核对接收方…".into();
                    } else {
                        p.view.tools.share_note = "发送请求未提交，请重试".into();
                    }
                    cx.notify();
                }
            }));
        } else {
            send = send
                .opacity(0.45)
                .cursor_default()
                .hover(|s| s.bg(rgb(0x086bd5)));
        }
        div()
            .flex_none()
            .flex()
            .items_center()
            .gap_3()
            .border_t_1()
            .border_color(rgba(0x88888835))
            .pt_3()
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .child(
                        div()
                            .truncate()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(text),
                    )
                    .child(note(if s.files.is_empty() {
                        "待添加文件".into()
                    } else {
                        format!("共 {} 项", s.files.len())
                    })),
            )
            .child(send)
    }
}
