use sudare_core::{Snapshot, SourceEdit};
use sudare_math::*;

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
];
fn partition(n: &Node, source: &str) {
    assert!(n.span.slice(source).is_some(), "{n:?}");
    if !n.children.is_empty() {
        let mut at = n.span.start;
        for c in &n.children {
            assert_eq!(c.span.start, at);
            partition(c, source);
            at = c.span.end;
        }
        assert_eq!(at, n.span.end);
    }
}
fn boxes(n: &Node, b: &BoxNode) {
    assert_eq!(n.span, b.span);
    assert_eq!(n.children.len(), b.children.len());
    for (n, b) in n.children.iter().zip(&b.children) {
        boxes(n, b);
    }
    for x in [b.rect.x, b.rect.y, b.rect.width, b.rect.height, b.width] {
        assert!(x.is_finite());
    }
}
#[test]
fn deterministic_layout_and_all_construct_ranges() {
    for s in SAMPLES {
        let n = parse(s).unwrap();
        partition(&n, s);
        assert_eq!(
            n.leaves()
                .iter()
                .map(|r| r.slice(s).unwrap())
                .collect::<String>(),
            *s
        );
        let b = layout(&n, true).unwrap();
        boxes(&n, &b);
        assert_eq!(b, layout(&parse(s).unwrap(), true).unwrap());
        assert!(b.width > 0.);
        boxes(&n, &layout(&n, false).unwrap());
    }
}
fn path_for(b: &BoxNode, s: SourceRange) -> Option<Vec<usize>> {
    for (i, c) in b.children.iter().enumerate() {
        if let Some(mut path) = path_for(c, s) {
            path.insert(0, i);
            return Some(path);
        }
    }
    (b.span == s && b.kind != Kind::Syntax).then(Vec::new)
}
#[test]
fn numerator_hit_and_growth_order() {
    let src = r"\frac{a+b}{c}";
    let b = layout(&parse(src).unwrap(), true).unwrap();
    let path = path_for(&b, SourceRange::new(6, 7)).unwrap();
    let target = b.at_path(&path).unwrap().rect;
    let mut selection = Selection::hit(
        &b,
        target.x + target.width / 2.,
        target.y + target.height / 2.,
    )
    .unwrap();
    let mut slices = vec![selection.range(&b).unwrap().slice(src).unwrap()];
    while selection.grow(&b) {
        slices.push(selection.range(&b).unwrap().slice(src).unwrap());
    }
    assert_eq!(slices, ["a", "a+b", "{a+b}", src]);
    assert!(!selection.grow(&b));
    assert!(Selection::hit(&b, -100., -100.).is_none());
}
#[test]
fn superscript_only_and_pre_edit_document_byte_range() {
    let src = "日本 $α^{β+1}$ end";
    let start = src.find('α').unwrap();
    let end = src.rfind('$').unwrap();
    let snapshot = Snapshot::parse(src.into());
    let n = parse_range(&snapshot, SourceRange::new(start, end)).unwrap();
    partition(&n, src);
    let b = layout(&n, true).unwrap();
    let start = src.find('β').unwrap();
    let selection = Selection::from_path(
        &b,
        path_for(&b, SourceRange::new(start, start + "β+1".len())).unwrap(),
    )
    .unwrap();
    assert_eq!(selection.rectangles(&b).len(), 1);
    let edit = selection.replacement(&b, "γ".into()).unwrap();
    let mut mirror = src.to_owned();
    edit.apply_to(&mut mirror).unwrap();
    assert_eq!(mirror, "日本 $α^{γ}$ end");
    assert_eq!(
        edit,
        SourceEdit {
            range: SourceRange::new(start, start + 4),
            replacement: "γ".into()
        }
    );
}
#[test]
fn unsupported_and_malformed_fall_back() {
    for s in [
        r"\unknown{x}",
        r"\begin{array}{cc}a&b\end{array}",
        r"\sqrt[3]{x}",
        r"\hat",
        r"\frac{a}",
        r"\left(x",
        r"x^^2",
        r"x^1^2",
        r"a}",
        r"\text{\unsupported}",
        r"\color{red}x",
        "日本",
        r"\newcommand{\a}{x}",
    ] {
        assert!(
            parse(s).and_then(|n| layout(&n, true)).is_err(),
            "accepted {s}"
        );
    }
    assert!(parse(&"{".repeat(100)).is_err());
}
#[test]
fn comments_spaces_and_empty_groups_are_lossless() {
    for s in [
        "",
        "  ",
        "a % ignored\n + b",
        r"\frac {}{ α }",
        "a_ {β} ^ 2",
    ] {
        let n = parse(s).unwrap();
        partition(&n, s);
        boxes(&n, &layout(&n, true).unwrap());
    }
}
fn random(seed: &mut u64) -> u64 {
    *seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
    *seed
}
fn formula(seed: &mut u64, depth: usize) -> String {
    if depth == 0 {
        return ["x", "α", "2", r"\beta"][(random(seed) % 4) as usize].into();
    }
    let op = random(seed) % 9;
    let a = formula(seed, depth - 1);
    let b = formula(seed, depth - 1);
    match op {
        0 => format!(r"\frac{{{a}}}{{{b}}}"),
        1 => format!(r"\sqrt{{{a}}}"),
        2 => format!("{{{a}}}^{{{b}}}"),
        3 => format!("{{{a}}}_{{{b}}}"),
        4 => format!(r"\left({a}+{b}\right)"),
        5 => format!(r"\mathbf{{{a}}}"),
        6 => format!(r"\sum_{{{a}}}^{{{b}}} x"),
        7 => format!("{a} % comment\n + {b}"),
        _ => format!("{{{a}}}={{{b}}}"),
    }
}
#[test]
fn randomized_lossless_round_trip() {
    let mut seed = 0x5eda_2026;
    for _ in 0..512 {
        let s = formula(&mut seed, 3);
        let n = parse(&s).unwrap();
        partition(&n, &s);
        let round = n
            .leaves()
            .iter()
            .map(|r| r.slice(&s).unwrap())
            .collect::<String>();
        assert_eq!(round, s);
        assert_eq!(parse(&round).unwrap(), n);
        boxes(&n, &layout(&n, true).unwrap());
    }
}
#[test]
fn binary_spacing_and_script_separation() {
    let width = |s| layout(&parse(s).unwrap(), false).unwrap().width;
    assert!(width("a+b") > width("a{+}b"));
    assert!(width("a=b") > width("a{=}b"));
    let b = layout(&parse("x^{a}_{b}").unwrap(), true).unwrap();
    let scripts = &b.children[0];
    let c: Vec<_> = scripts
        .children
        .iter()
        .filter(|b| matches!(b.kind, Kind::Scripts { .. }))
        .collect();
    assert!(c[0].rect.y + c[0].rect.height < c[1].rect.y);
}

