use std::ops::Range;

use gpui_kit::{Bounds, Context, EntityInputHandler, Pixels, Point, UTF16Selection, Window};

use crate::{Affinity, Selection, SourcePoint, SourceRange, SudaRe, collapsed};

pub(crate) struct Composition {
    pub source_range: SourceRange,
    pub visible_range: SourceRange,
    pub marked: SourceRange,
    pub selection: Selection,
    text: String,
}

impl Composition {
    pub fn replacement(&self) -> &str {
        self.visible_range.slice(&self.text).unwrap()
    }

    pub fn to_source(&self, point: SourcePoint) -> SourcePoint {
        let shown = self.visible_range;
        let byte = if point.byte <= shown.start {
            point.byte
        } else if point.byte >= shown.end {
            self.source_range.end + (point.byte - shown.end)
        } else {
            self.source_range.start
        };
        SourcePoint { byte, ..point }
    }
}

impl SudaRe {
    pub(crate) fn cancel_composition(&mut self, cx: &mut Context<Self>) -> bool {
        if self.composition.take().is_some() {
            self.invalidate_layout();
            self.desired_x = None;
            cx.notify();
            true
        } else {
            false
        }
    }

    pub(crate) fn input_text(&self) -> &str {
        self.composition.as_ref().map_or(self.source(), |mark| &mark.text)
    }

    pub(crate) fn input_selection(&self) -> Selection {
        self.composition.as_ref().map_or(self.selection, |mark| mark.selection)
    }

    // Keep one contiguous replacement against the committed source even when an explicit
    // IME range covers only part of the mark or includes surrounding text.
    fn composition_edit(
        &self,
        range: Option<Range<usize>>,
        replacement: &str,
    ) -> (SourceRange, SourceRange, SourceRange, String) {
        let source = self.input_text();
        let previous = self.composition.as_ref();
        let target = range.map_or_else(
            || previous.map_or(self.selection.range(), |mark| mark.marked),
            |range| {
                let span = from_utf16(source, range);
                if previous.is_some_and(|mark| mark.marked == span) {
                    span
                } else {
                    grapheme_selection(source, span).range()
                }
            },
        );
        let (source_range, visible) = previous.map_or((target, target), |mark| {
            let old = mark.visible_range;
            let visible = SourceRange::new(old.start.min(target.start), old.end.max(target.end));
            let source_range = SourceRange::new(
                visible.start,
                mark.source_range.end + (visible.end - old.end),
            );
            (source_range, visible)
        });
        let marked = SourceRange::new(target.start, target.start + replacement.len());
        let visible = SourceRange::new(visible.start, marked.end + (visible.end - target.end));
        let mut text = source.to_owned();
        text.replace_range(target.start..target.end, replacement);
        (source_range, visible, marked, text)
    }

    fn commit_composition(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(mark) = self.composition.take() {
            self.invalidate_layout();
            self.replace_range(mark.source_range, mark.replacement().to_owned(), cx)
                .expect("composition range matches the committed source");
            self.set_head(mark.selection.head, false, cx);
            window.notify_text_input_changed(&self.focus);
        }
    }
}

