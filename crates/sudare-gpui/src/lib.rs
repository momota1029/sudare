//! An embeddable, source-backed LaTeX editor for GPUI.

mod input;
mod layout;
mod math;
mod projection;

use gpui_kit::{
    App, ClipboardItem, Context, CursorStyle, EventEmitter, FocusHandle, Focusable, Global,
    KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent, Pixels, Render, Window, div,
    prelude::*, px, rgb,
};

pub use sudare_core::{Affinity, EditError, Selection, SourceEdit, SourcePoint, SourceRange};
use sudare_core::EditBuffer;

use layout::{DocumentElement, Geometry};

/// Selects approximate typesetting or a verbatim view of the full source.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ViewMode {
    #[default]
    Mixed,
    Source,
}

/// Controls formula drawing and wrapping in the document view.
#[derive(Clone, Copy, Debug)]
pub struct SudaReOptions {
    /// Typeset supported formulas when neither selection endpoint is inside them.
    pub math_preview: bool,
    /// Wrap text at the available width.
    pub wrap: bool,
}

impl Default for SudaReOptions {
    fn default() -> Self {
        Self { math_preview: true, wrap: true }
    }
}

struct RegisteredFonts;
impl Global for RegisteredFonts {}

/// A GPUI view that owns its source and reports each effective replacement as a [SourceEdit].
pub struct SudaRe {
    buffer: EditBuffer,
    mode: ViewMode,
    options: SudaReOptions,
    selection: Selection,
    focus: FocusHandle,
    geometry: Option<Geometry>,
    dragging: bool,
    desired_x: Option<Pixels>,
}

impl SudaRe {
    /// Creates an editor with its caret before the first source byte.
    pub fn new(source: String, options: SudaReOptions, cx: &mut Context<Self>) -> Self {
        if !cx.has_global::<RegisteredFonts>() {
            math::register_fonts(cx);
            cx.set_global(RegisteredFonts);
        }
        Self {
            buffer: EditBuffer::new(source),
            mode: ViewMode::Mixed,
            options,
            selection: collapsed(SourcePoint::new(0, Affinity::Before)),
            focus: cx.focus_handle(),
            geometry: None,
            dragging: false,
            desired_x: None,
        }
    }

    /// Returns the authoritative UTF-8 LaTeX source.
    pub fn source(&self) -> &str {
        self.buffer.source()
    }

    /// Returns the source selection, including its direction and boundary affinities.
    pub fn selection(&self) -> Selection {
        self.selection
    }

    /// Changes the presentation while retaining the current source selection.
    pub fn set_view_mode(&mut self, mode: ViewMode, cx: &mut Context<Self>) {
        if self.mode != mode {
            self.mode = mode;
            self.geometry = None;
            self.desired_x = None;
            cx.notify();
        }
    }

    /// Installs a host document, resets selection and history, and emits no edit event.
    pub fn replace_document(&mut self, source: String, cx: &mut Context<Self>) {
        self.buffer.replace_document(source);
        self.selection = collapsed(SourcePoint::new(0, Affinity::Before));
        self.geometry = None;
        self.dragging = false;
        self.desired_x = None;
        cx.notify();
    }

    /// Applies a byte-range replacement, emitting one event after each effective change.
    pub fn replace_range(
        &mut self,
        range: SourceRange,
        replacement: String,
        cx: &mut Context<Self>,
    ) -> Result<(), EditError> {
        let end = range.start.saturating_add(replacement.len());
        if let Some(event) = self.buffer.apply(SourceEdit { range, replacement })? {
            self.geometry = None;
            cx.emit(event);
        }
        self.set_head(SourcePoint::new(end, Affinity::After), false, cx);
        Ok(())
    }

    fn set_head(&mut self, point: SourcePoint, extend: bool, cx: &mut Context<Self>) {
        let Ok(point) = point.snap_grapheme(self.source()) else {
            return;
        };
        self.selection = if extend {
            Selection { head: point, ..self.selection }
        } else {
            collapsed(point)
        };
        self.desired_x = None;
        cx.notify();
    }

    fn move_horizontally(&mut self, forward: bool, extend: bool, cx: &mut Context<Self>) {
        let range = self.selection.range();
        if !extend && range.start != range.end {
            let point = if forward {
                SourcePoint::new(range.end, Affinity::After)
            } else {
                SourcePoint::new(range.start, Affinity::Before)
            };
            self.set_head(point, false, cx);
            return;
        }

        let formula_entry = self.geometry.as_ref().and_then(|geometry| {
            self.buffer.snapshot().nodes().iter().find_map(|node| {
                let next = projection::math_step(node, self.selection, forward, extend)?;
                geometry.layout.has_formula(node.span).then_some(next)
            })
        });
        let point = formula_entry.unwrap_or_else(|| self.adjacent(self.selection.head, forward));
        self.set_head(point, extend, cx);
    }

    fn adjacent(&self, from: SourcePoint, forward: bool) -> SourcePoint {
        if forward {
            from.next_grapheme(self.source()).expect("valid selection")
        } else {
            from.previous_grapheme(self.source()).expect("valid selection")
        }
    }

