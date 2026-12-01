use gpui_kit::{
    Bounds, Context, Entity, EntityInputHandler, Focusable, MouseButton, Render, Subscription,
    TitlebarOptions, Window,
    WindowBounds, WindowOptions, application, div, prelude::*, px, rgb, size,
};
use sudare_gpui::{SourceEdit, SudaRe, SudaReOptions, Theme, ViewMode};

const SAMPLE: &str = include_str!("sample.tex");

#[derive(Clone, Copy)]
enum ImeSample {
    Heading,
    Formula,
}

struct Demo {
    editor: Entity<SudaRe>,
    mirror: String,
    edit_count: usize,
    in_sync: bool,
    mode: ViewMode,
    dark: bool,
    _edits: Subscription,
}

impl Demo {
    fn new(window: &mut Window, cx: &mut Context<Self>, ime_sample: Option<ImeSample>) -> Self {
        let editor = cx.new(|cx| SudaRe::new(SAMPLE.into(), SudaReOptions::default(), cx));
        let edits = cx.subscribe(&editor, |demo: &mut Self, editor, edit: &SourceEdit, cx| {
            demo.edit_count += 1;
            let applied = edit.apply_to(&mut demo.mirror);
            demo.in_sync = applied.is_ok() && demo.mirror == editor.read(cx).source();
            eprintln!(
                "edit {}: {}..{} -> {:?} [{}]",
                demo.edit_count, edit.range.start, edit.range.end, edit.replacement,
                if demo.in_sync { "in sync" } else { "out of sync" },
            );
            cx.notify();
        });
        let focus = editor.read(cx).focus_handle(cx);
        window.focus(&focus, cx);
        if let Some(sample) = ime_sample {
            let (range_start, range_len, preedit, selected) = match sample {
                ImeSample::Heading => (SAMPLE.find("Fractions").unwrap(), "Fractions".len(), "ぶんすう", 2..4),
                ImeSample::Formula => (SAMPLE.find("{1}").unwrap() + 1, 1, "3", 1..1),
            };
            let start = SAMPLE[..range_start].encode_utf16().count();
            editor.update(cx, |view, cx| {
                view.set_selected_text_range(start..start + range_len, window, cx);
                view.replace_and_mark_text_in_range(None, preedit, Some(selected), window, cx);
            });
        }
        Self {
            editor,
            mirror: SAMPLE.into(),
            edit_count: 0,
            in_sync: true,
            mode: ViewMode::Mixed,
            dark: false,
            _edits: edits,
        }
    }
}

impl Render for Demo {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let toggle_mode = cx.listener(|demo, _, window, cx| {
            demo.mode = match demo.mode {
                ViewMode::Mixed => ViewMode::Source,
                ViewMode::Source => ViewMode::Mixed,
            };
            demo.editor.update(cx, |editor, cx| {
                editor.set_view_mode(demo.mode, cx);
                let focus = editor.focus_handle(cx);
                window.focus(&focus, cx);
            });
            cx.notify();
        });
        let toggle_theme = cx.listener(|demo, _, _, cx| {
            demo.dark = !demo.dark;
            let theme = if demo.dark { Theme::dark() } else { Theme::light() };
            demo.editor.update(cx, |editor, cx| editor.set_theme(theme, cx));
            cx.notify();
        });
        let theme = *self.editor.read(cx).theme();
        let (chrome, chrome_border, button, button_border) = if self.dark {
            (rgb(0x242d3a), rgb(0x445469), rgb(0x303e50), rgb(0x64748b))
        } else {
            (rgb(0xeaf0f5), rgb(0xd4dfe9), rgb(0xffffff), rgb(0xc9d9e7))
        };
        let theme_label = if self.dark { "Light theme" } else { "Dark theme" };
        let mode_label = match self.mode {
            ViewMode::Mixed => "Show full source",
            ViewMode::Source => "Show mixed view",
        };
        let status = if self.in_sync { "Host buffer in sync" } else { "Host buffer out of sync" };
        div()
            .flex()
            .flex_col()
            .size_full()
            .bg(theme.background)
            .text_color(theme.text)
            .child(
                div()
                    .flex()
                    .flex_none()
                    .min_h(px(56.))
                    .px_6()
                    .items_center()
                    .justify_between()
                    .bg(chrome)
                    .border_b_1()
                    .border_color(chrome_border)
                    .child(div().text_lg().child("SudaRe"))
                    .child(
                        div()
                            .flex()
                            .gap_3()
                            .child(
                                div()
                                    .id("toggle-theme")
                                    .px_3()
                                    .py_1()
                                    .rounded_md()
                                    .bg(button)
                                    .border_1()
                                    .border_color(button_border)
                                    .cursor_pointer()
                                    .on_mouse_down(MouseButton::Left, toggle_theme)
                                    .child(theme_label),
                            )
                            .child(
                                div()
                                    .id("toggle-source")
                                    .px_3()
                                    .py_1()
                                    .rounded_md()
                                    .bg(button)
                                    .border_1()
                                    .border_color(button_border)
                                    .cursor_pointer()
                                    .on_mouse_down(MouseButton::Left, toggle_mode)
                                    .child(mode_label),
                            ),
                    ),
            )
            .child(div().flex_1().min_h_0().child(self.editor.clone()))
            .child(
                div()
                    .flex_none()
                    .px_6()
                    .py_2()
                    .bg(chrome)
                    .border_t_1()
                    .border_color(chrome_border)
                    .text_sm()
                    .text_color(theme.muted_text)
                    .child(format!("{status}  |  {} edits", self.edit_count)),
            )
    }
}

fn main() {
    let ime_sample = std::env::args().find_map(|arg| match arg.as_str() {
        "--ime-sample" => Some(ImeSample::Heading),
        "--ime-formula-sample" => Some(ImeSample::Formula),
        _ => None,
    });
    application().run(move |cx| {
        let bounds = Bounds::centered(None, size(px(800.), px(575.)), cx);
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: Some(TitlebarOptions {
                    title: Some("SudaRe demo".into()),
                    ..Default::default()
                }),
                ..Default::default()
            },
            |window, cx| cx.new(|cx| Demo::new(window, cx, ime_sample)),
        )
        .expect("open the SudaRe demo window");
        cx.activate(true);
    });
}
