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

#[derive(Clone)]
pub(super) struct SendAttempt {
    pub(super) target: Target,
    pub(super) files: Arc<[PathBuf]>,
}

fn section_title(label: impl Into<gpui::SharedString>, detail: Option<String>) -> gpui::Div {
    let mut row = div().flex().items_center().justify_between().pt_1().child(
        div()
            .font_weight(gpui::FontWeight::SEMIBOLD)
            .text_size(px(13.))
            .child(label.into()),
    );
    if let Some(detail) = detail {
        row = row.child(note(detail));
    }
    row
}

fn compact_button(text: impl Into<gpui::SharedString>) -> gpui::Div {
    button(text).px_2().py_1().text_size(px(12.))
}

fn compact_primary(text: impl Into<gpui::SharedString>) -> gpui::Div {
    primary_button(text).px_2().py_1().text_size(px(12.))
}

impl Selection {
    fn finish_send(&mut self, tools: &session::Tools) {
        if tools.preparing_send {
            return;
        }
        let Some(attempt) = self.sending.as_ref() else {
            return;
        };
        let failed = tools
            .unsent
            .as_ref()
            .is_some_and(|files| Arc::ptr_eq(files, &attempt.files));
        let Some(attempt) = self.sending.take() else {
            return;
        };
        if failed && self.files.is_empty() && self.target.is_none() {
            self.files = attempt.files.to_vec();
            self.target = Some(attempt.target).filter(|target| tools.targets.contains(target));
        }
    }
}

