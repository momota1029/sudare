use gpui_kit::{
    Bounds, Context, Entity, Render, TitlebarOptions, Window, WindowBounds, WindowOptions,
    application, div, prelude::*, px, rgb, size,
};
use sudare_gpui::{MathBackend, SelectableMath};
const SAMPLES: &[&str] = &[
    "a+b=c",
    "x^2+y_1",
    r"\frac{a+b}{c-d}",
    r"\frac{1}{1+\frac{1}{x}}",
    r"\sqrt{x^2+y^2}",
    r"\left(\frac{a}{b}\right)",
    r"\alpha+\beta=\gamma",
    r"\mathrm{sin}x+\mathbf{v}",
    r"\sum_{i=1}^{n}i^2",
    r"\int_0^1 x^2",
    r"\int\limits_{a}^{b}f(x)",
    r"a\leq b\neq c",
    "α_{β}^{γ}+1",
    r"x^{y_2}+z",
    r"\left[\sqrt{\frac{a}{b}}\right]",
    r"\hat{x}+1",
    r"\unknown{y}",
    r"\left\{\sqrt{\sqrt{\frac{\frac{a}{b}}{\frac{c}{d}}}}\right\}",
    r"\sqrt{\sqrt{\sqrt{\frac{\frac{a}{b}}{\frac{c}{d}}}}}",
    r"\left.\frac{a}{b}\right|",
    r"\hat{x}+\bar{x}+\vec{v}+\dot{x}+\ddot{x}+\tilde{x}",
    r"\widehat{abc}+\widetilde{abcdefgh}",
    r"\overline{\frac{a}{b}}+\underline{x_g}",
    r"\hat{α}+\widehat{x+y}",
    r"a\to b\leftarrow c\Rightarrow d\Leftarrow e",
    r"a\leftrightarrow b\Leftrightarrow c\mapsto d\uparrow e\downarrow f",
    r"\forall x\in A\subseteq B,\exists y\notin C",
    r"\partial f+\nabla g+\infty+\ldots+\cdots",
    r"A\cup B\cap C\subset D\times E\cdot F\pm G",
    r"\sin x+\cos x+\log x",
    r"\lim_{x\to0}\frac{\sin x}{x}=1",
    r"\text{if }x\in A\quad x\,y\!z",
    r"\begin{matrix}a+b&c\\d&e\end{matrix}",
    r"\begin{pmatrix}a&b\\c&d\end{pmatrix}",
    r"\begin{bmatrix}\frac{a}{b}&x\\y&\sqrt{z}\end{bmatrix}",
    r"\begin{vmatrix}a&b\\c&d\end{vmatrix}",
    r"f(x)=\begin{cases}x^2&\text{if }x>0\\0&\text{otherwise}\end{cases}",
    r"\begin{aligned}a&=b+c\\xyz&=d\end{aligned}",
    r"\begin{pmatrix}\begin{matrix}a\\b\end{matrix}&c\\d&e\end{pmatrix}",
    r"\begin{bmatrix}a&b\\c&d\\e&f\\g&h\end{bmatrix}",
    r"\[\sum_{i=1}^n\frac{1}{i}\]",
    r"$$\frac{a+b}{c+d}=x$$",
    r"\begin{equation}\frac{a}{b}=c\tag{A}\label{eq:a}\end{equation}",
    r"\begin{align}a+b&=c+d\\&=e+f\\&=g\end{align}",
    r"\begin{align*}f(x)&=\frac{1}{1+\frac{1}{x}}\\&=\frac{x}{x+1}\end{align*}",
    r"\begin{align}f(x)&=\begin{cases}x&x>0\\0&x\le0\end{cases}\\g(x)&=f(x)+1\end{align}",
    r"\begin{split}a+b&=c\\&=d+e\end{split}",
    r"\begin{alignedat}{2}a&=b&c&=d\\xyz&=w&u&=v\end{alignedat}",
    r"\begin{gather*}a+b=c\\\sum_{i=1}^n i=\frac{n(n+1)}{2}\end{gather*}",
    r"\begin{multline}a+b+c+d\\=e+f\\=g\end{multline}",
    r"\[\begin{aligned}x&=\frac{a}{b}\\y&=\sum_{i=1}^{n}i\end{aligned}\]",
    r"\begin{align}a&=b\tag{1}\label{eq:first}\\c&=d\nonumber\notag\end{align}",
    r"\[\sqrt[3]{x}\]",
];
struct Compare {
    rows: Vec<(Entity<SelectableMath>, Entity<SelectableMath>)>,
    start: usize,
}
impl Compare {
    fn new(cx: &mut Context<Self>) -> Self {
        let start = std::env::var("MATH_START")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(0);
        let rows = SAMPLES
            .iter()
            .skip(start)
            .take(8)
            .enumerate()
            .map(|(local, source)| {
                let contextual = start + local >= 40;
                let document = if contextual {
                    format!("日本語\n{source}\n結び")
                } else {
                    (*source).into()
                };
                let offset = if contextual { "日本語\n".len() } else { 0 };
                let range = sudare_core::SourceRange::new(offset, offset + source.len());
                (
                    cx.new(|cx| {
                        let mut view =
                            SelectableMath::new(String::new(), true, MathBackend::InHouse, 28., cx);
                        view.set_document(document.clone(), range, cx);
                        view
                    }),
                    cx.new(|cx| {
                        let mut view =
                            SelectableMath::new(String::new(), true, MathBackend::RaTeX, 28., cx);
                        view.set_document(document.clone(), range, cx);
                        view
                    }),
                )
            })
            .collect();
        Self { rows, start }
    }
}
impl Render for Compare {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let mut page = div()
            .size_full()
            .bg(rgb(0xf9fafb))
            .text_color(rgb(0x20252b))
            .flex()
            .flex_col()
            .child(div().h(px(50.)).p_3().text_size(px(22.)).child(
                "SudaRe math prototype — click inside a formula; Space grows; Ctrl-C copies",
            ))
            .child(
                div()
                    .flex()
                    .h(px(34.))
                    .text_size(px(16.))
                    .child(div().w(px(420.)).pl_3().child("Source (numbered samples)"))
                    .child(
                        div()
                            .w(px(480.))
                            .pl_3()
                            .child("In-house / structural selection"),
                    )
                    .child(div().w(px(480.)).pl_3().child("RaTeX reference")),
            );
        for (i, (own, reference)) in self.rows.iter().enumerate() {
            page = page.child(
                div()
                    .flex()
                    .min_h(px(108.))
                    .flex_shrink_0()
                    .border_t_1()
                    .border_color(rgb(0xdce2e7))
                    .child(div().w(px(420.)).p_3().text_size(px(14.)).child(format!(
                        "{:02}  {}",
                        self.start + i + 1,
                        SAMPLES[self.start + i]
                    )))
                    .child(div().w(px(480.)).child(own.clone()))
                    .child(
                        div()
                            .w(px(480.))
                            .border_l_1()
                            .border_color(rgb(0xdce2e7))
                            .child(reference.clone()),
                    ),
            );
        }
        page
    }
}
fn main() {
    application().run(|cx| {
        let bounds = Bounds::centered(None, size(px(1380.), px(1600.)), cx);
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: Some(TitlebarOptions {
                    title: Some("SudaRe math comparison".into()),
                    ..Default::default()
                }),
                ..Default::default()
            },
            |_, cx| cx.new(Compare::new),
        )
        .expect("open comparison");
        cx.activate(true);
    });
}
