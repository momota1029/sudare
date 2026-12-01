use crate::{
    CommandId, Diagnostic, DiagnosticKind, HeadingLevel, MathKind, Node, NodeKind, OpaqueReason,
    SourceRange, Token, TokenKind,
};

const MAX_NESTING: usize = 64;

pub(crate) fn parse(source: &str, tokens: &[Token]) -> (Vec<Node>, Vec<Diagnostic>) {
    let mut parser = Parser {
        source,
        tokens,
        pairs: group_pairs(tokens),
        diagnostics: tokens
            .last()
            .filter(|token| token.kind == TokenKind::OpaqueTail)
            .map(|token| Diagnostic {
                span: token.span,
                kind: DiagnosticKind::UnsafeSyntax,
            })
            .into_iter()
            .collect(),
    };
    let nodes = parser.nodes(0, tokens.len(), Context::default());
    (nodes, parser.diagnostics)
}

/// Square brackets can nest, but brackets inside braces cannot close an outer option.
fn group_pairs(tokens: &[Token]) -> Vec<Option<usize>> {
    use TokenKind::*;

    let mut pairs = vec![None; tokens.len()];
    let mut braces = Vec::new();
    let mut brackets = Vec::new();
    for (index, token) in tokens.iter().enumerate() {
        match token.kind {
            OpenBrace => braces.push((index, brackets.len())),
            CloseBrace => {
                if let Some((open, floor)) = braces.pop() {
                    brackets.truncate(floor);
                    pairs[open] = Some(index);
                } else {
                    brackets.clear();
                }
            }
            OpenBracket => brackets.push(index),
            CloseBracket => {
                let floor = braces.last().map_or(0, |&(_, floor)| floor);
                if brackets.len() > floor {
                    pairs[brackets.pop().unwrap()] = Some(index);
                }
            }
            _ => {}
        }
    }
    pairs
}

#[derive(Clone, Copy, Default)]
struct Context {
    depth: usize,
    math: bool,
}

impl Context {
    fn nested(self) -> Self {
        Self {
            depth: self.depth + 1,
            ..self
        }
    }
}

struct Parser<'a> {
    source: &'a str,
    tokens: &'a [Token],
    pairs: Vec<Option<usize>>,
    diagnostics: Vec<Diagnostic>,
}

