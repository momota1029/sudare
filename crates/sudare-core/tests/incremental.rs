use sudare_core::{DiagnosticKind, EditBuffer, NodeKind, Snapshot, SourceEdit, SourceRange};

const PARAGRAPH: &str = "日本語 e\u{301} と数式 $x^2+y_1$ と \\textbf{本文} Z.\r\n\r\n";

fn edit(start: usize, end: usize, replacement: &str) -> SourceEdit {
    SourceEdit {
        range: SourceRange::new(start, end),
        replacement: replacement.to_owned(),
    }
}

fn replace(snapshot: &mut Snapshot, needle: &str, replacement: &str) {
    let at = snapshot.source().find(needle).unwrap();
    snapshot.apply_edit(&edit(at, at + needle.len(), replacement)).unwrap();
    assert_full(snapshot);
}

fn assert_full(snapshot: &Snapshot) {
    assert_parses_as(snapshot, snapshot.source());
}

fn assert_parses_as(snapshot: &Snapshot, expected: &str) {
    assert_eq!(snapshot.source(), expected);
    let full = Snapshot::parse(expected.to_owned());
    assert_eq!(snapshot.tokens(), full.tokens(), "tokens");
    assert_eq!(snapshot.nodes(), full.nodes(), "nodes");
    assert_eq!(snapshot.diagnostics(), full.diagnostics(), "diagnostics");
    assert_eq!(snapshot.expansions(), full.expansions(), "expansions and origins");
}

#[test]
fn local_edit_reuses_distant_nodes_and_preserves_macro_origins() {
    let before = "\\newcommand{\\twice}[1]{#1+#1}\n";
    let middle = PARAGRAPH.repeat(120);
    let after = "\\newcommand{\\id}[1]{#1}\n$\\twice{日本}+\\id{z}$";
    let mut snapshot = Snapshot::parse(format!("{before}{middle}{after}"));
    let prefix = snapshot.nodes().iter().find(|node| matches!(node.kind, NodeKind::Math(_))).unwrap();
    let prefix_children = prefix.children.as_ptr();
    let suffix_children = snapshot.nodes().last().unwrap().children.as_ptr();
    let byte = before.len() + PARAGRAPH.len() * 60 + PARAGRAPH.find('Z').unwrap();
    snapshot.apply_edit(&edit(byte, byte + 1, "長い🦀")).unwrap();
    assert_full(&snapshot);
    let prefix = snapshot.nodes().iter().find(|node| matches!(node.kind, NodeKind::Math(_))).unwrap();
    assert_eq!(prefix.children.as_ptr(), prefix_children);
    assert_eq!(snapshot.nodes().last().unwrap().children.as_ptr(), suffix_children);

    // Restart in the shifted suffix and use definitions on both sides of the first edit.
    replace(&mut snapshot, "\\id{z}", "\\id{界}");
}

#[test]
fn boundaries_and_recovery_match_full_parse() {
    let padding = PARAGRAPH.repeat(30);
    let spaces = " \r\n".repeat(180);
    let cases = [
        ("\\foo% comment\r\n", "[x]", "{x}"),
        ("\\textbf% comment\r\n", "x", "{x}"),
        ("plain {", "x}", "x"),
        ("$x", "$", ""),
        ("$x$", "$", " "),
        ("\\foo", " ", "bar"),
        ("# ", "x", "2"),
        ("one\r", "x", "\n"),
        ("\\\r", "x", "\n"),
        ("\\begin", " {verbatim}\n%$\n\\end{verbatim}", "{other}\n$z$\n\\end{other}"),
        ("\\verb|x", "|", "!"),
        ("\\newcommand{\\m}[1]{", "#1}", "#2}"),
        ("\\unknown[{x}", "]", ""),
        ("\\section* [{x}]", "{title}", "{題}"),
        ("^", "x", "^"),
    ];
    for (lead, old, new) in cases {
        let mut snapshot = Snapshot::parse(format!("{padding}{lead}{old}{padding}"));
        let start = padding.len() + lead.len();
        snapshot.apply_edit(&edit(start, start + old.len(), new)).unwrap();
        assert_parses_as(&snapshot, &format!("{padding}{lead}{new}{padding}"));
        snapshot.apply_edit(&edit(start, start + new.len(), old)).unwrap();
        assert_parses_as(&snapshot, &format!("{padding}{lead}{old}{padding}"));
    }

    let lead = format!("{padding}\\unknown{spaces}");
    let mut snapshot = Snapshot::parse(format!("{lead}word{padding}"));
    snapshot.apply_edit(&edit(lead.len(), lead.len() + 4, "[option]{body}")).unwrap();
    assert_parses_as(&snapshot, &format!("{lead}[option]{{body}}{padding}"));

    let mut snapshot = Snapshot::parse(format!("}}{padding}\\begin{spaces}{{other}}\r\n{padding}"));
    replace(&mut snapshot, "{other}", "{verbatim}");
    assert_eq!(snapshot.diagnostics()[0].kind, DiagnosticKind::UnsafeSyntax);
    replace(&mut snapshot, "{verbatim}", "{other}");
    assert_ne!(snapshot.diagnostics()[0].kind, DiagnosticKind::UnsafeSyntax);
}