impl EntityInputHandler for SudaRe {
    fn text_for_range(
        &mut self,
        range: Range<usize>,
        adjusted: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let text = self.input_text();
        let span = from_utf16(text, range);
        *adjusted = Some(to_utf16(text, span));
        span.slice(text).map(str::to_owned)
    }

    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        let selection = self.input_selection();
        Some(UTF16Selection {
            range: to_utf16(self.input_text(), selection.range()),
            reversed: selection.head.byte < selection.anchor.byte,
        })
    }

    fn text_length_utf16(&mut self, _: &mut Window, _: &mut Context<Self>) -> Option<usize> {
        Some(self.input_text().encode_utf16().count())
    }

    fn set_selected_text_range(
        &mut self,
        range: Range<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let text = self.input_text();
        let selection = grapheme_selection(text, from_utf16(text, range));
        if let Some(mark) = &mut self.composition {
            mark.selection = selection;
            window.invalidate_character_coordinates();
        } else {
            self.selection = selection;
            self.invalidate_layout();
        }
        self.desired_x = None;
        cx.notify();
        window.notify_text_selection_changed(&self.focus);
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        let mark = self.composition.as_ref()?;
        Some(to_utf16(&mark.text, mark.marked))
    }

    fn unmark_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // AppKit uses unmarkText to accept the preedit. GPUI's other backends use it for reset.
        if cfg!(target_os = "macos") {
            self.commit_composition(window, cx);
        } else if self.cancel_composition(cx) {
            window.notify_text_input_changed(&self.focus);
        }
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        selected: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if text.is_empty() {
            if self.cancel_composition(cx) {
                window.notify_text_input_changed(&self.focus);
            }
            return;
        }

        let (source_range, visible_range, marked, input) = self.composition_edit(range, text);
        let selection = if let Some(selected) = selected {
            let span = from_utf16(text, selected);
            let selection = grapheme_selection(text, span);
            let offset = |point: SourcePoint| SourcePoint { byte: marked.start + point.byte, ..point };
            Selection { anchor: offset(selection.anchor), head: offset(selection.head) }
        } else {
            collapsed(SourcePoint::new(marked.end, Affinity::Before))
        };
        self.composition = Some(Composition {
            source_range, visible_range, marked, selection, text: input,
        });
        self.invalidate_layout();
        self.desired_x = None;
        cx.notify();
        window.notify_text_input_changed(&self.focus);
        window.invalidate_character_coordinates();
    }

    fn replace_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Windows sends an empty, implicit replacement on cancellation. Wayland may
        // request deletion of the exact mark when the compositor clears its preedit.
        let clears_mark = text.is_empty() && self.composition.as_ref().is_some_and(|mark| {
            range.as_ref().is_some_and(|range| *range == to_utf16(&mark.text, mark.marked))
        });
        if text.is_empty() && (range.is_none() || clears_mark) {
            if self.cancel_composition(cx) {
                window.notify_text_input_changed(&self.focus);
            }
            return;
        }

        if self.composition.is_some() {
            let (source_range, visible, inserted, input) = self.composition_edit(range, text);
            self.replace_range(source_range, visible.slice(&input).unwrap().to_owned(), cx)
                .expect("composition range matches the committed source");
            self.set_head(SourcePoint::new(inserted.end, Affinity::After), false, cx);
        } else {
            let source = self.source();
            let range = range.map_or(self.selection.range(), |range| {
                grapheme_selection(source, from_utf16(source, range)).range()
            });
            self.replace_range(range, text.to_owned(), cx)
                .expect("input range matches the committed source");
        }
        window.notify_text_input_changed(&self.focus);
    }

    fn bounds_for_range(
        &mut self,
        range: Range<usize>,
        element: Bounds<Pixels>,
        window: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let range = from_utf16(self.input_text(), range);
        let selection = self.input_selection();
        let (at, end) = if range == selection.range()
            || self.composition.as_ref().is_some_and(|mark| range == mark.marked)
        {
            (selection.head, selection.head.byte)
        } else {
            (SourcePoint::new(range.start, Affinity::After), range.end)
        };
        let mut bounds = match self.painted_layout() {
            Some(layout) => layout.bounds(at, end),
            // Some backends query immediately after updating preedit, before the next paint.
            None => self.measure(element.size.width, window).bounds(at, end),
        };
        bounds.origin += element.origin;
        Some(bounds)
    }

    fn character_index_for_point(
        &mut self,
        position: Point<Pixels>,
        window: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        let geometry = self.geometry.as_ref()?;
        let at = self.locate(geometry, position, false, window);
        let text = self.input_text();
        let at = at.snap_grapheme(text).ok()?;
        Some(text[..at.byte].encode_utf16().count())
    }
}

fn grapheme_selection(text: &str, range: SourceRange) -> Selection {
    let snap = |byte, affinity| SourcePoint::new(byte, affinity).snap_grapheme(text).unwrap();
    let start = snap(range.start, Affinity::Before);
    if range.start == range.end {
        collapsed(SourcePoint::new(start.byte, Affinity::After))
    } else {
        let end = snap(range.end, Affinity::After);
        Selection {
            anchor: SourcePoint::new(start.byte, Affinity::After),
            head: SourcePoint::new(end.byte, Affinity::Before),
        }
    }
}

fn from_utf16(source: &str, range: Range<usize>) -> SourceRange {
    let start = utf16_byte(source, range.start, false);
    let end = if range.start >= range.end { start } else { utf16_byte(source, range.end, true) };
    SourceRange::new(start, end)
}

fn utf16_byte(source: &str, offset: usize, round_up: bool) -> usize {
    let mut count = 0;
    for (byte, character) in source.char_indices() {
        if offset == count {
            return byte;
        }
        count += character.len_utf16();
        if offset < count {
            return if round_up { byte + character.len_utf8() } else { byte };
        }
    }
    source.len()
}

