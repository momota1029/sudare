use std::{cell::{Cell, OnceCell}, collections::HashMap, ops::Range};

use ratex_parser::{Mode, macro_expander::MacroExpander};

use crate::{
    CommandId, Diagnostic, DiagnosticKind, HeadingLevel, MathKind, Node, NodeKind, OpaqueReason,
    SourceRange, Token, TokenKind,
};

use crate::lexer::Lexed;
use crate::macros::{self, Definition, MacroExpansion, Scopes};

const MAX_NESTING: usize = 64;
const MACRO_ARGUMENTS: [Argument; 9] = [Argument::Required; 9];
const OPTIONAL_MACRO_ARGUMENTS: [Argument; 9] = {
    let mut arguments = MACRO_ARGUMENTS;
    arguments[0] = Argument::Optional;
    arguments
};

const CHECKPOINT_INTERVAL: usize = 128;

#[derive(Clone, Copy, Debug)]
pub(crate) struct Checkpoint {
    pub(crate) byte: usize,
    pub(crate) lex_end: usize,
    pub(crate) tokens: usize,
    pub(crate) nodes: usize,
    pub(crate) diagnostics: usize,
    pub(crate) expansions: usize,
    pub(crate) definitions: usize,
    pub(crate) macro_budget: usize,
}

impl Checkpoint {
    pub(crate) const START: Self = Self {
        byte: 0,
        lex_end: 0,
        tokens: 0,
        nodes: 0,
        diagnostics: 0,
        expansions: 0,
        definitions: 0,
        macro_budget: macros::DOCUMENT_TOKEN_BUDGET,
    };
}

#[derive(Clone, Debug)]
pub(crate) struct DefinitionSite {
    pub(crate) name: SourceRange,
    pub(crate) body: Range<usize>,
    arity: usize,
}

pub(crate) struct Parsed {
    pub(crate) nodes: Vec<Node>,
    pub(crate) diagnostics: Vec<Diagnostic>,
    pub(crate) expansions: Vec<MacroExpansion>,
    pub(crate) definitions: Vec<DefinitionSite>,
    pub(crate) checkpoints: Vec<Checkpoint>,
}

/// Parse from a top-level checkpoint. A trial cut has at least one real token
/// after it and succeeds only if all prefix items finish without reading past it.
pub(crate) fn parse(
    source: &str,
    lexed: &Lexed,
    start: Checkpoint,
    prefix_tokens: &[Token],
    definitions: &[DefinitionSite],
    cut: Option<usize>,
) -> Option<Parsed> {
    let tokens = &lexed.tokens;
    let mut scope = std::collections::HashMap::with_capacity(definitions.len());
    for site in definitions {
        scope.insert(
            site.name.slice(source).expect("definition before restart"),
            Definition { arity: site.arity, body: &prefix_tokens[site.body.clone()] },
        );
    }
    let mut parser = Parser {
        source,
        tokens,
        pairs: group_pairs(tokens.iter().map(|token| token.kind)),
        scopes: vec![scope],
        renderer_names: OnceCell::new(),
        expansions: Vec::new(),
        definitions: Vec::new(),
        token_base: start.tokens,
        macro_budget: start.macro_budget,
        diagnostics: Vec::new(),
        observed: Cell::new(0),
    };
    let mut nodes = Vec::new();
    let mut checkpoints = Vec::new();
    let mut index = 0;
    let mut last_checkpoint = 0;
    while index < cut.unwrap_or(tokens.len()) {
        let (node, end) = parser.item(index, tokens.len(), Context::default());
        nodes.push(node);
        index = end;
        if index < tokens.len()
            && parser.observed.get() <= index
            && (index - last_checkpoint >= CHECKPOINT_INTERVAL || cut == Some(index))
        {
            checkpoints.push(Checkpoint {
                byte: tokens[index].span.start,
                lex_end: lexed.frontier(index, tokens[index].span.start, start.lex_end),
                tokens: start.tokens + index,
                nodes: start.nodes + nodes.len(),
                diagnostics: start.diagnostics + parser.diagnostics.len(),
                expansions: start.expansions + parser.expansions.len(),
                definitions: start.definitions + parser.definitions.len(),
                macro_budget: parser.macro_budget,
            });
            last_checkpoint = index;
        }
    }
    if cut.is_some_and(|cut| index != cut || last_checkpoint != cut) {
        return None;
    }
    Some(Parsed {
        nodes,
        diagnostics: parser.diagnostics,
        expansions: parser.expansions,
        definitions: parser.definitions,
        checkpoints,
    })
}