#[test]
fn exact_semantic_ranges_for_each_construct() {
    for (src, needle, expected) in [
        (r"\frac{a+b}{c}", "a+b", Kind::Row),
        (r"\frac{a+b}{c}", r"\frac{a+b}{c}", Kind::Fraction),
        (r"x^{y+1}", "y+1", Kind::Row),
        (r"x_{i+1}", "i+1", Kind::Row),
        (r"\sqrt{α}", r"\sqrt{α}", Kind::Root),
        (r"\left(x+1\right)", r"\left(x+1\right)", Kind::Delimited),
        (r"\mathrm{ab}", r"\mathrm{ab}", Kind::Style(Variant::Roman)),
        (r"\mathbf{v}", r"\mathbf{v}", Kind::Style(Variant::Bold)),
        (r"\sum_{i=1}^{n}", r"\sum", Kind::Symbol('∑', Class::Op)),
        (r"\int\limits_a^b", "a", Kind::Symbol('a', Class::Ord)),
        (r"\alpha+\beta", r"\beta", Kind::Symbol('β', Class::Ord)),
        ("α+β", "β", Kind::Symbol('β', Class::Ord)),
        (r"a\leq b", r"\leq", Kind::Symbol('≤', Class::Rel)),
    ] {
        fn has(n: &Node, kind: &Kind, span: SourceRange) -> bool {
            (&n.kind == kind && n.span == span) || n.children.iter().any(|n| has(n, kind, span))
        }
        let start = src.find(needle).unwrap();
        assert!(
            has(
                &parse(src).unwrap(),
                &expected,
                SourceRange::new(start, start + needle.len())
            ),
            "{src}"
        );
    }
}
#[test]
fn limits_obey_display_style_and_explicit_override() {
    let height = |s, d| {
        let b = layout(&parse(s).unwrap(), d).unwrap();
        b.ascent + b.descent
    };
    assert!(height(r"\sum_a^b", true) > height(r"\sum_a^b", false));
    assert!(height(r"\sum\limits_a^b", false) > height(r"\sum\nolimits_a^b", false));
    assert!(height(r"\int\limits_a^b", true) > height(r"\int_a^b", true));
}

