use crate::{Accent, Class, Error, Kind, MatrixKind, Node, SourceRange, Variant};
use ratex_font::{FontId, get_char_metrics, get_global_metrics};
mod accents;
mod matrix;
mod stretch;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}
impl Rect {
    pub fn contains(self, x: f64, y: f64) -> bool {
        self.width > 0.
            && self.height > 0.
            && x >= self.x
            && x <= self.x + self.width
            && y >= self.y
            && y <= self.y + self.height
    }
}
#[derive(Clone, Debug, PartialEq)]
pub enum Primitive {
    Glyph {
        character: char,
        font: &'static str,
        size: f64,
        x_scale: f64,
        x: f64,
        baseline: f64,
    },
    Rule(Rect),
}
/// A positioned box, including syntax-only zero boxes and source-owned rules.
/// Children and primitives use absolute coordinates relative to the root baseline.
#[derive(Clone, Debug, PartialEq)]
pub struct BoxNode {
    pub span: SourceRange,
    pub kind: Kind,
    pub rect: Rect,
    pub width: f64,
    pub ascent: f64,
    pub descent: f64,
    pub italic: f64,
    pub children: Vec<BoxNode>,
    pub primitives: Vec<Primitive>,
}
impl BoxNode {
    fn empty(n: &Node) -> Self {
        Self {
            span: n.span,
            kind: n.kind.clone(),
            rect: Rect::default(),
            width: 0.,
            ascent: 0.,
            descent: 0.,
            italic: 0.,
            children: vec![],
            primitives: vec![],
        }
    }
    fn bounds(&mut self) {
        self.rect = Rect {
            x: 0.,
            y: -self.ascent,
            width: self.width,
            height: self.ascent + self.descent,
        };
    }
    fn translate(&mut self, x: f64, y: f64) {
        self.rect.x += x;
        self.rect.y += y;
        for p in &mut self.primitives {
            match p {
                Primitive::Glyph {
                    x: gx, baseline, ..
                } => {
                    *gx += x;
                    *baseline += y;
                }
                Primitive::Rule(r) => {
                    r.x += x;
                    r.y += y;
                }
            }
        }
        for c in &mut self.children {
            c.translate(x, y);
        }
    }
    fn include(&mut self, c: &BoxNode) {
        self.ascent = self.ascent.max(-c.rect.y);
        self.descent = self.descent.max(c.rect.y + c.rect.height);
    }
    pub fn at_path(&self, path: &[usize]) -> Option<&Self> {
        let mut node = self;
        for &i in path {
            node = node.children.get(i)?;
        }
        Some(node)
    }
    /// Deepest painted box under a point, with stable reverse-paint-order tie breaking.
    pub fn hit_test(&self, x: f64, y: f64) -> Option<Vec<usize>> {
        if self.kind == Kind::Syntax {
            return None;
        }
        for (i, c) in self.children.iter().enumerate().rev() {
            if let Some(mut path) = c.hit_test(x, y) {
                path.insert(0, i);
                return Some(path);
            }
        }
        self.rect.contains(x, y).then(Vec::new)
    }
}
#[derive(Clone, Copy)]
struct Style {
    level: usize,
    display: bool,
    variant: Variant,
}
impl Style {
    fn scale(self) -> f64 {
        [1., 0.7, 0.5][self.level.min(2)]
    }
    fn script(self) -> Self {
        Self {
            level: (self.level + 1).min(2),
            display: false,
            ..self
        }
    }
    fn fraction(self) -> Self {
        if self.display {
            Self {
                display: false,
                ..self
            }
        } else {
            self.script()
        }
    }
}
/// Independent Appendix-G-inspired rules, using KaTeX's bundled metric tables.
/// Missing exact glyph metrics are an error: the caller should retain RaTeX/source.
pub fn layout(node: &Node, display: bool) -> Result<BoxNode, Error> {
    build(
        node,
        Style {
            level: 0,
            display,
            variant: Variant::Normal,
        },
    )
}
fn glyph(n: &Node, c: char, style: Style, forced: Option<FontId>) -> Result<BoxNode, Error> {
    let mut b = BoxNode::empty(n);
    if c == '\0' {
        return Ok(b);
    }
    if matches!(c, '≠' | '∉') {
        let mut equal = glyph(
            n,
            if c == '≠' { '=' } else { '∈' },
            style,
            Some(FontId::MainRegular),
        )?;
        let mut slash = glyph(n, '/', style, Some(FontId::MainRegular))?;
        slash.translate((equal.width - slash.width) / 2., 0.);
        equal.include(&slash);
        equal.primitives.extend(slash.primitives);
        equal.bounds();
        return Ok(equal);
    }
    let greek = ('α'..='ω').contains(&c) || matches!(c, 'ϵ' | 'ϕ' | 'ϑ');
    let forced = forced.or_else(|| {
        greek.then_some(if style.variant == Variant::Bold {
            FontId::MathBoldItalic
        } else {
            FontId::MathItalic
        })
    });
    let font = forced.unwrap_or_else(|| match style.variant {
        Variant::Roman => FontId::MainRegular,
        Variant::Bold => FontId::MainBold,
        Variant::Normal
            if c.is_ascii_alphabetic()
                || ('α'..='ω').contains(&c)
                || matches!(c, 'ϵ' | 'ϕ' | 'ϑ') =>
        {
            FontId::MathItalic
        }
        _ => FontId::MainRegular,
    });
    let m = get_char_metrics(font, c as u32).ok_or(Error {
        span: n.span,
        reason: "missing bundled glyph metric",
    })?;
    let s = style.scale();
    b.width = m.width * s;
    b.ascent = m.height.max(0.) * s;
    b.descent = m.depth.max(0.) * s;
    b.italic = m.italic * s;
    b.primitives.push(Primitive::Glyph {
        character: c,
        font: font.as_str(),
        size: s,
        x_scale: 1.,
        x: 0.,
        baseline: 0.,
    });
    b.bounds();
    Ok(b)
}
fn class(n: &Node) -> Class {
    match n.kind {
        Kind::Symbol(_, c) => c,
        Kind::Operator(..) => Class::Op,
        Kind::Fraction | Kind::Delimited | Kind::Matrix(_) => Class::Inner,
        Kind::Scripts { .. } | Kind::Style(_) => {
            n.semantic_children().next().map_or(Class::Ord, class)
        }
        _ => Class::Ord,
    }
}
fn build(n: &Node, style: Style) -> Result<BoxNode, Error> {
    if let Kind::Matrix(kind) = n.kind {
        return matrix::build_matrix(n, kind, style);
    }
    if n.kind != Kind::MatrixCell && n.children.iter().any(|c| c.kind == Kind::Tag) {
        return Err(Error {
            span: n.span,
            reason: "tag requires an environment cell",
        });
    }
    if n.children.iter().filter(|c| c.kind == Kind::Tag).count() > 1 {
        return Err(Error {
            span: n.span,
            reason: "duplicate tag",
        });
    }
    let s = style.scale();
    let m = get_global_metrics(style.level);
    if let Kind::Space(mu) = n.kind {
        let mut b = BoxNode::empty(n);
        b.width = mu as f64 * s / 18.;
        return Ok(b);
    }
    if let Kind::TextChar(c) = n.kind {
        return glyph(n, c, style, Some(FontId::MainRegular));
    }
    if let Kind::Operator(name, _) = n.kind {
        let mut b = BoxNode::empty(n);
        for c in name.chars() {
            let mut letter = glyph(n, c, style, Some(FontId::MainRegular))?;
            letter.translate(b.width, 0.);
            b.width += letter.width;
            b.include(&letter);
            b.primitives.extend(letter.primitives);
        }
        b.bounds();
        return Ok(b);
    }
    if let Kind::Symbol(c, _) = n.kind {
        let font = if matches!(c, '∑' | '∫') {
            Some(if style.display {
                FontId::Size2Regular
            } else {
                FontId::Size1Regular
            })
        } else {
            None
        };
        let mut b = glyph(n, c, style, font)?;
        if font.is_some() {
            let shift = (b.ascent - b.descent) / 2. - m.axis_height * s;
            b.translate(0., shift);
            b.ascent -= shift;
            b.descent += shift;
            b.bounds();
        }
        return Ok(b);
    }
    let mut b = BoxNode::empty(n);
    if n.kind == Kind::Syntax {
        return Ok(b);
    }
    let child_style = match n.kind {
        Kind::Fraction => style.fraction(),
        Kind::Style(v) => Style {
            variant: v,
            ..style
        },
        _ => style,
    };
    let semantic: Vec<_> = n
        .children
        .iter()
        .enumerate()
        .filter(|(_, c)| c.kind != Kind::Syntax)
        .map(|(i, _)| i)
        .collect();
    for (i, c) in n.children.iter().enumerate() {
        let cs = if matches!(n.kind, Kind::Scripts { .. })
            && semantic.len() > 1
            && Some(&i) != semantic.first()
        {
            style.script()
        } else {
            child_style
        };
        b.children.push(build(c, cs)?);
    }
    match n.kind {
        Kind::Tag => {
            let left = glyph(n, '(', style, Some(FontId::MainRegular))?;
            let mut right = glyph(n, ')', style, Some(FontId::MainRegular))?;
            b.width = left.width;
            for &i in &semantic {
                b.children[i].translate(b.width, 0.);
                b.width += b.children[i].width;
            }
            right.translate(b.width, 0.);
            b.width += right.width;
            b.include(&left);
            b.include(&right);
            b.primitives.extend(left.primitives);
            b.primitives.extend(right.primitives);
        }
        Kind::Accent(accent) => accents::place(n, &mut b, semantic[0], accent, style)?,
        Kind::Delimited => {
            let body = semantic[1];
            let height =
                stretch::required(b.children[body].ascent, b.children[body].descent, style);
            for i in [semantic[0], semantic[2]] {
                if let Kind::Symbol(c, _) = n.children[i].kind {
                    b.children[i] = stretch::delimiter(&n.children[i], c, height, style)?;
                }
            }
            for &i in &semantic {
                b.children[i].translate(b.width, 0.);
                b.width += b.children[i].width;
            }
        }
        Kind::Fraction => {
            let a = semantic[0];
            let d = semantic[1];
            b.width = b.children[a].width.max(b.children[d].width) + 0.24 * s;
            let rule = m.default_rule_thickness * s;
            let axis = m.axis_height * s;
            let gap = if style.display { 3. } else { 1. } * rule;
            let up = (if style.display { m.num1 } else { m.num2 }) * s;
            let up = up.max(b.children[a].descent + axis + rule / 2. + gap);
            let down = (if style.display { m.denom1 } else { m.denom2 }) * s;
            let down = down.max(b.children[d].ascent - axis + rule / 2. + gap);
            let x = (b.width - b.children[a].width) / 2.;
            b.children[a].translate(x, -up);
            let x = (b.width - b.children[d].width) / 2.;
            b.children[d].translate(x, down);
            b.primitives.push(Primitive::Rule(Rect {
                x: 0.,
                y: -axis - rule / 2.,
                width: b.width,
                height: rule,
            }));
        }
        Kind::Root => {
            let i = semantic[0];
            let h = b.children[i].ascent + b.children[i].descent;
            let rule = m.sqrt_rule_thickness * s;
            let phi = if style.display { m.x_height * s } else { rule };
            let mut clearance = rule + phi / 4.;
            let mut radical = stretch::delimiter(n, '√', h + clearance + rule, style)?;
            // TeX distributes excess glyph height into the gap above the body.
            clearance += (radical.rect.height - h - clearance - rule).max(0.) / 2.;
            let top = -b.children[i].ascent - clearance - rule;
            let dy = top + radical.ascent;
            radical.translate(0., dy);
            let x = radical.width;
            b.children[i].translate(x, 0.);
            b.width = x + b.children[i].width + 0.08 * s;
            b.primitives.extend(radical.primitives);
            b.primitives.push(Primitive::Rule(Rect {
                x: x - 0.03 * s,
                y: top,
                width: b.width - x + 0.03 * s,
                height: rule,
            }));
            b.ascent = (-top).max(-radical.rect.y);
            b.descent = (radical.rect.y + radical.rect.height).max(0.);
        }
        Kind::Scripts { limits, .. } if semantic.len() > 1 => {
            let base = semantic[0];
            let upper = semantic
                .iter()
                .copied()
                .skip(1)
                .find(|&i| matches!(b.children[i].kind, Kind::Scripts { sup: true, .. }));
            let lower = semantic
                .iter()
                .copied()
                .skip(1)
                .find(|&i| matches!(b.children[i].kind, Kind::Scripts { sub: true, .. }));
            let bw = b.children[base].width;
            if limits.unwrap_or(
                style.display
                    && matches!(
                        n.children[base].kind,
                        Kind::Symbol('∑', _) | Kind::Operator(_, true)
                    ),
            ) {
                b.width = semantic
                    .iter()
                    .map(|&i| b.children[i].width)
                    .fold(0., f64::max);
                let base_ascent = b.children[base].ascent;
                let base_descent = b.children[base].descent;
                b.children[base].translate((b.width - bw) / 2., 0.);
                if let Some(i) = upper {
                    let y =
                        -(base_ascent + b.children[i].descent + m.big_op_spacing1 * s + 0.12 * s);
                    let x = (b.width - b.children[i].width) / 2.;
                    b.children[i].translate(x, y);
                }
                if let Some(i) = lower {
                    let y = base_descent + b.children[i].ascent + m.big_op_spacing2 * s + 0.12 * s;
                    let x = (b.width - b.children[i].width) / 2.;
                    b.children[i].translate(x, y);
                }
            } else {
                let mut up = (if style.display { m.sup1 } else { m.sup2 }) * s;
                let mut down = (if upper.is_some() { m.sub2 } else { m.sub1 }) * s;
                up = up.max(b.children[base].ascent - m.sup_drop * s);
                down = down.max(b.children[base].descent + m.sub_drop * s);
                if let Some(i) = upper {
                    up = up.max(b.children[i].descent + 0.25 * m.x_height * s);
                }
                if let Some(i) = lower {
                    down = down.max(b.children[i].ascent - 0.8 * m.x_height * s);
                }
                if let (Some(u), Some(l)) = (upper, lower) {
                    let gap = up + down - b.children[u].descent - b.children[l].ascent;
                    down += (4. * m.default_rule_thickness * s - gap).max(0.);
                }
                b.width = bw;
                for (which, y, italic) in [(upper, -up, b.children[base].italic), (lower, down, 0.)]
                {
                    if let Some(i) = which {
                        b.children[i].translate(bw + italic, y);
                        b.width = b.width.max(bw + italic + b.children[i].width + 0.05 * s);
                    }
                }
            }
        }
        _ => {
            let mut classes: Vec<_> = semantic
                .iter()
                .filter(|&&i| !matches!(n.children[i].kind, Kind::Space(_) | Kind::Tag))
                .map(|&i| class(&n.children[i]))
                .collect();
            // TeX reclassifies unary/trailing binary operators as ordinary atoms.
            for j in 0..classes.len() {
                if classes[j] == Class::Bin
                    && (j == 0
                        || matches!(
                            classes[j - 1],
                            Class::Bin | Class::Op | Class::Rel | Class::Open | Class::Punct
                        )
                        || j + 1 == classes.len()
                        || matches!(classes[j + 1], Class::Rel | Class::Close | Class::Punct))
                {
                    classes[j] = Class::Ord;
                }
            }
            let mut j = 0;
            for &i in &semantic {
                if n.children[i].kind == Kind::Tag {
                    continue;
                }
                if matches!(n.children[i].kind, Kind::Space(_)) {
                    b.children[i].translate(b.width, 0.);
                    b.width += b.children[i].width;
                    continue;
                }
                if j > 0 && style.level == 0 {
                    b.width += spacing(classes[j - 1], classes[j]) * s / 18.;
                }
                b.children[i].translate(b.width, 0.);
                b.width += b.children[i].width;
                j += 1;
            }
            if let Some(&i) = semantic.last() {
                b.italic = b.children[i].italic;
            }
        }
    }
    // Every source-owned box includes its positioned children's geometry.
    for c in &b.children {
        b.ascent = b.ascent.max(-c.rect.y);
        b.descent = b.descent.max(c.rect.y + c.rect.height);
    }
    b.bounds();
    Ok(b)
}
fn spacing(a: Class, b: Class) -> f64 {
    use Class::*;
    // mu table for ordinary, operator, binary, relation, open, close, punctuation, inner.
    const T: [[u8; 8]; 8] = [
        [0, 3, 4, 5, 0, 0, 0, 3],
        [3, 3, 0, 5, 0, 0, 0, 3],
        [4, 4, 0, 0, 4, 0, 0, 4],
        [5, 5, 0, 0, 5, 0, 0, 5],
        [0, 0, 0, 0, 0, 0, 0, 0],
        [0, 3, 4, 5, 0, 0, 0, 3],
        [3, 3, 0, 3, 3, 3, 3, 3],
        [3, 3, 4, 5, 3, 0, 3, 3],
    ];
    let idx = |c| match c {
        Ord => 0,
        Op => 1,
        Bin => 2,
        Rel => 3,
        Open => 4,
        Close => 5,
        Punct => 6,
        Inner => 7,
    };
    T[idx(a)][idx(b)] as f64
}
