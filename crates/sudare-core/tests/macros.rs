use proptest::prelude::*;
use sudare_core::{DiagnosticKind, MacroExpansion, NodeKind, OpaqueReason, Snapshot};

fn spelling(source: &str, expansion: &MacroExpansion) -> String {
    expansion
        .tokens
        .iter()
        .map(|token| token.origin.slice(source).unwrap())
        .collect()
}

#[test]
fn fixtures_keep_definitions_scopes_and_source_origins() {
    let source = include_str!("fixtures/macros.tex");
    let snapshot = Snapshot::parse(source.into());
    let expansions = snapshot.expansions();
    assert_eq!(expansions.len(), 2);
    assert_eq!(snapshot.source(), source);
    assert!(snapshot.diagnostics().is_empty());
    let formulae: Vec<_> = snapshot
        .nodes()
        .iter()
        .filter(|node| node.math_spans().is_some())
        .collect();
    assert_eq!(formulae.len(), 3);
    assert!(!formulae[0].math_has_supported_syntax());
    assert!(formulae[1].math_has_supported_syntax());
    assert!(!formulae[2].math_has_supported_syntax());
    assert_eq!(expansions[0].invocation.slice(source), Some(r"\sq{猫}"));
    assert_eq!(spelling(source, &expansions[0]), "猫^2");
    assert_eq!(expansions[1].invocation.slice(source), Some(r"\local{z}"));
    assert_eq!(spelling(source, &expansions[1]), "z^2");

    let token = expansions[1].tokens[0];
    assert_eq!(token.origin.slice(source), Some("z"));
    assert_eq!(token.argument.unwrap().slice(source), Some("z"));
    assert_eq!(token.definition.unwrap().slice(source), Some("#1"));
    assert_eq!(expansions[1].hit_span(0), Some(token.origin));
    assert_eq!(expansions[1].hit_span(1), Some(expansions[1].invocation));
    assert_eq!(expansions[1].hit_span(9), None);
}

#[test]
fn nested_calls_use_the_scope_at_the_call_and_accept_finite_self_nesting() {
    let source = r"\newcommand{\wrap}[1]{\id{#1}}\wrap{p}\newcommand{\id}[1]{#1}\wrap{\id{q}}";
    let snapshot = Snapshot::parse(source.into());
    assert_eq!(snapshot.diagnostics().len(), 1);
    let diagnostic = &snapshot.diagnostics()[0];
    assert_eq!(diagnostic.kind, DiagnosticKind::InvalidMacroExpansion);
    assert_eq!(diagnostic.span.slice(source), Some(r"\wrap{p}"));
    assert_eq!(snapshot.expansions().len(), 1);
    assert_eq!(spelling(source, &snapshot.expansions()[0]), "q");
}

#[test]
fn malformed_definitions_and_calls_preserve_the_original_ranges() {
    for (source, diagnostic) in [
        (r"\newcommand{\bad}[1]{#2}", DiagnosticKind::InvalidMacroDefinition),
        (r"\newcommand{\bad}[1][q]{#1}", DiagnosticKind::InvalidMacroDefinition),
        (r"\newcommand{\bad}[1]{#1", DiagnosticKind::InvalidMacroDefinition),
        (r"\newcommand{\bad}[1]{#1}\bad", DiagnosticKind::MissingArgument),
        (
            r"\newcommand{\bad}[1]{#1}\bad{\unknown{q}}",
            DiagnosticKind::InvalidMacroExpansion,
        ),
        (
            r"\newcommand{\bad}{\bad}\bad",
            DiagnosticKind::MacroCycle,
        ),
        (
            r"\newcommand{\leftside}{\rightside}\newcommand{\rightside}{\leftside}\leftside",
            DiagnosticKind::MacroCycle,
        ),
    ] {
        let snapshot = Snapshot::parse(source.into());
        assert_eq!(snapshot.source(), source);
        assert!(snapshot.expansions().is_empty(), "{source}");
        let opaque = snapshot.nodes().last().unwrap();
        assert_eq!(opaque.kind, NodeKind::Opaque(OpaqueReason::MacroExpansion), "{source}");
        assert_eq!(snapshot.diagnostics()[0].kind, diagnostic, "{source}");
        assert_eq!(snapshot.diagnostics()[0].span, opaque.span, "{source}");
    }
}

#[test]
fn failures_are_bounded_and_recover_after_the_invocation() {
    let names: Vec<_> = ('a'..='z').map(|ch| format!("\\layer{ch}"))
        .chain(('a'..='z').map(|ch| format!("\\layerz{ch}")))
        .collect();
    let mut source = String::new();
    for pair in names.windows(2) {
        source.push_str(&format!("\\newcommand{{{}}}{{{}}}", pair[0], pair[1]));
    }
    source.push_str(&format!("\\newcommand{{{}}}{{x}}", names.last().unwrap()));
    source.push_str(&names[0]);
    source.push_str(r"\newcommand{\wide}{");
    source.push_str(&"x ".repeat(5_000));
    source.push_str(r"}\wide \newcommand{\ok}{y}\ok");
    let snapshot = Snapshot::parse(source.clone());
    let problems: Vec<_> = snapshot.diagnostics().iter().map(|problem| {
        (problem.kind, problem.span.slice(&source).unwrap())
    }).collect();
    assert_eq!(problems, [
        (DiagnosticKind::MacroDepthLimit, names[0].as_str()),
        (DiagnosticKind::MacroTokenLimit, r"\wide"),
    ]);
    assert_eq!(snapshot.expansions().len(), 1);
    assert_eq!(spelling(&source, &snapshot.expansions()[0]), "y");
}

proptest! {
    #[test]
    fn repeated_arguments_preserve_utf8_origins_and_fall_back_to_the_call(
        argument in "[a-z猫🦊]{1,20}"
    ) {
        let source = format!(r"\newcommand{{\double}}[1]{{#1+#1}}\double{{{argument}}}");
        let snapshot = Snapshot::parse(source.clone());
        let expansion = &snapshot.expansions()[0];
        prop_assert_eq!(spelling(&source, expansion), format!("{argument}+{argument}"));
        prop_assert_eq!(snapshot.source(), &source);
        for (index, token) in expansion.tokens.iter().enumerate() {
            prop_assert_eq!(expansion.hit_span(index), Some(expansion.invocation));
            if let Some(span) = token.argument {
                prop_assert_eq!(span.slice(&source), Some(argument.as_str()));
                prop_assert!(span.start <= token.origin.start && token.origin.end <= span.end);
            }
        }
    }
}
