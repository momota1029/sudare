//! A lossless UTF-8 source model and a conservative parser for a subset of LaTeX.

mod cursor;
mod edit;
mod lexer;
mod parser;
mod syntax;

pub use cursor::{Affinity, MathSpans, Selection, Side, SourcePoint, TextProjection};
pub use edit::{EditBuffer, EditError, SourceEdit};
pub use syntax::{
    CommandId, Diagnostic, DiagnosticKind, HeadingLevel, MathKind, Node, NodeKind, OpaqueReason,
    SourceRange, Token, TokenKind,
};

/// A source buffer and the syntax and diagnostics derived from it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Snapshot {
    source: String,
    tokens: Vec<Token>,
    nodes: Vec<Node>,
    diagnostics: Vec<Diagnostic>,
}

impl Snapshot {
    pub fn parse(source: String) -> Self {
        let tokens = lexer::lex(&source);
        let (nodes, diagnostics) = parser::parse(&source, &tokens);
        Self {
            source,
            tokens,
            nodes,
            diagnostics,
        }
    }

    pub fn source(&self) -> &str {
        &self.source
    }

    /// Tokens partition the entire source into contiguous, nonempty spans.
    pub fn tokens(&self) -> &[Token] {
        &self.tokens
    }

    /// Top-level nodes partition the source. Children describe subregions of a node.
    pub fn nodes(&self) -> &[Node] {
        &self.nodes
    }

    pub fn diagnostics(&self) -> &[Diagnostic] {
        &self.diagnostics
    }
}