impl Parser<'_> {
    fn nodes(&mut self, mut index: usize, limit: usize, context: Context) -> Vec<Node> {
        let mut nodes = Vec::new();
        while index < limit {
            let (node, end) = self.item(index, limit, context);
            nodes.push(node);
            index = end;
        }
        nodes
    }

    fn item(&mut self, index: usize, limit: usize, context: Context) -> (Node, usize) {
        use TokenKind::*;

        let kind = self.tokens[index].kind;
        match kind {
            OpenBrace => self.group(index, limit, context),
            Dollar | ControlSymbol if !context.math && self.math_open(index, limit).is_some() => {
                self.math(index, limit, context)
            }
            ControlWord | ControlSymbol => self.command(index, limit, context),
            UnclosedVerbatim => self.problem(
                index,
                index + 1,
                OpaqueReason::Verbatim,
                DiagnosticKind::UnclosedVerbatim,
            ),
            Verbatim => self.opaque(index, index + 1, OpaqueReason::Verbatim),
            RawEnvironment => self.opaque(index, index + 1, OpaqueReason::UnknownEnvironment),
            OpaqueTail => self.opaque(index, index + 1, OpaqueReason::UnsafeTail),
            CloseBrace | Dollar => self.problem(
                index,
                index + 1,
                OpaqueReason::Malformed,
                DiagnosticKind::UnexpectedDelimiter,
            ),
            _ => {
                let node_kind = if kind.is_trivia() {
                    NodeKind::Trivia
                } else {
                    NodeKind::Text
                };
                self.node(index, index + 1, node_kind, Vec::new())
            }
        }
    }

    fn group(&mut self, index: usize, limit: usize, context: Context) -> (Node, usize) {
        let Some(close) = self.paired_close(index, limit) else {
            return self.problem(
                index,
                limit,
                OpaqueReason::Malformed,
                DiagnosticKind::UnclosedGroup,
            );
        };
        if context.depth == MAX_NESTING {
            return self.nesting_limit(index, close + 1);
        }
        let children = self.nodes(index + 1, close, context.nested());
        self.node(index, close + 1, NodeKind::Group, children)
    }

    fn command(&mut self, index: usize, limit: usize, context: Context) -> (Node, usize) {
        let name = self.text(index);
        match name {
            "\\begin" => {
                return match self.environment_end(index, limit) {
                    Some(end) => self.opaque(index, end, OpaqueReason::UnknownEnvironment),
                    None => self.problem(
                        index,
                        limit,
                        OpaqueReason::UnknownEnvironment,
                        DiagnosticKind::UnclosedEnvironment,
                    ),
                };
            }
            "\\end" => {
                return self.problem(
                    index,
                    limit,
                    OpaqueReason::UnknownEnvironment,
                    DiagnosticKind::UnclosedEnvironment,
                );
            }
            "\\(" | "\\[" | "\\)" | "\\]" | "\\" => {
                return self.problem(
                    index,
                    index + 1,
                    OpaqueReason::Malformed,
                    DiagnosticKind::UnexpectedDelimiter,
                );
            }
            _ => {}
        }

        let Some(spec) = command_spec(name, context.math) else {
            return match self.unknown_arguments(index + 1, limit) {
                Some(end) => self.opaque(index, end, OpaqueReason::UnknownCommand),
                None => self.problem(
                    index,
                    limit,
                    OpaqueReason::UnknownCommand,
                    DiagnosticKind::UnclosedGroup,
                ),
            };
        };
        let (arguments, end) = match self.scan_arguments(index + 1, limit, spec.arguments) {
            Ok(result) => result,
            Err((end, diagnostic)) => {
                return self.problem(index, end, OpaqueReason::Malformed, diagnostic);
            }
        };
        let children = arguments
            .into_iter()
            .map(|open| self.group(open, end, context).0)
            .collect();
        self.node(index, end, spec.kind, children)
    }

    fn scan_arguments(
        &self,
        mut end: usize,
        limit: usize,
        spec: &[Argument],
    ) -> Result<(Vec<usize>, usize), (usize, DiagnosticKind)> {
        let mut arguments = Vec::new();
        for argument in spec {
            let next = self.skip_trivia(end, limit);
            let expected = match argument {
                Argument::Star => TokenKind::Star,
                Argument::Optional => TokenKind::OpenBracket,
                Argument::Required => TokenKind::OpenBrace,
            };
            if !self.at(next, limit, expected) {
                if matches!(argument, Argument::Required) {
                    return Err((end, DiagnosticKind::MissingArgument));
                }
                continue;
            }
            if matches!(argument, Argument::Star) {
                end = next + 1;
                continue;
            }
            let close = self
                .paired_close(next, limit)
                .ok_or((limit, DiagnosticKind::UnclosedGroup))?;
            arguments.push(next);
            end = close + 1;
        }
        Ok((arguments, end))
    }

    fn unknown_arguments(&self, mut end: usize, limit: usize) -> Option<usize> {
        loop {
            let next = self.skip_trivia(end, limit);
            if !self.at(next, limit, TokenKind::OpenBrace)
                && !self.at(next, limit, TokenKind::OpenBracket)
            {
                return Some(end);
            }
            end = self.paired_close(next, limit)? + 1;
        }
    }

    fn environment_end(&self, index: usize, limit: usize) -> Option<usize> {
        let (name, mut next) = self.environment_name(index + 1, limit)?;
        let mut names = vec![name];
        while next < limit {
            match self.tokens[next].kind {
                TokenKind::OpenBrace => next = self.paired_close(next, limit)? + 1,
                TokenKind::OpaqueTail | TokenKind::CloseBrace => return None,
                TokenKind::ControlWord => match self.text(next) {
                    "\\begin" => {
                        let (name, end) = self.environment_name(next + 1, limit)?;
                        names.push(name);
                        next = end;
                    }
                    "\\end" => {
                        let (name, end) = self.environment_name(next + 1, limit)?;
                        if names.pop()? != name {
                            return None;
                        }
                        if names.is_empty() {
                            return Some(end);
                        }
                        next = end;
                    }
                    _ => next += 1,
                },
                _ => next += 1,
            }
        }
        None
    }

    fn environment_name(&self, index: usize, limit: usize) -> Option<(&str, usize)> {
        let open = self.skip_trivia(index, limit);
        if !self.at(open, limit, TokenKind::OpenBrace) {
            return None;
        }
        let close = self.paired_close(open, limit)?;
        let name = &self.source[self.tokens[open].span.end..self.tokens[close].span.start];
        if name.is_empty()
            || !name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"*-_@:".contains(&b))
        {
            return None;
        }
        Some((name, close + 1))
    }

    fn math(&mut self, index: usize, limit: usize, context: Context) -> (Node, usize) {
        let (kind, open_end) = self.math_open(index, limit).unwrap();
        let Some((close, end)) = self.math_end(open_end, limit, kind) else {
            return self.problem(
                index,
                limit,
                OpaqueReason::Malformed,
                DiagnosticKind::UnclosedMath,
            );
        };
        if context.depth == MAX_NESTING {
            return self.nesting_limit(index, end);
        }
        let children = self.nodes(
            open_end,
            close,
            Context {
                math: true,
                ..context.nested()
            },
        );
        self.node(index, end, NodeKind::Math(kind), children)
    }

    fn math_open(&self, index: usize, limit: usize) -> Option<(MathKind, usize)> {
        let (kind, width) = match self.text(index) {
            "$" if self.at(index + 1, limit, TokenKind::Dollar) => (MathKind::DisplayDollar, 2),
            "$" => (MathKind::InlineDollar, 1),
            "\\(" => (MathKind::Parentheses, 1),
            "\\[" => (MathKind::Brackets, 1),
            _ => return None,
        };
        Some((kind, index + width))
    }

    fn math_end(&self, mut index: usize, limit: usize, math: MathKind) -> Option<(usize, usize)> {
        use MathKind::*;
        use TokenKind::*;

        while index < limit {
            match self.tokens[index].kind {
                Dollar if math == InlineDollar => return Some((index, index + 1)),
                Dollar if math == DisplayDollar && self.at(index + 1, limit, Dollar) => {
                    return Some((index, index + 2));
                }
                ControlWord | ControlSymbol => {
                    let name = self.text(index);
                    index = match (math, name) {
                        (Parentheses, "\\)") | (Brackets, "\\]") => {
                            return Some((index, index + 1));
                        }
                        (_, "\\begin") => self.environment_end(index, limit)?,
                        (_, "\\end") => return None,
                        _ => self.math_command_end(index, limit, name)?,
                    };
                }
                OpenBrace => index = self.paired_close(index, limit)? + 1,
                OpaqueTail | CloseBrace => return None,
                _ => index += 1,
            }
        }
        None
    }

    fn math_command_end(&self, index: usize, limit: usize, name: &str) -> Option<usize> {
        let Some(spec) = command_spec(name, true) else {
            return self.unknown_arguments(index + 1, limit);
        };
        match self.scan_arguments(index + 1, limit, spec.arguments) {
            Ok((_, end)) | Err((end, DiagnosticKind::MissingArgument)) => Some(end),
            Err(_) => None,
        }
    }

    fn paired_close(&self, index: usize, limit: usize) -> Option<usize> {
        self.pairs[index].filter(|&close| close < limit)
    }

    fn skip_trivia(&self, mut index: usize, limit: usize) -> usize {
        while index < limit && self.tokens[index].kind.is_trivia() {
            index += 1;
        }
        index
    }

    fn at(&self, index: usize, limit: usize, kind: TokenKind) -> bool {
        index < limit && self.tokens[index].kind == kind
    }

    fn text(&self, index: usize) -> &'_ str {
        let span = self.tokens[index].span;
        &self.source[span.start..span.end]
    }

    fn node(&self, start: usize, end: usize, kind: NodeKind, children: Vec<Node>) -> (Node, usize) {
        let span = self.span(start, end);
        (
            Node {
                kind,
                span,
                children,
            },
            end,
        )
    }

    fn span(&self, start: usize, end: usize) -> SourceRange {
        SourceRange::new(self.tokens[start].span.start, self.tokens[end - 1].span.end)
    }

    fn opaque(&self, start: usize, end: usize, reason: OpaqueReason) -> (Node, usize) {
        self.node(start, end, NodeKind::Opaque(reason), Vec::new())
    }

    fn problem(
        &mut self,
        start: usize,
        end: usize,
        reason: OpaqueReason,
        kind: DiagnosticKind,
    ) -> (Node, usize) {
        self.diagnostics.push(Diagnostic {
            span: self.span(start, end),
            kind,
        });
        self.opaque(start, end, reason)
    }

    fn nesting_limit(&mut self, start: usize, end: usize) -> (Node, usize) {
        self.problem(
            start,
            end,
            OpaqueReason::NestingLimit,
            DiagnosticKind::NestingLimit,
        )
    }
}

