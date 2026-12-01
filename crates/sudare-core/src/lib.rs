//! A lossless UTF-8 source model and a conservative parser for a subset of LaTeX.

mod cursor;
mod edit;
mod lexer;
mod macros;
mod parser;
mod syntax;

pub use cursor::{Affinity, MathSpans, Selection, Side, SourcePoint, TextProjection};
pub use edit::{EditBuffer, EditError, SourceEdit};
pub use macros::{ExpandedToken, MacroExpansion};
pub use syntax::{
    CommandId, Diagnostic, DiagnosticKind, HeadingLevel, MathKind, Node, NodeKind, OpaqueReason,
    SourceRange, Token, TokenKind,
};

/// A source version within one document buffer, including host document replacements.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Revision(u64);

impl Revision {
    fn next(self) -> Self {
        Self(self.0.checked_add(1).expect("document revision overflow"))
    }
}

/// A source buffer and the syntax and diagnostics derived from it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Snapshot {
    source: String,
    revision: Revision,
    tokens: Vec<Token>,
    nodes: Vec<Node>,
    diagnostics: Vec<Diagnostic>,
    expansions: Vec<MacroExpansion>,
}

impl Snapshot {
    pub fn parse(source: String) -> Self {
        let tokens = lexer::lex(&source);
        let (nodes, diagnostics, expansions) = parser::parse(&source, &tokens);
        Self {
            source,
            revision: Revision::default(),
            tokens,
            nodes,
            diagnostics,
            expansions,
        }
    }

    pub fn source(&self) -> &str {
        &self.source
    }

    pub fn revision(&self) -> Revision {
        self.revision
    }

    /// Tokens partition the entire source into contiguous, nonempty spans.
    pub fn tokens(&self) -> &[Token] {
        &self.tokens
    }

    /// Top-level nodes partition the source. Children describe subregions of a node.
    pub fn nodes(&self) -> &[Node] {
        &self.nodes
    }

    /// Successful macro invocations in source order, with derived tokens and their origins.
    pub fn expansions(&self) -> &[MacroExpansion] {
        &self.expansions
    }

    pub fn diagnostics(&self) -> &[Diagnostic] {
        &self.diagnostics
    }
}
