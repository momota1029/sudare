use super::*;

pub(super) fn build_matrix(n: &Node, kind: MatrixKind, style: Style) -> Result<BoxNode, Error> {
    let s = style.scale();
    let mut b = BoxNode::empty(n);
    let child_style = Style {
        display: kind.display(),
        ..style
    };
    let mut widths: Vec<f64> = vec![];
    let mut row_indices = vec![];
    let mut tag_width: f64 = 0.;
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
                    for tag in cb.children.iter().filter(|c| c.kind == Kind::Tag) {
                        tag_width = tag_width.max(tag.width);
                    }
                    col += 1;
                }
                rb.children.push(cb);
            }
        }
        b.children.push(rb);
    }
    let gap = |col: usize| {
        if kind.alternating() {
            if col % 2 == 0 {
                0.28 * s
            } else if matches!(kind, MatrixKind::AlignedAt(_)) {
                0.
            } else {
                2. * s
            }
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
    let row_gap = if kind.display() { 0.3 * s } else { 0. };
    let total: f64 = row_indices
        .iter()
        .map(|&i| b.children[i].ascent + b.children[i].descent)
        .sum::<f64>()
        + row_gap * row_indices.len().saturating_sub(1) as f64;
    let axis = get_global_metrics(style.level).axis_height * s;
    let mut y = -total / 2. - axis;
    let full_width = content_width + if tag_width > 0. { s + tag_width } else { 0. };
    for (row_number, &i) in row_indices.iter().enumerate() {
        let row = &mut b.children[i];
        let mut col = 0;
        for cell in &mut row.children {
            if cell.kind != Kind::MatrixCell {
                continue;
            }
            let spare = widths[col] - cell.width;
            let align = if kind.alternating() {
                if col % 2 == 0 { spare } else { 0. }
            } else {
                match kind {
                    MatrixKind::Cases => 0.,
                    MatrixKind::Multline if row_number == 0 => 0.,
                    MatrixKind::Multline if row_number + 1 == row_indices.len() => spare,
                    _ => spare / 2.,
                }
            };
            cell.translate(offsets[col] + align, 0.);
            // Tags stay source-owned children of the cell, but paint at the
            // environment's right edge. They do not contribute to column width.
            for tag in cell.children.iter_mut().filter(|c| c.kind == Kind::Tag) {
                tag.translate(full_width - tag.width - tag.rect.x, 0.);
                cell.rect.width = cell
                    .rect
                    .width
                    .max(tag.rect.x + tag.rect.width - cell.rect.x);
            }
            col += 1;
        }
        row.width = full_width;
        row.bounds();
        row.translate(0., y + row.ascent);
        y += row.ascent + row.descent + row_gap;
    }
    b.width = full_width;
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
