use super::*;

pub(super) fn build_matrix(n: &Node, kind: MatrixKind, style: Style) -> Result<BoxNode, Error> {
    let s = style.scale();
    let mut b = BoxNode::empty(n);
    let child_style = Style {
        display: kind == MatrixKind::Aligned,
        ..style
    };
    let mut widths: Vec<f64> = vec![];
    let mut row_indices = vec![];
    for row in &n.children {
        let mut rb = BoxNode::empty(row);
        if row.kind == Kind::MatrixRow {
            row_indices.push(b.children.len());
            let stretch = if kind == MatrixKind::Cases { 1.2 } else { 1. };
            rb.ascent = 0.84 * s * stretch;
            rb.descent = 0.36 * s * stretch;
            let mut col = 0;
            for cell in &row.children {
                let cb = build(cell, child_style)?;
                if cell.kind == Kind::MatrixCell {
                    if widths.len() <= col {
                        widths.push(0.);
                    }
                    widths[col] = widths[col].max(cb.width);
                    rb.ascent = rb.ascent.max(cb.ascent);
                    rb.descent = rb.descent.max(cb.descent);
                    col += 1;
                }
                rb.children.push(cb);
            }
        }
        b.children.push(rb);
    }
    let gap = |col: usize| {
        if kind == MatrixKind::Aligned {
            if col % 2 == 0 { 0.28 * s } else { 2. * s }
        } else {
            s
        }
    };
    let mut offsets = vec![];
    let mut content_width = 0.;
    for (col, width) in widths.iter().enumerate() {
        offsets.push(content_width);
        content_width += width;
        if col + 1 < widths.len() {
            content_width += gap(col);
        }
    }
    let row_gap = if kind == MatrixKind::Aligned {
        0.3 * s
    } else {
        0.
    };
    let total: f64 = row_indices
        .iter()
        .map(|&i| b.children[i].ascent + b.children[i].descent)
        .sum::<f64>()
        + row_gap * row_indices.len().saturating_sub(1) as f64;
    let axis = get_global_metrics(style.level).axis_height * s;
    let mut y = -total / 2. - axis;
    for &i in &row_indices {
        let row = &mut b.children[i];
        let mut col = 0;
        for cell in &mut row.children {
            if cell.kind != Kind::MatrixCell {
                continue;
            }
            let spare = widths[col] - cell.width;
            let align = match kind {
                MatrixKind::Cases => 0.,
                MatrixKind::Aligned => {
                    if col % 2 == 0 {
                        spare
                    } else {
                        0.
                    }
                }
                _ => spare / 2.,
            };
            cell.translate(offsets[col] + align, 0.);
            col += 1;
        }
        row.width = content_width;
        row.bounds();
        row.translate(0., y + row.ascent);
        y += row.ascent + row.descent + row_gap;
    }
    b.width = content_width;
    b.ascent = total / 2. + axis;
    b.descent = (total / 2. - axis).max(0.);
    let pair = match kind {
        MatrixKind::Parentheses => Some(('(', ')')),
        MatrixKind::Brackets => Some(('[', ']')),
        MatrixKind::Bars => Some(('|', '|')),
        MatrixKind::Cases => Some(('{', '\0')),
        _ => None,
    };
    if let Some((left, right)) = pair {
        let height = stretch::required(b.ascent, b.descent, style);
        let l = stretch::delimiter(n, left, height, style)?;
        let mut r = stretch::delimiter(n, right, height, style)?;
        let pad = 0.1 * s;
        for &i in &row_indices {
            b.children[i].translate(l.width + pad, 0.);
        }
        r.translate(l.width + pad + content_width + pad, 0.);
        b.width = l.width + content_width + 2. * pad + r.width;
        b.include(&l);
        b.include(&r);
        b.primitives.extend(l.primitives);
        b.primitives.extend(r.primitives);
    }
    b.bounds();
    Ok(b)
}
