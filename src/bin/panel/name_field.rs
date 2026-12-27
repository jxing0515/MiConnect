use gpui::{
    Bounds, Context, ElementInputHandler, EntityInputHandler, FocusHandle, Pixels, Point,
    UTF16Selection, Window, canvas, div, prelude::*, px, rgb,
};
use std::ops::Range;

// Keep the selection in native UTF-16 offsets, including during IME composition.
pub(super) struct NameField {
    pub focus: FocusHandle,
    value: String,
    selection: Range<usize>,
    marked: Option<Range<usize>>,
}
impl NameField {
    pub fn new(value: String, cx: &mut Context<Self>) -> Self {
        Self {
            focus: cx.focus_handle(),
            selection: 0..value.encode_utf16().count(),
            value,
            marked: None,
        }
    }
    pub fn value(&self) -> Option<String> {
        let name = self.value.trim();
        (self.marked.is_none()
            && !name.is_empty()
            && name.chars().count() <= 128
            && !name.chars().any(char::is_control))
        .then(|| name.to_owned())
    }
    fn offset(&self, pos: usize) -> usize {
        let mut n = 0;
        for (index, ch) in self.value.char_indices() {
            n += ch.len_utf16();
            if n > pos {
                return index;
            }
        }
        self.value.len()
    }
    fn normalized(&self, r: Range<usize>) -> Range<usize> {
        let start = self.value[..self.offset(r.start)].encode_utf16().count();
        let end = self.value[..self.offset(r.end)].encode_utf16().count();
        start..end.max(start)
    }
    fn replace(
        &mut self,
        r: Option<Range<usize>>,
        s: &str,
        mark: bool,
        selected: Option<Range<usize>>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let r = self.normalized(
            r.or_else(|| self.marked.clone())
                .unwrap_or_else(|| self.selection.clone()),
        );
        let bytes = self.offset(r.start)..self.offset(r.end);
        if s.chars().any(char::is_control)
            || s.len() > 1024
            || self.value.len() - bytes.len() + s.len() > 1024
        {
            return;
        }
        self.value.replace_range(bytes, s);
        let end = r.start + s.encode_utf16().count();
        self.marked = mark.then_some(r.start..end);
        self.selection = self.normalized(
            selected
                .map(|v| {
                    r.start.saturating_add(v.start).min(end)..r.start.saturating_add(v.end).min(end)
                })
                .unwrap_or(end..end),
        );
        w.notify_text_input_changed(&self.focus);
        cx.notify();
    }
}
impl EntityInputHandler for NameField {
    fn text_for_range(
        &mut self,
        r: Range<usize>,
        actual: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let range = self.normalized(r);
        *actual = Some(range.clone());
        Some(self.value[self.offset(range.start)..self.offset(range.end)].to_owned())
    }
    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: self.selection.clone(),
            reversed: false,
        })
    }
    fn set_selected_text_range(&mut self, r: Range<usize>, w: &mut Window, cx: &mut Context<Self>) {
        self.selection = self.normalized(r);
        w.notify_text_input_changed(&self.focus);
        cx.notify();
    }
    fn text_length_utf16(&mut self, _: &mut Window, _: &mut Context<Self>) -> Option<usize> {
        Some(self.value.encode_utf16().count())
    }
    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        self.marked.clone()
    }
    fn unmark_text(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.marked = None;
        w.notify_text_input_changed(&self.focus);
        cx.notify();
    }
    fn replace_text_in_range(
        &mut self,
        r: Option<Range<usize>>,
        s: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.replace(r, s, false, None, w, cx)
    }
    fn replace_and_mark_text_in_range(
        &mut self,
        r: Option<Range<usize>>,
        s: &str,
        sel: Option<Range<usize>>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.replace(r, s, true, sel, w, cx)
    }
    fn bounds_for_range(
        &mut self,
        _: Range<usize>,
        bounds: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        Some(bounds)
    }
    fn selection_bounds_for_range(
        &mut self,
        _: Range<usize>,
        bounds: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Vec<Bounds<Pixels>> {
        vec![bounds]
    }
    fn character_index_for_point(
        &mut self,
        _: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        Some(self.selection.end)
    }
}
impl Render for NameField {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let entity = cx.entity();
        let focus = self.focus.clone();
        let mut shown = self.value.clone();
        if self.selection.is_empty() {
            shown.insert(self.offset(self.selection.start), '│')
        } else {
            shown.insert(self.offset(self.selection.end), '】');
            shown.insert(self.offset(self.selection.start), '【')
        }
        div()
            .track_focus(&self.focus)
            .relative()
            .flex_none()
            .p_2()
            .bg(rgb(0xffffff))
            .text_color(rgb(0x202024))
            .on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(|s, _, w, cx| s.focus.focus(w, cx)),
            )
            .on_key_down(cx.listener(|s, e: &gpui::KeyDownEvent, w, cx| {
                if s.marked.is_some() {
                    return;
                }
                let key = e.keystroke.key.as_str();
                let ctrl = e.keystroke.modifiers.control;
                let r = s.selection.clone();
                let end = s.value.encode_utf16().count();
                let prev = r.start.saturating_sub(
                    s.value[..s.offset(r.start)]
                        .chars()
                        .next_back()
                        .map_or(0, char::len_utf16),
                );
                let next = r.end
                    + s.value[s.offset(r.end)..]
                        .chars()
                        .next()
                        .map_or(0, char::len_utf16);
                match key {
                    "a" if ctrl => s.selection = 0..end,
                    "v" if ctrl => {
                        if let Some(t) = cx.read_from_clipboard().and_then(|v| v.text()) {
                            s.replace(None, &t, false, None, w, cx)
                        }
                    }
                    "left" | "right" | "home" | "end" => {
                        let n = match key {
                            "home" => 0,
                            "end" => end,
                            "left" if !r.is_empty() => r.start,
                            "left" => prev,
                            "right" if !r.is_empty() => r.end,
                            _ => next,
                        };
                        s.selection = n..n;
                    }
                    "backspace" | "delete" => {
                        let cut = if !r.is_empty() {
                            r
                        } else if key == "backspace" {
                            prev..r.end
                        } else {
                            r.start..next
                        };
                        s.replace(Some(cut), "", false, None, w, cx)
                    }
                    _ => return,
                }
                cx.stop_propagation();
                w.notify_text_input_changed(&s.focus);
                cx.notify();
            }))
            .child(div().text_size(px(14.)).child(shown))
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds, _, w, cx| {
                        w.handle_input(&focus, ElementInputHandler::new(bounds, entity), cx)
                    },
                )
                .absolute()
                .inset_0(),
            )
    }
}