#[test]
fn send_completion_clears_success_and_restores_failed_or_cancelled_files() {
    let files: Arc<[PathBuf]> = [r"D:\draft.txt".into()].into();
    let target = Target {
        id: 7,
        name: "K90".into(),
    };
    let mut selection = Selection {
        page: Page::Share,
        ..Default::default()
    };
    let mut tools = session::Tools::default();
    tools.preparing_send = true;
    tools.targets = vec![target.clone()];
    tools.unsent = Some(files.clone());
    selection.sending = Some(SendAttempt {
        target: target.clone(),
        files: files.clone(),
    });
    selection.finish_send(&tools);
    assert!(selection.sending.is_some() && selection.files.is_empty());

    tools.preparing_send = false;
    selection.finish_send(&tools);
    assert_eq!(selection.files, [PathBuf::from(r"D:\draft.txt")]);
    assert!(selection.target.as_ref() == Some(&target));
    assert!(selection.sending.is_none());

    selection.files.clear();
    selection.target = None;
    selection.sending = Some(SendAttempt {
        target: target.clone(),
        files: files.clone(),
    });
    tools.unsent = None;
    selection.finish_send(&tools);
    assert!(selection.files.is_empty() && selection.target.is_none());

    selection.files = vec![r"D:\next.txt".into()];
    selection.sending = Some(SendAttempt {
        target: target.clone(),
        files: files.clone(),
    });
    tools.unsent = Some(files.clone());
    tools.targets = vec![target.clone()];
    selection.finish_send(&tools);
    assert_eq!(selection.files, [PathBuf::from(r"D:\next.txt")]);
    assert!(selection.target.is_none() && selection.sending.is_none());

    selection.sending = Some(SendAttempt { target, files });
    tools.unsent = selection
        .sending
        .as_ref()
        .map(|attempt| attempt.files.clone());
    tools.targets.clear();
    selection.finish_send(&tools);
    assert_eq!(selection.files.len(), 1);
    assert!(selection.target.is_none());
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
                    .child(note("未发现接收设备，请在对方设备上打开小米互传并连接网络")),
            );
        }
        for (r, chunk) in targets.chunks(2).enumerate() {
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
                    div()
                        .id(("recipient", r * 2 + i))
                        .flex_1()
                        .min_w(px(0.))
                        .flex()
                        .items_center()
                        .gap_2()
                        .px_3()
                        .py_2()
                        .rounded(px(12.))
                        .border_1()
                        .border_color(if selected {
                            self.accent()
                        } else {
                            rgba(if self.dark { 0xffffff18 } else { 0x293b560f })
                        })
                        .bg(if selected {
                            rgba(0x639fed30)
                        } else {
                            layer(self.dark)
                        })
                        .cursor_pointer()
                        .hover(|s| s.bg(rgba(0x639fed28)))
                        .child(
                            div()
                                .flex_none()
                                .size(px(30.))
                                .rounded_full()
                                .flex()
                                .items_center()
                                .justify_center()
                                .bg(if selected {
                                    rgb(0x096bd9)
                                } else {
                                    rgba(0x639fed20)
                                })
                                .text_color(if selected {
                                    rgb(0xffffff)
                                } else {
                                    self.accent()
                                })
                                .child(glyph(if selected { "\u{e73e}" } else { "\u{e772}" }, 16.)),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(0.))
                                .truncate()
                                .text_size(px(13.))
                                .font_weight(if selected {
                                    gpui::FontWeight::SEMIBOLD
                                } else {
                                    gpui::FontWeight::NORMAL
                                })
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
        if files.is_empty()
            && let Some(unsent) = &self.view.tools.unsent
        {
            let mut actions = div().flex().gap_2();
            for (restore, label) in [(true, "恢复文件选择"), (false, "忽略")] {
                let previous = unsent.clone();
                actions = actions.child(compact_button(label).id(label).on_click(cx.listener(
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
            body = body.child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .p_3()
                    .rounded(px(10.))
                    .bg(rgba(if self.dark { 0xe380391f } else { 0xe3803914 }))
                    .child(
                        div()
                            .text_size(px(13.))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child(format!("上次有 {} 项未发送", unsent.len())),
                    )
                    .child(note("恢复后请重新确认接收设备。"))
                    .child(actions),
            );
        }
        body = body.child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_size(px(13.))
                        .child(if files.is_empty() {
                            "文件".to_owned()
                        } else {
                            format!("已选 {} 项", files.len())
                        }),
                )
                .when(!files.is_empty(), |row| {
                    row.child(
                        compact_button("清空")
                            .id("clear-files")
                            .on_click(cx.listener(|p, _, _, cx| {
                                p.selection.files.clear();
                                cx.notify();
                            })),
                    )
                }),
        );
        if files.is_empty() {
            body = body.child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap_2()
                    .py_4()
                    .rounded(px(12.))
                    .border_1()
                    .border_dashed()
                    .border_color(rgba(if self.dark { 0xffffff30 } else { 0x293b5638 }))
                    .child(glyph("\u{e898}", 24.).text_color(self.accent()))
                    .child(div().text_size(px(13.)).child("拖入文件或文件夹"))
                    .child(note("也可以从下方选择")),
            );
        } else {
            for (i, path) in files.iter().enumerate() {
                let file = path.clone();
                let name = path
                    .file_name()
                    .unwrap_or(path.as_os_str())
                    .to_string_lossy()
                    .into_owned();
                let parent = path
                    .parent()
                    .and_then(|p| p.file_name())
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_default();
                body = body.child(
                    div()
                        .flex()
                        .gap_2()
                        .items_center()
                        .pt_2()
                        .border_t_1()
                        .border_color(rgba(0x88888830))
                        .child(glyph("\u{e8a5}", 15.).text_color(if self.dark {
                            rgb(0xc4c8d0)
                        } else {
                            rgb(0x565d6b)
                        }))
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(0.))
                                .child(div().truncate().text_size(px(13.)).child(name))
                                .when(!parent.is_empty(), |d| d.child(note(parent).truncate())),
                        )
                        .child(compact_button("移除").id(("remove-file", i)).on_click(
                            cx.listener(move |p, _, _, cx| {
                                p.selection.files.retain(|f| f != &file);
                                cx.notify();
                            }),
                        )),
                );
            }
        }
        let mut actions = div().flex().gap_2();
        for (folders, code, idle, adding, id) in [
            (false, "\u{e8a5}", "选择文件", "添加文件", "选择文件"),
            (true, "\u{e8b7}", "选择文件夹", "添加文件夹", "选择文件夹"),
        ] {
            let label = if files.is_empty() { idle } else { adding };
            actions = actions.child(
                button("")
                    .id(id)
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
        if !files.is_empty() {
            body = body.child(note("文件夹或多个目录会自动打包为 ZIP"));
        }
        body
    }
    pub(crate) fn finish_send(&mut self) {
        self.selection.finish_send(&self.view.tools);
    }

    fn sending_card(&self) -> gpui::Div {
        let (title, detail) = match &self.selection.sending {
            Some(attempt) => (
                format!("正在准备发送给 {}", attempt.target.name),
                format!("{} 个文件 · 请稍候", attempt.files.len()),
            ),
            None => ("正在准备发送".into(), "正在检查文件并提交…".into()),
        };
        card(self.dark)
            .flex_none()
            .flex()
            .flex_col()
            .items_center()
            .gap_2()
            .p_4()
            .child(
                div()
                    .size(px(44.))
                    .rounded_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .bg(rgba(0x639fed24))
                    .text_color(self.accent())
                    .child(glyph("\u{e898}", 22.)),
            )
            .child(
                div()
                    .w_full()
                    .truncate()
                    .text_center()
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child(title),
            )
            .child(note(detail))
    }

    fn incoming_requests(&self, cx: &mut Context<Self>) -> Option<gpui::Div> {
        let tools = &self.view.tools;
        let items: Vec<_> = tools
            .incoming
            .iter()
            .filter(|item| tools.can_answer(item))
            .collect();
        if items.is_empty() {
            return None;
        }
        let mut section = div()
            .flex_none()
            .flex()
            .flex_col()
            .gap_2()
            .child(section_title(
                "待接收请求",
                Some(format!("{} 条", items.len())),
            ));
        for (i, item) in items.into_iter().enumerate() {
            let preview = match item.files.first() {
                Some(first) if item.count > 1 => format!("{first} 等 {} 个文件", item.count),
                Some(first) => first.clone(),
                None => format!("{} 个文件", item.count),
            };
            let mut request = card(self.dark)
                .flex_none()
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
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .child(item.sender.clone()),
                        )
                        .child(note(preview).truncate()),
                );
            for (accept, id, label) in [(true, "accept", "接收"), (false, "reject", "拒绝")] {
                let incoming = item.clone();
                request = request.child(
                    (if accept {
                        compact_primary(label)
                    } else {
                        compact_button(label)
                    })
                    .id((id, i))
                    .on_click(cx.listener(move |p, _, _, cx| {
                        if !p.view.tools.can_answer(&incoming) {
                            return;
                        }
                        p.selection.answer = Some((incoming.clone(), accept));
                        cx.notify();
                    })),
                );
            }
            section = section.child(request);
        }
        Some(section)
    }

    fn task_card(
        &self,
        i: usize,
        task: &session::TransferTask,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let tint = if task.failed {
            0xe38039
        } else if task.finished {
            0x20b578
        } else if task.active {
            0x3484ff
        } else {
            0xc4c8d0
        };
        let mut body = div()
            .flex_none()
            .flex()
            .flex_col()
            .gap_2()
            .p_3()
            .rounded(px(12.))
            .bg(layer(self.dark));
        let mut header = div()
            .flex()
            .items_center()
            .gap_2()
            .child(
                dot(if task.failed {
                    0xe38039
                } else if task.finished {
                    0x20b578
                } else {
                    0x3484ff
                })
                .flex_none(),
            )
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .truncate()
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_size(px(13.))
                    .child(task.heading.clone()),
            );
        if task.can_cancel() {
            let current = task.clone();
            header = header.child(compact_button("取消").id(("cancel-transfer", i)).on_click(
                cx.listener(move |p, _, _, cx| {
                    p.selection.confirm_share(
                        format!("取消此传输？{}", current.label),
                        Request::Cancel(current.clone()),
                    );
                    cx.notify();
                }),
            ));
        } else if task.removable() {
            let current = task.clone();
            header = header.child(compact_button("移除").id(("hide-transfer", i)).on_click(
                cx.listener(move |p, _, _, _| {
                    let _ = p
                        .cmd
                        .try_send(Action::Tool(Request::HideTask(current.clone())));
                }),
            ));
        }
        body = body.child(header);
        let status = if task.cancelling {
            format!("{} · 取消中…", task.status)
        } else {
            task.status.to_owned()
        };
        if let (Some((current, total)), Some(percent)) = (task.progress, task.percent()) {
            let mib = 1024.0 * 1024.0;
            body = body
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(div().text_size(px(12.)).text_color(rgb(tint)).child(status))
                        .child(note(format!(
                            "{percent}% · {:.1} / {:.1} MiB",
                            current as f64 / mib,
                            total as f64 / mib
                        ))),
                )
                .child(
                    div()
                        .h(px(4.))
                        .w_full()
                        .rounded_full()
                        .bg(rgba(if self.dark { 0xffffff1f } else { 0x00000014 }))
                        .child(
                            div()
                                .h_full()
                                .rounded_full()
                                .w(gpui::relative(percent as f32 / 100.))
                                .bg(rgb(tint)),
                        ),
                );
        } else {
            body = body.child(div().text_size(px(12.)).text_color(rgb(tint)).child(status));
        }
        if task.active && !task.can_cancel() && !task.cancelling {
            body = body.child(note("任务信息不完整，暂时无法取消"));
        }
        body
    }

    pub(super) fn share_home(&self, cx: &mut Context<Self>) -> gpui::Div {
        let tools = &self.view.tools;
        let mut body = div().flex().flex_col().gap_3();
        if let Some(requests) = self.incoming_requests(cx) {
            body = body.child(requests);
        }
        if tools.preparing_send || self.selection.sending.is_some() {
            return body.child(self.sending_card());
        }
        body = body
            .child(section_title("发送文件", None))
            .child(self.recipient_list(cx))
            .child(self.payload_card(cx));
        let recent = tools
            .received
            .clone()
            .filter(|row| row.at.elapsed() < std::time::Duration::from_secs(600));
        if recent.is_some() || !tools.tasks.is_empty() {
            body = body.child(section_title(
                "传输记录",
                (!tools.tasks.is_empty()).then(|| format!("{} 项", tools.tasks.len())),
            ));
            if let Some(received) = recent {
                let row = received.clone();
                body = body.child(
                    card(self.dark)
                        .flex_none()
                        .flex()
                        .items_center()
                        .gap_2()
                        .p_3()
                        .child(
                            div()
                                .flex_none()
                                .size(px(32.))
                                .rounded(px(8.))
                                .flex()
                                .items_center()
                                .justify_center()
                                .bg(rgba(0x639fed20))
                                .text_color(self.accent())
                                .child(glyph("\u{e896}", 16.)),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(0.))
                                .child(
                                    div()
                                        .truncate()
                                        .font_weight(gpui::FontWeight::SEMIBOLD)
                                        .child(received.name.clone()),
                                )
                                .child(note("最近收到")),
                        )
                        .child(compact_button("打开").id("open-received").on_click(
                            cx.listener(move |p, _, _, cx| {
                                p.selection.confirm_share(
                                    format!(
                                        "打开收到的文件“{}”？小米互传将调用系统关联的应用，请确认来源可信。",
                                        row.name
                                    ),
                                    Request::OpenReceived(row.clone()),
                                );
                                cx.notify();
                            }),
                        ))
                        .child(compact_button("打开位置").id("open-download-folder").on_click(
                            cx.listener(|p, _, _, _| {
                                let _ = p
                                    .cmd
                                    .try_send(Action::Tool(Request::OpenDownloadFolder));
                            }),
                        )),
                );
            }
            for (i, task) in tools.tasks.iter().enumerate() {
                body = body.child(self.task_card(i, task, cx));
            }
        }
        body
    }

    pub(super) fn send_bar(&self, cx: &mut Context<Self>) -> gpui::Div {
        let tools = &self.view.tools;
        if tools.preparing_send || self.selection.sending.is_some() {
            let message = if tools.cancelling_preparation() {
                "正在取消准备…".into()
            } else if tools.share_note.is_empty() {
                "正在准备发送…".into()
            } else {
                tools.share_note.clone()
            };
            let mut bar = div()
                .flex_none()
                .flex()
                .items_center()
                .gap_3()
                .pt_3()
                .child(note(message).flex_1().min_w(px(0.)));
            if let Some(cancel) = tools.preparation_cancel() {
                bar = bar.child(
                    button("取消准备")
                        .id("cancel-preparation")
                        .on_click(cx.listener(move |_, _, _, cx| {
                            if cancel() {
                                cx.notify();
                            }
                        })),
                );
            }
            return bar;
        }
        let s = &self.selection;
        let targets = &self.view.tools.targets;
        let ready = s.ready(targets);
        let text = match &s.target {
            None => "尚未选择接收设备".into(),
            Some(t) if !targets.contains(t) => "设备已变化，请重新选择".into(),
            Some(t) => t.name.clone(),
        };
        let mut send = if ready {
            primary_button("发送")
        } else {
            button_base("发送")
                .text_color(rgb(if self.dark { 0x777d87 } else { 0x8a9099 }))
                .opacity(0.8)
                .cursor_default()
        }
        .id("send-selected")
        .px_5()
        .py_3();
        if ready {
            send = send.on_click(cx.listener(|p, _, _, cx| {
                if p.view.tools.preparing_send || !p.selection.ready(&p.view.tools.targets) {
                    return;
                }
                if let Some(to) = p.selection.target.clone() {
                    let files: Arc<[PathBuf]> = p.selection.files.as_slice().into();
                    let request = Request::Send(to.clone(), files.clone());
                    if p.cmd.try_send(Action::Tool(request)).is_ok() {
                        p.selection.sending = Some(SendAttempt { target: to, files });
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
                            .font_weight(gpui::FontWeight::SEMIBOLD)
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