#[test]
fn definitions_and_budget_changes_reach_the_end_of_the_document() {
    let argument = "x ".repeat(80);
    let call = format!("$\\dup{{{argument}}}$\n");
    // Changing the first call's argument spends enough budget to affect
    // the outcome of a distant call, even though the definition is unchanged.
    let mut snapshot = Snapshot::parse(format!("\\newcommand{{\\dup}}[1]{{#1#1}}\n{}", call.repeat(350)));
    let initial_successes = snapshot.expansions().len();
    assert!(initial_successes < 350);
    let at = snapshot.source().find(&argument).unwrap() + argument.len();
    snapshot.apply_edit(&edit(at, at, &"more ".repeat(100))).unwrap();
    assert_full(&snapshot);
    assert!(snapshot.expansions().len() < initial_successes);
    replace(&mut snapshot, "#1#1", "#1");
    assert_eq!(snapshot.expansions().len(), 350);
    replace(&mut snapshot, "#1}", "#1#1}");
    assert!(snapshot.expansions().len() < 350);
}

#[test]
fn history_and_host_replacement_preserve_full_parse_equivalence() {
    let mut host = PARAGRAPH.repeat(35);
    let mut buffer = EditBuffer::new(host.clone());
    let at = PARAGRAPH.len() * 18;
    let replacement = edit(at, at + "日本語".len(), "更新🙂");
    let forward = buffer.apply(replacement.clone()).unwrap().unwrap();
    assert_eq!(forward, replacement);
    forward.apply_to(&mut host).unwrap();
    assert_parses_as(buffer.snapshot(), &host);
    buffer.undo().unwrap().apply_to(&mut host).unwrap();
    assert_parses_as(buffer.snapshot(), &host);
    buffer.redo().unwrap().apply_to(&mut host).unwrap();
    assert_parses_as(buffer.snapshot(), &host);
    let revised = format!("\\subsection{{章}}\r\n{host}");
    buffer.replace_document(revised.clone());
    assert_parses_as(buffer.snapshot(), &revised);
    assert!(buffer.undo().is_none());
    assert!(buffer.redo().is_none());
}

struct Random(u64);

impl Random {
    fn below(&mut self, bound: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % bound as u64) as usize
    }
}

#[test]
fn randomized_utf8_edit_sequences_match_full_parse() {
    const FRAGMENTS: &[&str] = &[
        "", "\r", "\n", "\r\n", "日本語", "e\u{301}", "🦀", " ", "abc", "#", "#1", "^", "^^",
        "$", "$$", "\\(", "\\)", "\\", "%x", "[", "]", "{", "}", "*", "\\q", "\\begin",
        "\\end{verbatim}", "\\unknown", "\\section*", "\\verb|β|", "\\renewcommand{\\m}[1]{#1}",
        "\\newcommand{\\n}{x}", "\\m{z}", PARAGRAPH,
    ];
    for seed in 1..=96 {
        let mut rng = Random(seed);
        let mut host = format!("\\newcommand{{\\m}}[1]{{#1}}{}\n$\\m{{u}}$", PARAGRAPH.repeat(24));
        let mut snapshot = Snapshot::parse(host.clone());
        for step in 0..96 {
            let boundaries: Vec<_> = host.char_indices().map(|(byte, _)| byte)
                .chain(std::iter::once(host.len())).collect();
            let start = rng.below(boundaries.len());
            let width = if step % 29 == 0 {
                rng.below(boundaries.len() - start)
            } else {
                rng.below((boundaries.len() - start).min(8))
            };
            let change = edit(boundaries[start], boundaries[start + width], FRAGMENTS[rng.below(FRAGMENTS.len())]);
            let changed = change.range.slice(&host) != Some(change.replacement.as_str());
            let previous_revision = snapshot.revision();
            change.apply_to(&mut host).unwrap();
            snapshot.apply_edit(&change).unwrap();

            let full = Snapshot::parse(host.clone());
            let context = (seed, step, &change);
            assert_eq!(snapshot.source(), host, "{context:?}");
            assert_eq!(snapshot.revision() > previous_revision, changed, "{context:?}");
            assert!(snapshot.tokens() == full.tokens(), "tokens: {context:?}");
            assert!(snapshot.nodes() == full.nodes(), "nodes: {context:?}");
            assert!(snapshot.diagnostics() == full.diagnostics(), "diagnostics: {context:?}");
            assert!(snapshot.expansions() == full.expansions(), "expansions: {context:?}");
        }
    }
}