    fn move_vertically(&mut self, down: bool, extend: bool, cx: &mut Context<Self>) {
        let next = self.geometry.as_ref().and_then(|geometry| {
            geometry.layout.move_vertically(self.selection.head, down, self.desired_x, extend)
        });
        if let Some((point, x)) = next {
            self.set_head(point, extend, cx);
            self.desired_x = Some(x);
        }
    }

    fn delete(&mut self, forward: bool, cx: &mut Context<Self>) {
        let mut range = self.selection.range();
        if range.start == range.end {
            let adjacent = self.adjacent(self.selection.head, forward).byte;
            range = SourceRange::new(range.start.min(adjacent), range.end.max(adjacent));
        }
        self.replace_range(range, String::new(), cx).expect("valid selection");
    }

    fn copy(&self, cx: &mut Context<Self>) {
        let text = self.selection.range().slice(self.source()).unwrap();
        if !text.is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(text.to_owned()));
        }
    }

    fn history(&mut self, redo: bool, cx: &mut Context<Self>) {
        let event = if redo { self.buffer.redo() } else { self.buffer.undo() };
        if let Some(event) = event {
            self.geometry = None;
            let end = event.range.start + event.replacement.len();
            self.set_head(SourcePoint::new(end, Affinity::After), false, cx);
            cx.emit(event);
        }
    }

    fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if !self.focus.is_focused(window) {
            return;
        }
        let key = event.keystroke.key.as_str();
        let modifiers = event.keystroke.modifiers;
        let extend = modifiers.shift;
        if (modifiers.control || modifiers.platform) && !modifiers.alt {
            match key {
                "a" => {
                    self.selection = Selection {
                        anchor: SourcePoint::new(0, Affinity::Before),
                        head: SourcePoint::new(self.source().len(), Affinity::After),
                    };
                    self.desired_x = None;
                    cx.notify();
                }
                "c" => self.copy(cx),
                "x" => {
                    if self.selection.range().start != self.selection.range().end {
                        self.copy(cx);
                        self.delete(false, cx);
                    }
                }
                "v" => {
                    if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
                        self.replace_range(self.selection.range(), text, cx)
                            .expect("valid selection");
                    }
                }
                "z" => self.history(extend, cx),
                "y" => self.history(true, cx),
                "home" => self.set_head(SourcePoint::new(0, Affinity::Before), extend, cx),
                "end" => {
                    self.set_head(SourcePoint::new(self.source().len(), Affinity::After), extend, cx);
                }
                _ => return,
            }
        } else if !modifiers.alt && !modifiers.control && !modifiers.platform {
            match key {
                "left" => self.move_horizontally(false, extend, cx),
                "right" => self.move_horizontally(true, extend, cx),
                "up" => self.move_vertically(false, extend, cx),
                "down" => self.move_vertically(true, extend, cx),
                "home" | "end" => {
                    if let Some(geometry) = &self.geometry {
                        let caret = geometry.layout.bounds(self.selection.head, self.selection.head.byte);
                        let x = if key == "home" { px(-1.) } else { px(f32::MAX) };
                        let point = geometry.layout.point_at(gpui_kit::point(x, caret.top()), true);
                        self.set_head(point, extend, cx);
                    }
                }
                "backspace" => self.delete(false, cx),
                "delete" => self.delete(true, cx),
                "enter" | "tab" => {
                    let text = if key == "enter" { "\n" } else { "\t" };
                    self.replace_range(self.selection.range(), text.into(), cx)
                        .expect("valid selection");
                }
                _ => return,
            }
        } else {
            return;
        }
        window.notify_text_input_changed(&self.focus);
        cx.stop_propagation();
    }

    fn mouse_down(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus, cx);
        self.dragging = true;
        if let Some(geometry) = &self.geometry {
            let extend = event.modifiers.shift;
            let point = geometry.layout.point_at(event.position - geometry.origin, extend);
            self.set_head(point, extend, cx);
            window.notify_text_selection_changed(&self.focus);
        }
    }

    fn mouse_move(&mut self, event: &MouseMoveEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.dragging && event.pressed_button == Some(MouseButton::Left) {
            if let Some(geometry) = &self.geometry {
                let point = geometry.layout.point_at(event.position - geometry.origin, true);
                self.set_head(point, true, cx);
                window.notify_text_selection_changed(&self.focus);
            }
        }
    }
}

fn collapsed(point: SourcePoint) -> Selection {
    Selection { anchor: point, head: point }
}

impl Focusable for SudaRe {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl EventEmitter<SourceEdit> for SudaRe {}

impl Render for SudaRe {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let parts = projection::parts(
            self.buffer.snapshot(),
            self.selection,
            self.mode == ViewMode::Mixed,
            self.options.math_preview,
        );
        div()
            .id("sudare")
            .size_full()
            .overflow_scroll()
            .p_6()
            .bg(rgb(0xfffcf6))
            .cursor(CursorStyle::IBeam)
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key_down))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::mouse_down))
            .on_mouse_move(cx.listener(Self::mouse_move))
            .on_mouse_up(MouseButton::Left, cx.listener(|view, _, _, _| view.dragging = false))
            .on_mouse_up_out(MouseButton::Left, cx.listener(|view, _, _, _| view.dragging = false))
            .child(DocumentElement { view: cx.entity(), parts: parts.into(), wrap: self.options.wrap })
    }
}
