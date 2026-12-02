use sudare_core::{Snapshot, SourceRange, TokenKind};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Class {
    Ord,
    Op,
    Bin,
    Rel,
    Open,
    Close,
    Punct,
    Inner,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Variant {
    Normal,
    Roman,
    Bold,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MatrixKind {
    Plain,
    Parentheses,
    Brackets,
    Bars,
    Cases,
    Aligned,
    AlignedAt(u8),
    Equation,
    Gather,
    Multline,
}
impl MatrixKind {
    pub fn display(self) -> bool {
        matches!(
            self,
            Self::Aligned | Self::AlignedAt(_) | Self::Equation | Self::Gather | Self::Multline
        )
    }
    pub fn alternating(self) -> bool {
        matches!(self, Self::Aligned | Self::AlignedAt(_))
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Accent {
    Hat,
    Bar,
    Vec,
    Dot,
    Ddot,
    Tilde,
    WideHat,
    WideTilde,
    Overline,
    Underline,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Kind {
    Matrix(MatrixKind),
    MatrixRow,
    MatrixCell,
    Row,
    Group,
    Syntax,
    Symbol(char, Class),
    Operator(&'static str, bool),
    Space(i16),
    Text,
    TextChar(char),
    Tag,
    Fraction,
    Root,
    Accent(Accent),
    Style(Variant),
    Delimited,
    Scripts {
        sup: bool,
        sub: bool,
        limits: Option<bool>,
    },
}
/// Children (including nonpainting syntax) partition the parent range exactly.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Node {
    pub kind: Kind,
    pub span: SourceRange,
    pub children: Vec<Node>,
}
impl Node {
    fn leaf(kind: Kind, span: SourceRange) -> Self {
        Self {
            kind,
            span,
            children: vec![],
        }
    }
    fn branch(kind: Kind, span: SourceRange, semantic: Vec<Node>) -> Self {
        let mut children = Vec::new();
        let mut pos = span.start;
        for child in semantic {
            if pos < child.span.start {
                children.push(Self::leaf(
                    Kind::Syntax,
                    SourceRange::new(pos, child.span.start),
                ));
            }
            pos = child.span.end;
            children.push(child);
        }
        if pos < span.end {
            children.push(Self::leaf(Kind::Syntax, SourceRange::new(pos, span.end)));
        }
        Self {
            kind,
            span,
            children,
        }
    }
    pub fn semantic_children(&self) -> impl Iterator<Item = &Node> {
        self.children.iter().filter(|n| n.kind != Kind::Syntax)
    }
    /// Lossless terminal ownership; concatenating these source slices recovers the input.
    pub fn leaves(&self) -> Vec<SourceRange> {
        if self.children.is_empty() {
            vec![self.span]
        } else {
            self.children.iter().flat_map(Self::leaves).collect()
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Error {
    pub span: SourceRange,
    pub reason: &'static str,
}

/// Parse an entire formula body, excluding dollar or bracket math delimiters.
pub fn parse(source: &str) -> Result<Node, Error> {
    if source.len() > 65_536 {
        return Err(Error {
            span: SourceRange::new(0, source.len()),
            reason: "input limit",
        });
    }
    parse_range(
        &Snapshot::parse(source.into()),
        SourceRange::new(0, source.len()),
    )
}
/// Reuse the document lexer's spans; split Text tokens at UTF-8 character boundaries.
/// Macro expansion is deliberately not used: unsupported macros retain the old renderer.
pub fn parse_range(snapshot: &Snapshot, range: SourceRange) -> Result<Node, Error> {
    let source = snapshot.source();
    if range.slice(source).is_none() || range.end - range.start > 65_536 {
        return Err(Error {
            span: range,
            reason: "invalid range or input limit",
        });
    }
    let mut tokens = Vec::new();
    for token in snapshot.tokens() {
        let start = token.span.start.max(range.start);
        let end = token.span.end.min(range.end);
        if start >= end {
            continue;
        }
        let span = SourceRange::new(start, end);
        let value = span.slice(source).unwrap();
        if token.kind == TokenKind::Text {
            for (offset, c) in value.char_indices() {
                tokens.push((
                    SourceRange::new(start + offset, start + offset + c.len_utf8()),
                    false,
                ));
            }
        } else {
            tokens.push((
                span,
                matches!(
                    token.kind,
                    TokenKind::Space | TokenKind::Newline | TokenKind::Comment
                ),
            ));
        }
    }
    let mut p = Parser {
        source,
        tokens,
        pos: 0,
        depth: 0,
        end: range.end,
    };
    let children = p.row(None)?;
    if p.pos != p.tokens.len() {
        return Err(p.error("unexpected closing syntax"));
    }
    Ok(Node::branch(Kind::Row, range, children))
}
struct Parser<'a> {
    source: &'a str,
    tokens: Vec<(SourceRange, bool)>,
    pos: usize,
    depth: usize,
    end: usize,
}
impl Parser<'_> {
    fn text(&self) -> &str {
        self.tokens
            .get(self.pos)
            .and_then(|(s, _)| s.slice(self.source))
            .unwrap_or("")
    }
    fn start(&self) -> usize {
        self.tokens.get(self.pos).map_or(self.end, |t| t.0.start)
    }
    fn consumed(&self) -> usize {
        self.tokens
            .get(self.pos.wrapping_sub(1))
            .map_or(0, |t| t.0.end)
    }
    fn error(&self, reason: &'static str) -> Error {
        Error {
            span: self
                .tokens
                .get(self.pos)
                .map_or(SourceRange::new(self.end, self.end), |t| t.0),
            reason,
        }
    }
    fn trivia(&mut self) {
        while self.tokens.get(self.pos).is_some_and(|t| t.1) {
            self.pos += 1;
        }
    }
    fn row(&mut self, stop: Option<&str>) -> Result<Vec<Node>, Error> {
        let mut children = vec![];
        loop {
            self.trivia();
            if self.text().is_empty() || stop == Some(self.text()) {
                break;
            }
            children.push(self.atom_with_scripts()?);
        }
        Ok(children)
    }
    fn argument(&mut self) -> Result<Node, Error> {
        self.trivia();
        self.atom()
    }
    fn atom_with_scripts(&mut self) -> Result<Node, Error> {
        let base = self.atom()?;
        let start = base.span.start;
        let operator = matches!(base.kind, Kind::Symbol('∑' | '∫', _) | Kind::Operator(..));
        // None follows display/text style; explicit limits override it.
        let mut children = vec![base];
        let mut sup = false;
        let mut sub = false;
        let mut limits = None;
        let mut explicit_limits = false;
        loop {
            let saved = self.pos;
            self.trivia();
            match self.text() {
                "\\limits" | "\\nolimits" if operator && !explicit_limits => {
                    limits = Some(self.text() == "\\limits");
                    explicit_limits = true;
                    self.pos += 1;
                }
                "^" | "_" => {
                    let upper = self.text() == "^";
                    if (upper && sup) || (!upper && sub) {
                        return Err(self.error("duplicate script"));
                    }
                    self.pos += 1;
                    let arg = self.argument()?;
                    // Keep source order; the script role is encoded in a group wrapper.
                    let kind = if upper {
                        Kind::Scripts {
                            sup: true,
                            sub: false,
                            limits: None,
                        }
                    } else {
                        Kind::Scripts {
                            sup: false,
                            sub: true,
                            limits: None,
                        }
                    };
                    children.push(Node::branch(kind, arg.span, vec![arg]));
                    if upper {
                        sup = true;
                    } else {
                        sub = true;
                    }
                }
                _ => {
                    self.pos = saved;
                    break;
                }
            }
        }
        if sup || sub || explicit_limits {
            Ok(Node::branch(
                Kind::Scripts { sup, sub, limits },
                SourceRange::new(start, self.consumed()),
                children,
            ))
        } else {
            Ok(children.remove(0))
        }
    }
    fn atom(&mut self) -> Result<Node, Error> {
        if self.depth >= 64 {
            return Err(self.error("nesting limit"));
        }
        self.depth += 1;
        let result = self.atom_inner();
        self.depth -= 1;
        result
    }
    fn atom_inner(&mut self) -> Result<Node, Error> {
        let start = self.start();
        let text = self.text().to_owned();
        self.pos += 1;
        let (kind, children) = match text.as_str() {
            "" | "}" | "\\right" => return Err(self.error("unexpected closing syntax or end")),
            "{" => {
                let row_start = self.start();
                let children = self.row(Some("}"))?;
                if self.text() != "}" {
                    return Err(self.error("unclosed group"));
                }
                let row_end = self.start();
                self.pos += 1;
                (
                    Kind::Group,
                    vec![Node::branch(
                        Kind::Row,
                        SourceRange::new(row_start, row_end),
                        children,
                    )],
                )
            }
            "\\tag" => {
                let mut tag = self.text_group(start)?;
                tag.kind = Kind::Tag;
                return Ok(tag);
            }
            "\\label" => {
                self.text_group(start)?;
                return Ok(Node::leaf(
                    Kind::Syntax,
                    SourceRange::new(start, self.consumed()),
                ));
            }
            "\\nonumber" | "\\notag" => {
                return Ok(Node::leaf(
                    Kind::Syntax,
                    SourceRange::new(start, self.consumed()),
                ));
            }
            "\\begin" => return self.matrix(start),
            "\\text" => return self.text_group(start),
            "\\sin" | "\\cos" | "\\log" | "\\lim" => {
                let name = match text.as_str() {
                    "\\sin" => "sin",
                    "\\cos" => "cos",
                    "\\log" => "log",
                    _ => "lim",
                };
                return Ok(Node::leaf(
                    Kind::Operator(name, name == "lim"),
                    SourceRange::new(start, self.consumed()),
                ));
            }
            "\\," | "\\:" | "\\;" | "\\!" | "\\quad" | "\\qquad" | "\\enspace" | "\\ "
            | "\\thinspace" => {
                let mu = match text.as_str() {
                    "\\!" => -3,
                    "\\:" => 4,
                    "\\;" => 5,
                    "\\quad" => 18,
                    "\\qquad" => 36,
                    "\\enspace" => 9,
                    "\\ " => 6,
                    _ => 3,
                };
                return Ok(Node::leaf(
                    Kind::Space(mu),
                    SourceRange::new(start, self.consumed()),
                ));
            }
            "\\hat" | "\\bar" | "\\vec" | "\\dot" | "\\ddot" | "\\tilde" | "\\widehat"
            | "\\widetilde" | "\\overline" | "\\underline" => {
                let accent = match text.as_str() {
                    "\\hat" => Accent::Hat,
                    "\\bar" => Accent::Bar,
                    "\\vec" => Accent::Vec,
                    "\\dot" => Accent::Dot,
                    "\\ddot" => Accent::Ddot,
                    "\\tilde" => Accent::Tilde,
                    "\\widehat" => Accent::WideHat,
                    "\\widetilde" => Accent::WideTilde,
                    "\\overline" => Accent::Overline,
                    _ => Accent::Underline,
                };
                (Kind::Accent(accent), vec![self.argument()?])
            }
            "\\frac" => (Kind::Fraction, vec![self.argument()?, self.argument()?]),
            "\\sqrt" => {
                self.trivia();
                if self.text() == "[" {
                    return Err(self.error("root index unsupported"));
                }
                (Kind::Root, vec![self.argument()?])
            }
            "\\mathrm" | "\\mathbf" => (
                Kind::Style(if text == "\\mathrm" {
                    Variant::Roman
                } else {
                    Variant::Bold
                }),
                vec![self.argument()?],
            ),
            "\\left" => {
                let left = self.delimiter()?;
                let row_start = self.start();
                let children = self.row(Some("\\right"))?;
                if self.text() != "\\right" {
                    return Err(self.error("missing right delimiter"));
                }
                let row_end = self.start();
                self.pos += 1;
                let right = self.delimiter()?;
                (
                    Kind::Delimited,
                    vec![
                        left,
                        Node::branch(Kind::Row, SourceRange::new(row_start, row_end), children),
                        right,
                    ],
                )
            }
            _ => {
                let (c, class) = symbol(&text).ok_or_else(|| self.error("unsupported atom"))?;
                return Ok(Node::leaf(
                    Kind::Symbol(c, class),
                    SourceRange::new(start, self.consumed()),
                ));
            }
        };
        Ok(Node::branch(
            kind,
            SourceRange::new(start, self.consumed()),
            children,
        ))
    }
    fn environment_name(&mut self) -> Result<String, Error> {
        self.trivia();
        if self.text() != "{" {
            return Err(self.error("environment name requires braces"));
        }
        self.pos += 1;
        let start = self.start();
        while !matches!(self.text(), "" | "}") {
            if !self
                .text()
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '*')
            {
                return Err(self.error("unsupported environment name"));
            }
            self.pos += 1;
        }
        let name = self.source[start..self.start()].to_owned();
        if self.text() != "}" {
            return Err(self.error("unclosed environment name"));
        }
        self.pos += 1;
        Ok(name)
    }

    fn matrix(&mut self, start: usize) -> Result<Node, Error> {
        let name = self.environment_name()?;
        let kind = match name.as_str() {
            "matrix" => MatrixKind::Plain,
            "pmatrix" => MatrixKind::Parentheses,
            "bmatrix" => MatrixKind::Brackets,
            "vmatrix" => MatrixKind::Bars,
            "cases" => MatrixKind::Cases,
            "aligned" | "align" | "align*" | "split" => MatrixKind::Aligned,
            "alignedat" => {
                let columns = self
                    .environment_name()?
                    .parse::<u8>()
                    .ok()
                    .filter(|n| *n > 0 && *n <= 32)
                    .ok_or_else(|| self.error("alignedat pair count must be 1..32"))?;
                MatrixKind::AlignedAt(columns)
            }
            "equation" | "equation*" => MatrixKind::Equation,
            "gather" | "gather*" => MatrixKind::Gather,
            "multline" | "multline*" => MatrixKind::Multline,
            _ => return Err(self.error("unsupported environment")),
        };
        let mut rows = vec![];
        let mut row_start = self.start();
        let mut cells = vec![];
        loop {
            let cell_start = self.start();
            let mut atoms = vec![];
            loop {
                self.trivia();
                if matches!(self.text(), "" | "&" | "\\\\" | "\\end") {
                    break;
                }
                atoms.push(self.atom_with_scripts()?);
            }
            let cell_end = self.start();
            cells.push(Node::branch(
                Kind::MatrixCell,
                SourceRange::new(cell_start, cell_end),
                atoms,
            ));
            if cells.len() > 64 || rows.len() > 128 {
                return Err(self.error("matrix size limit"));
            }
            if cells.len()
                > match kind {
                    MatrixKind::Equation | MatrixKind::Gather | MatrixKind::Multline => 1,
                    MatrixKind::AlignedAt(n) => n as usize * 2,
                    _ if name == "split" => 2,
                    _ => 64,
                }
            {
                return Err(self.error("too many environment columns"));
            }
            if self.text() == "&" {
                self.pos += 1;
                continue;
            }
            rows.push(Node::branch(
                Kind::MatrixRow,
                SourceRange::new(row_start, cell_end),
                std::mem::take(&mut cells),
            ));
            match self.text() {
                "\\\\" => {
                    self.pos += 1;
                    row_start = self.start();
                    // A final row separator does not create an extra empty row.
                    self.trivia();
                    if self.text() == "[" {
                        return Err(self.error("optional row spacing unsupported"));
                    }
                    if self.text() != "\\end" {
                        continue;
                    }
                }
                "\\end" => {}
                _ => return Err(self.error("unclosed environment")),
            }
            self.pos += 1;
            if self.environment_name()? != name {
                return Err(self.error("mismatched environment"));
            }
            break;
        }
        if kind == MatrixKind::Equation && rows.len() != 1 {
            return Err(self.error("equation requires one row"));
        }
        for row in &rows {
            let tags = row
                .semantic_children()
                .flat_map(|c| c.children.iter())
                .filter(|c| c.kind == Kind::Tag)
                .count();
            if tags > 1 || (!kind.display() && tags > 0) {
                return Err(self.error("unsupported tag placement"));
            }
        }
        Ok(Node::branch(
            Kind::Matrix(kind),
            SourceRange::new(start, self.consumed()),
            rows,
        ))
    }

    fn text_group(&mut self, start: usize) -> Result<Node, Error> {
        self.trivia();
        if self.text() != "{" {
            return Err(self.error("text requires braces"));
        }
        self.pos += 1;
        let mut children = vec![];
        while self.text() != "}" {
            let span = self
                .tokens
                .get(self.pos)
                .ok_or_else(|| self.error("unclosed text"))?
                .0;
            let value = self.text().to_owned();
            if value == "{" {
                if self.depth >= 64 {
                    return Err(self.error("nesting limit"));
                }
                self.depth += 1;
                let child = self.text_group(span.start);
                self.depth -= 1;
                children.push(child?);
                continue;
            }
            self.pos += 1;
            if value.starts_with('%') {
                continue;
            }
            if value.starts_with('\\') {
                let c = match value.as_str() {
                    "\\{" => '{',
                    "\\}" => '}',
                    "\\%" => '%',
                    "\\$" => '$',
                    "\\#" => '#',
                    "\\&" => '&',
                    "\\_" => '_',
                    "\\ " => ' ',
                    _ => return Err(self.error("unsupported text command")),
                };
                children.push(Node::leaf(Kind::TextChar(c), span));
            } else {
                for (offset, c) in value.char_indices() {
                    let ch = if c.is_whitespace() { ' ' } else { c };
                    children.push(Node::leaf(
                        Kind::TextChar(ch),
                        SourceRange::new(span.start + offset, span.start + offset + c.len_utf8()),
                    ));
                }
            }
        }
        self.pos += 1;
        Ok(Node::branch(
            Kind::Text,
            SourceRange::new(start, self.consumed()),
            children,
        ))
    }

    fn delimiter(&mut self) -> Result<Node, Error> {
        self.trivia();
        let span = self
            .tokens
            .get(self.pos)
            .ok_or_else(|| self.error("missing delimiter"))?
            .0;
        let c = match self.text() {
            "(" => '(',
            ")" => ')',
            "[" => '[',
            "]" => ']',
            "\\{" => '{',
            "\\}" => '}',
            "|" => "|".chars().next().unwrap(),
            "." => '\0',
            _ => return Err(self.error("unsupported delimiter")),
        };
        self.pos += 1;
        Ok(Node::leaf(Kind::Symbol(c, Class::Ord), span))
    }
}
fn symbol(text: &str) -> Option<(char, Class)> {
    use Class::*;
    let c = if text.starts_with('\\') {
        // Explicit subset: never silently interpret unknown commands or accents.
        match text {
            "\\alpha" => 'α',
            "\\beta" => 'β',
            "\\gamma" => 'γ',
            "\\delta" => 'δ',
            "\\epsilon" => 'ϵ',
            "\\varepsilon" => 'ε',
            "\\zeta" => 'ζ',
            "\\eta" => 'η',
            "\\theta" => 'θ',
            "\\vartheta" => 'ϑ',
            "\\iota" => 'ι',
            "\\kappa" => 'κ',
            "\\lambda" => 'λ',
            "\\mu" => 'μ',
            "\\nu" => 'ν',
            "\\xi" => 'ξ',
            "\\pi" => 'π',
            "\\rho" => 'ρ',
            "\\sigma" => 'σ',
            "\\tau" => 'τ',
            "\\upsilon" => 'υ',
            "\\phi" => 'ϕ',
            "\\varphi" => 'φ',
            "\\chi" => 'χ',
            "\\psi" => 'ψ',
            "\\omega" => 'ω',
            "\\Gamma" => 'Γ',
            "\\Delta" => 'Δ',
            "\\Theta" => 'Θ',
            "\\Lambda" => 'Λ',
            "\\Xi" => 'Ξ',
            "\\Pi" => 'Π',
            "\\Sigma" => 'Σ',
            "\\Upsilon" => 'Υ',
            "\\Phi" => 'Φ',
            "\\Psi" => 'Ψ',
            "\\Omega" => 'Ω',
            "\\sum" => '∑',
            "\\int" => '∫',
            "\\leftarrow" => '←',
            "\\Rightarrow" => '⇒',
            "\\Leftarrow" => '⇐',
            "\\leftrightarrow" => '↔',
            "\\Leftrightarrow" => '⇔',
            "\\mapsto" => '↦',
            "\\uparrow" => '↑',
            "\\downarrow" => '↓',
            "\\partial" => '∂',
            "\\nabla" => '∇',
            "\\forall" => '∀',
            "\\exists" => '∃',
            "\\notin" => '∉',
            "\\subset" => '⊂',
            "\\subseteq" => '⊆',
            "\\cup" => '∪',
            "\\cap" => '∩',
            "\\ldots" => '…',
            "\\cdots" => '⋯',
            "\\infty" => '∞',
            "\\times" => '×',
            "\\cdot" => '⋅',
            "\\pm" => '±',
            "\\mp" => '∓',
            "\\le" | "\\leq" => '≤',
            "\\ge" | "\\geq" => '≥',
            "\\ne" | "\\neq" => '≠',
            "\\in" => '∈',
            "\\to" | "\\rightarrow" => '→',
            "\\approx" => '≈',
            "\\equiv" => '≡',
            "\\{" => '{',
            "\\}" => '}',
            _ => return None,
        }
    } else {
        let mut chars = text.chars();
        let c = chars.next()?;
        if chars.next().is_some() {
            return None;
        }
        c
    };
    let class = match c {
        '∑' | '∫' => Op,
        '+' | '-' | '−' | '×' | '⋅' | '±' | '∓' | '*' | '∪' | '∩' => Bin,
        '=' | '<' | '>' | '≤' | '≥' | '≠' | '∈' | '→' | '≈' | '≡' | '←' | '⇒' | '⇐' | '↔' | '⇔'
        | '↦' | '↑' | '↓' | '∉' | '⊂' | '⊆' => Rel,
        '(' | '[' | '{' => Open,
        ')' | ']' | '}' => Close,
        ',' | ';' => Punct,
        'a'..='z'
        | 'A'..='Z'
        | '0'..='9'
        | 'α'..='ω'
        | 'Γ'
        | 'Δ'
        | 'Θ'
        | 'Λ'
        | 'Ξ'
        | 'Π'
        | 'Σ'
        | 'Υ'
        | 'Φ'
        | 'Ψ'
        | 'Ω'
        | 'ϵ'
        | 'ϕ'
        | 'ϑ'
        | '∞'
        | '∂'
        | '∇'
        | '∀'
        | '∃'
        | '…'
        | '⋯'
        | '/'
        | '|'
        | '.'
        | ':' => Ord,
        _ => return None,
    };
    Some((if c == '-' { '−' } else { c }, class))
}

/// Find an existing sudare-core block by its absolute source range.
/// The core parser remains responsible for document boundaries.
pub fn document_node(snapshot: &Snapshot, range: SourceRange) -> Option<&sudare_core::Node> {
    fn find(nodes: &[sudare_core::Node], range: SourceRange) -> Option<&sudare_core::Node> {
        for n in nodes {
            if n.span == range {
                return Some(n);
            }
            if n.span.start <= range.start && n.span.end >= range.end {
                if let Some(found) = find(&n.children, range) {
                    return Some(found);
                }
            }
        }
        None
    }
    find(snapshot.nodes(), range)
}

/// Parse a display block already delimited by sudare-core. Opening/closing
/// syntax belongs to the returned environment; offsets address the document.
pub fn parse_document_node(snapshot: &Snapshot, block: &sudare_core::Node) -> Result<Node, Error> {
    use sudare_core::{MathKind, NodeKind, OpaqueReason};
    match block.kind {
        NodeKind::Math(MathKind::Brackets | MathKind::DisplayDollar) => {
            let spans = block.math_spans().ok_or(Error {
                span: block.span,
                reason: "invalid display block",
            })?;
            let mut cell = parse_range(snapshot, spans.body)?;
            cell.kind = Kind::MatrixCell;
            let row = Node::branch(Kind::MatrixRow, spans.body, vec![cell]);
            Ok(Node::branch(
                Kind::Matrix(MatrixKind::Equation),
                spans.whole,
                vec![row],
            ))
        }
        NodeKind::Opaque(OpaqueReason::UnknownEnvironment) => {
            let parsed = parse_range(snapshot, block.span)?;
            let valid = {
                let mut children = parsed.semantic_children();
                matches!((children.next(), children.next()), (Some(n), None) if matches!(n.kind, Kind::Matrix(_)))
            };
            if valid {
                Ok(parsed)
            } else {
                Err(Error {
                    span: block.span,
                    reason: "not a supported math environment",
                })
            }
        }
        _ => Err(Error {
            span: block.span,
            reason: "not a display block",
        }),
    }
}