#[test]
fn stretchy_delimiters_enclose_content_and_preserve_selection() {
    for (left, right) in [
        ("(", ")"),
        ("[", "]"),
        (r"\{", r"\}"),
        ("|", "|"),
        (".", ")"),
    ] {
        for body in [
            r"\frac{a}{b}",
            r"\sqrt{\frac{a}{b}}",
            r"\frac{\frac{a}{b}}{\frac{c}{d}}",
            r"\sqrt{\sqrt{\sqrt{\frac{a}{b}}}}",
        ] {
            let src = format!(r"\left{left}{body}\right{right}");
            let n = parse(&src).unwrap();
            partition(&n, &src);
            let b = layout(&n, true).unwrap();
            boxes(&n, &b);
            let d = &b.children[0];
            let children: Vec<_> = d
                .children
                .iter()
                .filter(|x| x.kind != Kind::Syntax)
                .collect();
            let body_box = children[1];
            let distance = (body_box.ascent - 0.25).max(body_box.descent + 0.25);
            let required = (distance * 1.802).max(2. * distance - 0.5);
            for (index, visible) in [(0, left != "."), (2, true)] {
                if visible {
                    let delim = children[index];
                    assert!(delim.rect.height + 1e-8 >= required, "{src}");
                    assert!((delim.ascent - delim.descent - 0.5).abs() < 1e-8);
                    let mut selection = Selection::hit(
                        &b,
                        delim.rect.x + delim.width / 2.,
                        delim.rect.y + delim.rect.height / 2.,
                    )
                    .unwrap();
                    assert_eq!(selection.range(&b), Some(delim.span));
                    assert!(selection.grow(&b));
                    assert_eq!(selection.range(&b), Some(d.span));
                }
            }
        }
    }
}

#[test]
fn tall_radical_uses_extension_pieces_and_covers_body() {
    let src = r"\sqrt{\sqrt{\sqrt{\frac{\frac{a}{b}}{\frac{c}{d}}}}}";
    let n = parse(src).unwrap();
    partition(&n, src);
    let b = layout(&n, true).unwrap();
    let root = &b.children[0];
    assert!(root.primitives.iter().any(|p| matches!(
        p,
        Primitive::Glyph {
            character: '\u{e000}',
            ..
        }
    )));
    let body = root
        .children
        .iter()
        .find(|c| c.kind != Kind::Syntax)
        .unwrap();
    assert!(root.ascent > body.ascent);
    assert!(root.descent >= body.descent);
    boxes(&n, &b);
}

#[test]
fn accents_keep_byte_ranges_and_grow_from_body() {
    for command in [
        "hat",
        "bar",
        "vec",
        "dot",
        "ddot",
        "tilde",
        "widehat",
        "widetilde",
        "overline",
        "underline",
    ] {
        let src = format!("\\{command}{{α}}");
        let n = parse(&src).unwrap();
        partition(&n, &src);
        let b = layout(&n, true).unwrap();
        boxes(&n, &b);
        let start = src.find('α').unwrap();
        let range = SourceRange::new(start, start + 'α'.len_utf8());
        let target = b.at_path(&path_for(&b, range).unwrap()).unwrap().rect;
        let mut selection = Selection::hit(
            &b,
            target.x + target.width / 2.,
            target.y + target.height / 2.,
        )
        .unwrap();
        assert_eq!(selection.range(&b), Some(range));
        while selection.range(&b) != Some(n.span) {
            assert!(selection.grow(&b));
        }
        assert!(matches!(b.children[0].kind, Kind::Accent(_)));
    }
    let b = layout(&parse(r"\widehat{abcdefgh}").unwrap(), true).unwrap();
    let accent = &b.children[0];
    assert!(
        accent
            .primitives
            .iter()
            .any(|p| matches!(p, Primitive::Glyph { x_scale, .. } if *x_scale > 1.))
    );
}