#[derive(Clone, Copy, Debug)]
enum Argument {
    Star,
    Optional,
    Required,
}

struct CommandSpec {
    kind: NodeKind,
    arguments: &'static [Argument],
}

fn command_spec(name: &str, math: bool) -> Option<CommandSpec> {
    use Argument::*;
    use CommandId::*;
    use HeadingLevel::*;
    use NodeKind::{Command, Heading};

    let (kind, arguments): (_, &[_]) = match name {
        "\\section" if !math => (Heading(Section), &[Star, Optional, Required]),
        "\\subsection" if !math => (Heading(Subsection), &[Star, Optional, Required]),
        "\\subsubsection" if !math => (Heading(Subsubsection), &[Star, Optional, Required]),
        "\\paragraph" if !math => (Heading(Paragraph), &[Star, Optional, Required]),
        "\\subparagraph" if !math => (Heading(Subparagraph), &[Star, Optional, Required]),
        "\\textbf" | "\\textit" | "\\emph" | "\\texttt" => (Command(TextFormatting), &[Required]),
        "\\%" | "\\$" | "\\&" | "\\#" | "\\_" | "\\{" | "\\}" | "\\ " | "\\\\" => {
            (Command(TextSymbol), &[])
        }
        "\\frac" | "\\dfrac" | "\\tfrac" if math => (Command(Fraction), &[Required, Required]),
        "\\sqrt" if math => (Command(Root), &[Optional, Required]),
        "\\mathbf" | "\\mathrm" | "\\mathit" | "\\mathcal" | "\\text" if math => {
            (Command(MathFormatting), &[Required])
        }
        "\\alpha" | "\\beta" | "\\gamma" | "\\delta" | "\\epsilon" | "\\theta" | "\\lambda"
        | "\\mu" | "\\pi" | "\\rho" | "\\sigma" | "\\phi" | "\\psi" | "\\omega" | "\\Gamma"
        | "\\Delta" | "\\Theta" | "\\Lambda" | "\\Pi" | "\\Sigma" | "\\Phi" | "\\Psi"
        | "\\Omega" | "\\sum" | "\\prod" | "\\int" | "\\infty" | "\\cdot" | "\\times" | "\\pm"
        | "\\leq" | "\\geq" | "\\neq" | "\\to" | "\\in" | "\\ldots" | "\\sin" | "\\cos"
        | "\\tan" | "\\log" | "\\ln" | "\\exp" | "\\lim" | "\\," | "\\;" | "\\!"
            if math =>
        {
            (Command(MathSymbol), &[])
        }
        _ => return None,
    };
    Some(CommandSpec { kind, arguments })
}
