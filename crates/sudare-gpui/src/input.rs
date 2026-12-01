use std::ops::Range;

use gpui_kit::{Bounds, Context, EntityInputHandler, Pixels, Point, UTF16Selection, Window};

use crate::{Affinity, SourcePoint, SourceRange, SudaRe};

impl EntityInputHandler for SudaRe {
    fn text_for_range(
        &mut self,
        range: Range<usize>,
        adjusted: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let span = from_utf16(self.source(), range);
        *adjusted = Some(to_utf16(self.source(), span));
        span.slice(self.source()).map(str::to_owned)
    }

    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: to_utf16(self.source(), self.selection.range()),
            reversed: self.selection.head.byte < self.selection.anchor.byte,
        })
    }

    fn text_length_utf16(&mut self, _: &mut Window, _: &mut Context<Self>) -> Option<usize> {
        Some(self.source().encode_utf16().count())
    }

    fn set_selected_text_range(
        &mut self,
        range: Range<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let span = from_utf16(self.source(), range);
        let anchor = SourcePoint::new(span.start, Affinity::After);
        self.set_head(anchor, false, cx);
        if span.end != span.start {
            self.set_head(SourcePoint::new(span.end, Affinity::Before), true, cx);
        }
        window.notify_text_selection_changed(&self.focus);
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        None
    }

    fn unmark_text(&mut self, _: &mut Window, _: &mut Context<Self>) {}

    fn replace_and_mark_text_in_range(
        &mut self,
        _: Option<Range<usize>>,
        _: &str,
        _: Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) {
        // The prototype handles committed input. Preedit belongs to the mixed-view IME milestone.
    }

    fn replace_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // The Windows backend also sends an empty replacement without a range on IME cancellation.
        if range.is_none() && text.is_empty() {
            return;
        }
        let range = range.map_or_else(
            || self.selection.range(),
            |range| from_utf16(self.source(), range),
        );
        if self.replace_range(range, text.into(), cx).is_ok() {
            window.notify_text_input_changed(&self.focus);
        }
    }

    fn bounds_for_range(
        &mut self,
        range: Range<usize>,
        _: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let geometry = self.geometry.as_ref()?;
        let range = from_utf16(self.source(), range);
        let at = if self.selection.head.byte == range.start {
            self.selection.head
        } else {
            SourcePoint::new(range.start, Affinity::After)
        };
        let mut bounds = geometry.layout.bounds(at, range.end);
        bounds.origin += geometry.origin;
        Some(bounds)
    }

    fn character_index_for_point(
        &mut self,
        position: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        let geometry = self.geometry.as_ref()?;
        let at = geometry.layout.point_at(position - geometry.origin, false);
        Some(self.source()[..at.byte].encode_utf16().count())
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
}
