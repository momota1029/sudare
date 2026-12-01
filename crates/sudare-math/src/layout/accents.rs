use super::*;

// TeX skews an accent only over a single character nucleus. Braces and styles
// are transparent here; a row containing several atoms has no single skew.
fn skew(b: &BoxNode) -> f64 {
    if let Kind::Symbol(_, _) = b.kind {
        if let Some(Primitive::Glyph {
            character,
            font,
            size,
            ..
        }) = b.primitives.first()
        {
            return FontId::parse(font)
                .and_then(|f| get_char_metrics(f, *character as u32))
                .map_or(0., |m| m.skew * size);
        }
    }
    let mut semantic = b.children.iter().filter(|c| c.kind != Kind::Syntax);
    match (semantic.next(), semantic.next()) {
        (Some(c), None) if matches!(b.kind, Kind::Group | Kind::Row | Kind::Style(_)) => skew(c),
        _ => 0.,
    }
}

pub(super) fn place(
    n: &Node,
    b: &mut BoxNode,
    body: usize,
    accent: Accent,
    style: Style,
) -> Result<(), Error> {
    let s = style.scale();
    let m = get_global_metrics(style.level);
    let base = &b.children[body];
    b.width = base.width;
    b.italic = base.italic;
    let rule = m.default_rule_thickness * s;
    if matches!(accent, Accent::Overline | Accent::Underline) {
        let y = if accent == Accent::Underline {
            base.descent + 3. * rule
        } else {
            -base.ascent - 4. * rule
        };
        b.primitives.push(Primitive::Rule(Rect {
            x: 0.,
            y,
            width: b.width,
            height: rule,
        }));
        b.ascent = (-y + rule).max(0.);
        b.descent = (y + 2. * rule).max(0.);
        return Ok(());
    }
    let c = match accent {
        Accent::Hat | Accent::WideHat => 'ˆ',
        Accent::Tilde | Accent::WideTilde => '˜',
        Accent::Bar => 'ˉ',
        Accent::Vec => '⃗',
        Accent::Dot => '˙',
        Accent::Ddot => '¨',
        _ => unreachable!(),
    };
    let wide = matches!(accent, Accent::WideHat | Accent::WideTilde);
    let mut mark = glyph(n, c, style, Some(FontId::MainRegular))?;
    if wide && mark.width < base.width {
        for font in [
            FontId::Size1Regular,
            FontId::Size2Regular,
            FontId::Size3Regular,
            FontId::Size4Regular,
        ] {
            mark = glyph(n, c, style, Some(font))?;
            if mark.width >= base.width {
                break;
            }
        }
        // Wide accents beyond the discrete variants extend horizontally only.
        // The vertical outline and rule thickness stay at the current style.
        let scale = (base.width / mark.width).max(1.);
        for p in &mut mark.primitives {
            if let Primitive::Glyph { x_scale, .. } = p {
                *x_scale = scale;
            }
        }
        mark.width *= scale;
        mark.bounds();
    }
    let correction = skew(base);
    let x = (base.width - mark.width) / 2. + correction;
    let y = -base.ascent + base.ascent.min(m.x_height * s);
    mark.translate(x, y);
    b.include(&mark);
    b.primitives.extend(mark.primitives);
    Ok(())
}