#[test]
fn accent_uses_single_character_skew_and_rule_clearance() {
    let b = layout(&parse(r"\hat x").unwrap(), true).unwrap();
    let accent = &b.children[0];
    let base = accent
        .children
        .iter()
        .find(|c| c.kind != Kind::Syntax)
        .unwrap();
    let Primitive::Glyph { x, .. } = accent.primitives[0] else {
        panic!()
    };
    let body_m = ratex_font::get_char_metrics(ratex_font::FontId::MathItalic, 'x' as u32).unwrap();
    let hat_m = ratex_font::get_char_metrics(ratex_font::FontId::MainRegular, 'ˆ' as u32).unwrap();
    assert!((x - ((base.width - hat_m.width) / 2. + body_m.skew)).abs() < 1e-8);
    for src in [r"\overline{\frac{a}{b}}", r"\underline{x_g}"] {
        let b = layout(&parse(src).unwrap(), true).unwrap();
        let a = &b.children[0];
        let body = a.children.iter().find(|c| c.kind != Kind::Syntax).unwrap();
        let Primitive::Rule(r) = a.primitives[0] else {
            panic!()
        };
        assert!(r.y + r.height < body.rect.y || r.y > body.rect.y + body.rect.height);
    }
}

#[test]
fn symbols_operators_text_and_spacing() {
    let symbols = r"\to\rightarrow\leftarrow\Rightarrow\Leftarrow\leftrightarrow\Leftrightarrow\mapsto\uparrow\downarrow\infty\partial\nabla\forall\exists\in\notin\subset\subseteq\cup\cap\times\cdot\pm\ldots\cdots";
    for src in [
        symbols,
        r"\text{if }x\in A",
        r"\sin x+\cos x+\log x",
        r"\lim_{x\to0}x",
        r"\sin\limits_{a}^{b}x",
        r"\text{a {b} \% c}",
        r"x\,y\:z\;w\!t\quad u\qquad v",
    ] {
        let n = parse(src).unwrap();
        partition(&n, src);
        let b = layout(&n, true).unwrap();
        boxes(&n, &b);
    }
    let width = |src| layout(&parse(src).unwrap(), true).unwrap().width;
    assert!((width(r"a\quad b") - width("ab") - 1.).abs() < 1e-8);
    assert!((width(r"a\!b") - width("ab") + 1. / 6.).abs() < 1e-8);
    assert!((width(r"a\,+b") - width("a+b") - 1. / 6.).abs() < 1e-8);
    assert!(width(r"\text{a b}") > width(r"\text{ab}"));
    assert!(parse(r"\text{\unsupported}").is_err());
    let lim = layout(&parse(r"\lim_{x\to0}x").unwrap(), true).unwrap();
    let inline = layout(&parse(r"\lim_{x\to0}x").unwrap(), false).unwrap();
    assert!(lim.descent > inline.descent);
}

#[test]
fn text_and_limit_nodes_have_selection_ranges() {
    let src = r"\text{if }\lim_{x\to0}x";
    let n = parse(src).unwrap();
    let b = layout(&n, true).unwrap();
    let target = SourceRange::new(6, 7);
    let rect = b.at_path(&path_for(&b, target).unwrap()).unwrap().rect;
    let mut selection =
        Selection::hit(&b, rect.x + rect.width / 2., rect.y + rect.height / 2.).unwrap();
    assert_eq!(selection.range(&b), Some(target));
    assert!(selection.grow(&b));
    assert_eq!(selection.range(&b).unwrap().slice(src), Some(r"\text{if }"));
    let limit_start = src.find("x\\to").unwrap();
    let range = SourceRange::new(limit_start, limit_start + 1);
    let rect = b.at_path(&path_for(&b, range).unwrap()).unwrap().rect;
    assert_eq!(
        Selection::hit(&b, rect.x + rect.width / 2., rect.y + rect.height / 2.)
            .unwrap()
            .range(&b),
        Some(range)
    );
}