fn to_utf16(source: &str, range: SourceRange) -> Range<usize> {
    source[..range.start].encode_utf16().count()..source[..range.end].encode_utf16().count()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utf16_replacements_respect_surrogates_and_crlf() {
        let text = "日本😀\r\nx";
        assert_eq!(from_utf16(text, 3..3), SourceRange::new(6, 6));
        let range = from_utf16(text, 3..4);
        assert_eq!(range.slice(text), Some("😀"));
        assert_eq!(to_utf16(text, range), 2..4);
        assert_eq!(from_utf16(text, 4..6).slice(text), Some("\r\n"));
        assert_eq!(from_utf16(text, 100..101), SourceRange::new(text.len(), text.len()));
    }

    use std::{cell::RefCell, rc::Rc};

    use gpui_kit::{TestAppContext, WindowHandle, point, px, size};
    use crate::{SourceEdit, SudaReOptions, projection::{PartKind, TextStyle}};

    fn editor(cx: &mut TestAppContext, source: &str) -> WindowHandle<SudaRe> {
        cx.open_window(size(px(480.), px(280.)), |window, cx| {
            let view = SudaRe::new(source.to_owned(), SudaReOptions::default(), cx);
            window.focus(&view.focus, cx);
            view
        })
    }

    fn edits(
        cx: &mut TestAppContext,
        editor: WindowHandle<SudaRe>,
    ) -> (Rc<RefCell<Vec<SourceEdit>>>, gpui_kit::Subscription) {
        let events = Rc::new(RefCell::new(Vec::new()));
        let entity = editor.entity(cx).unwrap();
        let received = events.clone();
        let subscription = cx.update(|cx| {
            cx.subscribe(&entity, move |_, edit: &SourceEdit, _| {
                received.borrow_mut().push(edit.clone());
            })
        });
        (events, subscription)
    }

    #[gpui::test]
    fn composition_over_selection_is_one_host_edit_and_undo_step(cx: &mut TestAppContext) {
        let source = "前😀e\u{301}後";
        let editor = editor(cx, source);
        let (events, _subscription) = edits(cx, editor);

        editor.update(cx, |view, window, cx| {
            view.set_selected_text_range(2..4, window, cx);
            assert_eq!(view.selected_text_range(false, window, cx).unwrap().range, 1..5);
            view.replace_and_mark_text_in_range(None, "かな😀", Some(3..4), window, cx);
            assert_eq!(view.source(), source);
            assert_eq!(view.marked_text_range(window, cx), Some(1..5));
            assert_eq!(view.selected_text_range(false, window, cx).unwrap().range, 3..5);
            assert_eq!(view.text_length_utf16(window, cx), Some(6));
            let mut adjusted = None;
            assert_eq!(view.text_for_range(4..5, &mut adjusted, window, cx).as_deref(), Some("😀"));
            assert_eq!(adjusted, Some(3..5));

            // The IME replaces part of the old mark, and the previous prefix remains provisional.
            view.replace_and_mark_text_in_range(Some(3..5), "字", None, window, cx);
            assert_eq!(view.marked_text_range(window, cx), Some(3..4));
            assert_eq!(view.selected_text_range(false, window, cx).unwrap().range, 4..4);
            assert_eq!(view.source(), source);
            assert_eq!(view.input_text(), "前かな字後");
        }).unwrap();
        assert!(events.borrow().is_empty());

        editor.update(cx, |view, window, cx| {
            // The commit extends from the mark into the committed suffix.
            view.replace_text_in_range(Some(3..5), "漢字", window, cx);
            assert_eq!(view.marked_text_range(window, cx), None);
            assert_eq!(view.source(), "前かな漢字");
        }).unwrap();
        assert_eq!(*events.borrow(), [SourceEdit {
            range: SourceRange::new(3, source.len()),
            replacement: "かな漢字".into(),
        }]);
        editor.update(cx, |view, _, cx| {
            view.history(false, cx);
            assert_eq!(view.source(), source);
            view.history(true, cx);
            assert_eq!(view.source(), "前かな漢字");
        }).unwrap();
        let mut mirror = source.to_owned();
        for event in events.borrow().iter() {
            event.apply_to(&mut mirror).unwrap();
        }
        assert_eq!(mirror, "前かな漢字");
        assert_eq!(events.borrow().len(), 3);
    }

    #[gpui::test]
    fn cancellation_restores_direction_and_preserves_history(cx: &mut TestAppContext) {
        let source = "a\r\nb";
        let editor = editor(cx, source);
        let (events, _subscription) = edits(cx, editor);
        editor.update(cx, |view, window, cx| {
            view.selection = Selection {
                anchor: SourcePoint::new(3, Affinity::Before),
                head: SourcePoint::new(1, Affinity::After),
            };
            let original = view.selection();
            for cancel in ["windows", "wayland", "empty update", "undo"] {
                view.replace_and_mark_text_in_range(None, "仮", None, window, cx);
                match cancel {
                    "windows" => view.replace_text_in_range(None, "", window, cx),
                    "wayland" => view.replace_text_in_range(Some(1..2), "", window, cx),
                    "empty update" => view.replace_and_mark_text_in_range(None, "", None, window, cx),
                    _ => view.history(false, cx),
                }
                assert_eq!(view.marked_text_range(window, cx), None);
                assert_eq!(view.selection(), original);
                assert_eq!(view.source(), source);
            }
            view.replace_text_in_range(None, "", window, cx);
            view.history(false, cx);
            assert_eq!(view.source(), source);
            assert_eq!(view.selection(), original);
            view.replace_and_mark_text_in_range(None, "仮", None, window, cx);
            view.unmark_text(window, cx);
            assert_eq!(view.marked_text_range(window, cx), None);
            if cfg!(target_os = "macos") {
                assert_eq!(view.source(), "a仮b");
                view.history(false, cx);
            } else {
                assert_eq!(view.selection(), original);
                assert_eq!(view.source(), source);
            }
        }).unwrap();
        assert_eq!(events.borrow().len(), if cfg!(target_os = "macos") { 2 } else { 0 });
    }

    #[gpui::test]
    fn composition_stays_in_open_heading_and_formula_source(cx: &mut TestAppContext) {
        let source = r"\section{見出し} $x+1$ $y$";
        let editor = editor(cx, source);
        editor.update(cx, |view, window, cx| {
            let formula = source.find("x+1").unwrap();
            for (at, expected) in [
                (source.find("見").unwrap(), r"\section{仮見出し}"),
                (formula, "$仮x+1$"),
            ] {
                let at = source[..at].encode_utf16().count();
                view.set_selected_text_range(at..at, window, cx);
                view.replace_and_mark_text_in_range(None, "仮", Some(0..0), window, cx);
                let parts = view.display_parts();
                assert!(parts.iter().any(|part| {
                    matches!(part.kind, PartKind::Text(TextStyle::Source))
                        && part.text.contains(expected)
                }));
                assert!(parts.iter().any(|part| {
                    matches!(part.kind, PartKind::Math { .. })
                        && part.text == "$y$"
                        && part.span.slice(view.input_text()) == Some("$y$")
                }));
                let element = Bounds::new(point(px(40.), px(30.)), size(px(480.), px(280.)));
                let start = view.bounds_for_range(at..at + 1, element, window, cx).unwrap();
                view.replace_and_mark_text_in_range(None, "asdf", None, window, cx);
                let end = view.bounds_for_range(at..at + 4, element, window, cx).unwrap();
                assert_eq!(start.top(), end.top());
                assert_eq!(end.size.width, px(1.));
                assert!(end.left() > start.left());
                assert!(start.top() >= element.top());
                view.replace_text_in_range(None, "", window, cx);
            }
        }).unwrap();
    }

    #[gpui::test]
    fn formula_preview_tracks_preedit_and_implicit_commit(cx: &mut TestAppContext) {
        use crate::projection::open_formula_body;

        let source = r"See $\frac{1}{2}$.";
        let editor = editor(cx, source);
        let (events, _subscription) = edits(cx, editor);
        let at = source.find('1').unwrap();
        editor.update(cx, |view, window, cx| {
            view.set_selected_text_range(at..at + 1, window, cx);
            let body = |view: &SudaRe| {
                open_formula_body(
                    view.buffer.snapshot(),
                    view.selection,
                    view.composition.as_ref().map(|mark| (mark, view.input_text())),
                )
            };
            assert_eq!(body(view).as_deref(), Some(r"\frac{1}{2}"));
            view.replace_and_mark_text_in_range(None, "3", None, window, cx);
            assert_eq!(body(view).as_deref(), Some(r"\frac{3}{2}"));
            assert_eq!(view.source(), source);
            view.replace_and_mark_text_in_range(None, r"\unknown", None, window, cx);
            assert_eq!(body(view), None);
            view.replace_text_in_range(None, "4", window, cx);
            assert_eq!(body(view).as_deref(), Some(r"\frac{4}{2}"));
        }).unwrap();
        assert_eq!(*events.borrow(), [SourceEdit {
            range: SourceRange::new(at, at + 1),
            replacement: "4".into(),
        }]);
    }

}