/// Square brackets can nest, but brackets inside braces cannot close an outer option.
pub(crate) fn group_pairs(tokens: impl ExactSizeIterator<Item = TokenKind>) -> Vec<Option<usize>> {
    use TokenKind::*;

    let mut pairs = vec![None; tokens.len()];
    let mut braces = Vec::new();
    let mut brackets = Vec::new();
    for (index, kind) in tokens.enumerate() {
        match kind {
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
    scopes: Scopes<'a>,
    renderer_names: OnceCell<MacroExpander<'static>>,
    expansions: Vec<MacroExpansion>,
    definitions: Vec<DefinitionSite>,
    token_base: usize,
    macro_budget: usize,
    // Exclusive token frontier, including failed tests at the input limit.
    observed: Cell<usize>,
}

impl<'a> Parser<'a> {
    fn nodes(&mut self, mut index: usize, limit: usize, context: Context) -> Vec<Node> {
        let mut nodes = Vec::new();
        while index < limit {
            let (node, end) = self.item(index, limit, context);
            nodes.push(node);
            index = end;
        }
        nodes
    }

    fn scoped_nodes(&mut self, index: usize, limit: usize, context: Context) -> Vec<Node> {
        self.scopes.push(Default::default());
        let nodes = self.nodes(index, limit, context);
        self.scopes.pop();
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
        let children = self.scoped_nodes(index + 1, close, context.nested());
        self.node(index, close + 1, NodeKind::Group, children)
    }

    fn command(&mut self, index: usize, limit: usize, context: Context) -> (Node, usize) {
        let name = self.text(index);
        match name {
            "\\newcommand" | "\\renewcommand" => return self.macro_definition(index, limit),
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

        if let Some(definition) = macros::lookup(&self.scopes, name) {
            let arity = definition.arity;
            return self.macro_call(index, limit, context, name, arity);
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

    fn macro_definition(&mut self, index: usize, limit: usize) -> (Node, usize) {
        let Some((name, arity, body, end)) = self.scan_definition(index, limit) else {
            // A renewal outside our supported syntax can change how the rest of
            // this scope expands. Keep that source visible until the scope ends.
            let end = if self.text(index) == "\\renewcommand" {
                limit
            } else {
                self.unknown_definition_end(index, limit).unwrap_or(limit)
            };
            return self.problem(
                index,
                end,
                OpaqueReason::MacroExpansion,
                DiagnosticKind::InvalidMacroDefinition,
            );
        };
        self.bind(name, arity, body);
        self.node(index, end, NodeKind::MacroDefinition, Vec::new())
    }

    fn scan_definition(
        &self,
        index: usize,
        limit: usize,
    ) -> Option<(usize, usize, Range<usize>, usize)> {
        use Argument::{Optional, Required};

        let (groups, end) = self
            .scan_arguments(index + 1, limit, &[Required, Optional, Required])
            .ok()?;
        let name_open = groups[0];
        let name_close = self.paired_close(name_open, limit)?;
        let name_index = self.single_item(name_open, name_close)?;
        if self.tokens[name_index].kind != TokenKind::ControlWord {
            return None;
        }
        let name = self.text(name_index);
        let defined = macros::lookup(&self.scopes, name).is_some();
        if self.text(index) == "\\renewcommand" {
            if !defined {
                return None;
            }
        } else if defined
            || command_spec(name, true).is_some()
            || command_spec(name, false).is_some()
            || self
                .renderer_names
                .get_or_init(|| MacroExpander::new("", Mode::Math))
                .is_defined(name)
        {
            return None;
        }
        let arity = if groups.len() == 3 {
            self.macro_arity(groups[1], limit)?
        } else {
            0
        };
        let body = groups[groups.len() - 1] + 1..end - 1;
        if self.tokens[body.clone()].iter().any(|token| {
            token.kind == TokenKind::Parameter
                && macros::parameter(self.source, token.span).is_none_or(|index| index >= arity)
        }) {
            return None;
        }
        Some((name_index, arity, body, end))
    }

    fn bind(&mut self, name: usize, arity: usize, body: Range<usize>) {
        if self.scopes.len() == 1 {
            self.definitions.push(DefinitionSite {
                name: self.tokens[name].span,
                arity,
                body: body.start + self.token_base..body.end + self.token_base,
            });
        }
        let name = self.text(name);
        let definition = Definition { arity, body: &self.tokens[body] };
        self.scopes.last_mut().expect("macro scope").insert(name, definition);
    }

    fn macro_arity(&self, open: usize, limit: usize) -> Option<usize> {
        let close = self.paired_close(open, limit)?;
        match self.text(self.single_item(open, close)?).as_bytes() {
            [digit @ b'0'..=b'9'] => Some(usize::from(*digit - b'0')),
            _ => None,
        }
    }

    fn renewal_signature(
        &self,
        index: usize,
        limit: usize,
    ) -> Option<(&'a str, &'static [Argument], usize)> {
        use Argument::{Optional, Required};

        let mut name = self.skip_trivia(index + 1, limit);
        if self.at(name, limit, TokenKind::Star) {
            name = self.skip_trivia(name + 1, limit);
        }
        let (name, after_name) = if self.at(name, limit, TokenKind::OpenBrace) {
            let close = self.paired_close(name, limit)?;
            (self.single_item(name, close)?, close + 1)
        } else {
            (name, name + 1)
        };
        if !self.at(name, limit, TokenKind::ControlWord) {
            return None;
        }
        let (groups, end) = self
            .scan_arguments(after_name, limit, &[Optional, Optional, Required])
            .ok()?;
        let arity = if groups.len() > 1 {
            self.macro_arity(groups[0], limit)?
        } else {
            0
        };
        let arguments = if groups.len() == 3 {
            if arity == 0 {
                return None;
            }
            &OPTIONAL_MACRO_ARGUMENTS[..arity]
        } else {
            &MACRO_ARGUMENTS[..arity]
        };
        Some((self.text(name), arguments, end))
    }

    fn single_item(&self, open: usize, close: usize) -> Option<usize> {
        let item = self.skip_trivia(open + 1, close);
        (item < close && self.skip_trivia(item + 1, close) == close).then_some(item)
    }

    fn macro_call(
        &mut self,
        index: usize,
        limit: usize,
        context: Context,
        name: &'a str,
        arity: usize,
    ) -> (Node, usize) {
        let (groups, end) = match self.scan_arguments(index + 1, limit, &MACRO_ARGUMENTS[..arity]) {
            Ok(result) => result,
            Err((end, diagnostic)) => {
                return self.problem(index, end, OpaqueReason::MacroExpansion, diagnostic);
            }
        };
        let arguments = groups
            .into_iter()
            .map(|open| {
                let close = self.pairs[open].expect("scanned argument");
                macros::CallArgument {
                    span: SourceRange::new(
                        self.tokens[open].span.end,
                        self.tokens[close].span.start,
                    ),
                    tokens: &self.tokens[open + 1..close],
                }
            })
            .collect::<Vec<_>>();
        match macros::expand(
            self.source,
            &self.scopes,
            name,
            &arguments,
            context.math,
            &mut self.macro_budget,
        ) {
            Ok(tokens) => {
                self.expansions.push(MacroExpansion {
                    invocation: self.span(index, end),
                    tokens,
                });
                self.node(index, end, NodeKind::MacroCall, Vec::new())
            }
            Err(kind) => self.problem(index, end, OpaqueReason::MacroExpansion, kind),
        }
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
            if !self.at(next, limit, argument.token_kind()) {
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
                TokenKind::ControlWord | TokenKind::ControlSymbol => match self.text(next) {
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
                    _ => next = self.protected_command_end(next, limit, false)?,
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
        // Boundary scanning sees the same local definitions as the body parse.
        // Discard its temporary bindings before parsing the confirmed body.
        self.scopes.push(Default::default());
        let boundary = self.math_end(open_end, limit, kind);
        self.scopes.pop();
        let Some((close, end)) = boundary else {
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
        let children = self.scoped_nodes(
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

    fn math_end(
        &mut self,
        mut index: usize,
        limit: usize,
        math: MathKind,
    ) -> Option<(usize, usize)> {
        use MathKind::*;
        use TokenKind::*;

        // Unsupported renewals still determine which delimiters belong to their arguments.
        let mut boundary_signatures = HashMap::new();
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
                        (_, "\\newcommand" | "\\renewcommand") => {
                            if let Some((name, arity, body, end)) = self.scan_definition(index, limit) {
                                self.bind(name, arity, body);
                                boundary_signatures.remove(self.text(name));
                                end
                            } else if name == "\\renewcommand" {
                                let (name, arguments, end) = self.renewal_signature(index, limit)?;
                                boundary_signatures.insert(name, arguments);
                                end
                            } else {
                                self.unknown_definition_end(index, limit)?
                            }
                        }
                        _ => match boundary_signatures.get(name) {
                            Some(arguments) => self.protected_arguments_end(index, limit, arguments)?,
                            None => self.protected_command_end(index, limit, true)?,
                        },
                    };
                }
                OpenBrace => index = self.paired_close(index, limit)? + 1,
                OpaqueTail | CloseBrace => return None,
                _ => index += 1,
            }
        }
        None
    }

    fn protected_command_end(&self, index: usize, limit: usize, math: bool) -> Option<usize> {
        let name = self.text(index);
        let arguments = if let Some(definition) = macros::lookup(&self.scopes, name) {
            &MACRO_ARGUMENTS[..definition.arity]
        } else if let Some(spec) = command_spec(name, math) {
            spec.arguments
        } else if matches!(name, "\\newcommand" | "\\renewcommand") {
            return self.unknown_definition_end(index, limit);
        } else {
            return self.unknown_arguments(index + 1, limit);
        };
        self.protected_arguments_end(index, limit, arguments)
    }

    fn protected_arguments_end(
        &self,
        index: usize,
        limit: usize,
        arguments: &[Argument],
    ) -> Option<usize> {
        match self.scan_arguments(index + 1, limit, arguments) {
            Ok((_, end)) | Err((end, DiagnosticKind::MissingArgument)) => Some(end),
            Err(_) => None,
        }
    }

    fn unknown_definition_end(&self, index: usize, limit: usize) -> Option<usize> {
        let next = self.skip_trivia(index + 1, limit);
        let start = if self.at(next, limit, TokenKind::Star) {
            next + 1
        } else {
            index + 1
        };
        self.unknown_arguments(start, limit)
    }

    fn paired_close(&self, index: usize, limit: usize) -> Option<usize> {
        let close = self.pairs[index].filter(|&close| close < limit);
        self.observe(close.unwrap_or(limit));
        close
    }

    fn skip_trivia(&self, mut index: usize, limit: usize) -> usize {
        while index < limit && self.tokens[index].kind.is_trivia() {
            index += 1;
        }
        self.observe(index);
        index
    }

    fn at(&self, index: usize, limit: usize, kind: TokenKind) -> bool {
        self.observe(index);
        index < limit && self.tokens[index].kind == kind
    }

    fn observe(&self, index: usize) {
        self.observed.set(self.observed.get().max(index + 1));
    }

    fn text(&self, index: usize) -> &'a str {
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
pub(crate) enum Argument {
    Star,
    Optional,
    Required,
}

impl Argument {
    pub(crate) fn token_kind(self) -> TokenKind {
        match self {
            Self::Star => TokenKind::Star,
            Self::Optional => TokenKind::OpenBracket,
            Self::Required => TokenKind::OpenBrace,
        }
    }
}

pub(crate) struct CommandSpec {
    pub(crate) kind: NodeKind,
    pub(crate) arguments: &'static [Argument],
}

pub(crate) fn command_spec(name: &str, math: bool) -> Option<CommandSpec> {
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