#[test]
fn matrix_cells_rows_and_environment_partition_source() {
    for env in [
        "matrix", "pmatrix", "bmatrix", "vmatrix", "cases", "aligned",
    ] {
        let src = format!(r"\begin{{{env}}}α+β&\frac{{a}}{{b}}\\c&d\end{{{env}}}");
        let n = parse(&src).unwrap();
        partition(&n, &src);
        assert_eq!(
            n.leaves()
                .iter()
                .map(|r| r.slice(&src).unwrap())
                .collect::<String>(),
            src
        );
        let b = layout(&n, true).unwrap();
        boxes(&n, &b);
        let matrix = &b.children[0];
        let rows: Vec<_> = matrix
            .children
            .iter()
            .filter(|c| c.kind == Kind::MatrixRow)
            .collect();
        assert_eq!(rows.len(), 2);
        assert!(rows[0].rect.y + rows[0].rect.height <= rows[1].rect.y + 1e-8);
        let cells: Vec<_> = rows[0]
            .children
            .iter()
            .filter(|c| c.kind == Kind::MatrixCell)
            .collect();
        assert_eq!(cells.len(), 2);
        let mut sel = Selection::from_path(&b, path_for(&b, cells[0].span).unwrap()).unwrap();
        assert_eq!(sel.range(&b).unwrap().slice(&src), Some("α+β"));
        assert!(sel.grow(&b));
        assert_eq!(sel.range(&b), Some(rows[0].span));
        assert!(sel.grow(&b));
        assert_eq!(sel.range(&b), Some(matrix.span));
        assert_eq!(sel.range(&b).unwrap().slice(&src), Some(src.as_str()));
    }
    for src in [
        r"\begin{matrix}&a\\b&\end{matrix}",
        r"\begin{pmatrix}\begin{matrix}a\\b\end{matrix}&c\end{pmatrix}",
        r"\begin{matrix}a\\\end{matrix}",
    ] {
        let n = parse(src).unwrap();
        partition(&n, src);
        boxes(&n, &layout(&n, true).unwrap());
    }
    for src in [
        r"\begin{matrix}a\end{pmatrix}",
        r"\begin{matrix}a",
        r"\begin{array}{cc}a&b\end{array}",
        r"a&b",
        r"\begin{matrix}a\\[2pt]b\end{matrix}",
    ] {
        assert!(parse(src).is_err(), "{src}");
    }
}

#[test]
fn aligned_columns_share_relation_positions_and_hit_cells() {
    let src = r"\begin{aligned}a&=b+c\\xyz&=d\end{aligned}";
    let b = layout(&parse(src).unwrap(), true).unwrap();
    let matrix = &b.children[0];
    let rows: Vec<_> = matrix
        .children
        .iter()
        .filter(|c| c.kind == Kind::MatrixRow)
        .collect();
    fn cells(row: &BoxNode) -> Vec<&BoxNode> {
        row.children
            .iter()
            .filter(|c| c.kind == Kind::MatrixCell)
            .collect()
    }
    let first = cells(rows[0]);
    let second = cells(rows[1]);
    assert!((first[0].rect.x + first[0].width - second[0].rect.x - second[0].width).abs() < 1e-8);
    assert!((first[1].rect.x - second[1].rect.x).abs() < 1e-8);
    for row in rows {
        for cell in row.children.iter().filter(|c| c.kind == Kind::MatrixCell) {
            let target = cell
                .children
                .iter()
                .find(|c| matches!(c.kind, Kind::Symbol(..)))
                .unwrap();
            let r = target.rect;
            let hit = Selection::hit(&b, r.x + r.width / 2., r.y + r.height / 2.).unwrap();
            assert_eq!(hit.range(&b), Some(target.span));
        }
    }
}

#[test]
fn display_blocks_reuse_core_ranges_and_force_display_style() {
    for formula in [
        r"\[\sum_{i=1}^n\frac{a}{b}\]",
        r"$$\sum_{i=1}^n\frac{a}{b}$$",
        r"\begin{equation}\sum_{i=1}^n\frac{a}{b}\end{equation}",
        r"\begin{equation*}a=b\end{equation*}",
        r"\begin{align}a&=b+c\\xyz&=d\end{align}",
        r"\begin{align*}a&=\frac{\frac{a}{b}}{c}\\b&=d\end{align*}",
        r"\begin{gather}a=b\\c=d\end{gather}",
        r"\begin{gather*}a=b\\c=d\end{gather*}",
        r"\begin{multline}a+b+c\\=d\\=e\end{multline}",
        r"\begin{multline*}a+b+c\\=d\end{multline*}",
        r"\begin{split}a&=b\\&=c\end{split}",
        r"\begin{aligned}a&=b\\xyz&=c\end{aligned}",
        r"\begin{alignedat}{2}a&=b&c&=d\\xy&=z&w&=v\end{alignedat}",
        r"\begin{align}f(x)&=\begin{cases}x&x>0\\0&x\le0\end{cases}\\&=g(x)\end{align}",
    ] {
        let src = format!("日本語\n{formula}\n終わり");
        let snapshot = Snapshot::parse(src.clone());
        let start = src.find(formula).unwrap();
        let range = SourceRange::new(start, start + formula.len());
        let block = document_node(&snapshot, range).expect(formula);
        let n = parse_document_node(&snapshot, block).unwrap();
        partition(&n, &src);
        assert_eq!(n.span, range);
        assert_eq!(
            n.leaves()
                .iter()
                .map(|r| r.slice(&src).unwrap())
                .collect::<String>(),
            formula
        );
        let b = layout(&n, false).unwrap();
        boxes(&n, &b);
        if formula.contains("\\sum") {
            fn size2(b: &BoxNode) -> bool {
                b.primitives.iter().any(|p| {
                    matches!(
                        p,
                        Primitive::Glyph {
                            character: '∑',
                            font: "Size2-Regular",
                            ..
                        }
                    )
                }) || b.children.iter().any(size2)
            }
            assert!(size2(&b), "{formula}");
        }
    }
}

#[test]
fn display_tags_metadata_alignment_and_selection() {
    let src = r"\begin{align}a+b&=c\tag{A}\label{eq:a}\\x&=d\nonumber\notag\end{align}";
    let n = parse(src).unwrap();
    partition(&n, src);
    let b = layout(&n, true).unwrap();
    let env = &b.children[0];
    let rows: Vec<_> = env
        .children
        .iter()
        .filter(|c| c.kind == Kind::MatrixRow)
        .collect();
    let cell = rows[0]
        .children
        .iter()
        .find(|c| c.kind == Kind::MatrixCell)
        .unwrap();
    let mut sel = Selection::from_path(&b, path_for(&b, cell.span).unwrap()).unwrap();
    assert!(sel.grow(&b));
    assert_eq!(sel.range(&b), Some(rows[0].span));
    assert!(sel.grow(&b));
    assert_eq!(sel.range(&b), Some(env.span));
    let tagged = rows[0]
        .children
        .iter()
        .find(|c| c.children.iter().any(|n| n.kind == Kind::Tag))
        .unwrap();
    let tag = tagged
        .children
        .iter()
        .find(|c| c.kind == Kind::Tag)
        .unwrap();
    assert!(tag.rect.x >= tagged.rect.x + tagged.width);
    assert!((tag.rect.x + tag.width - env.width).abs() < 1e-8);
    let plain = layout(
        &parse(r"\begin{align}a+b&=c\\x&=d\end{align}").unwrap(),
        true,
    )
    .unwrap();
    assert!(b.width > plain.width);
    for src in [
        r"\begin{equation}a\\b\end{equation}",
        r"\begin{gather}a&b\end{gather}",
        r"\begin{split}a&b&c\end{split}",
        r"\begin{alignedat}{1}a&b&c\end{alignedat}",
        r"\begin{align}x&=a\tag{1}\tag{2}\end{align}",
        r"\begin{align}x&=\unknown\end{align}",
        r"\begin{align}x&={a\tag{1}}\end{align}",
    ] {
        assert!(parse(src).and_then(|n| layout(&n, true)).is_err(), "{src}");
    }
}
