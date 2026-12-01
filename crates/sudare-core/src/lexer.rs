use crate::{SourceRange, Token, TokenKind};

pub(crate) fn lex(source: &str) -> Vec<Token> {
    let mut tokens = Vec::new();
    let mut start = 0;
    while start < source.len() {
        let (kind, len) = next_token(&source[start..]);
        let end = start + len;
        tokens.push(Token {
            kind,
            span: SourceRange::new(start, end),
        });
        start = end;
    }
    tokens
}

fn next_token(input: &str) -> (TokenKind, usize) {
    use TokenKind::*;

    let bytes = input.as_bytes();
    match bytes[0] {
        b' ' | b'\t' | 0x0c => (Space, run(bytes, |b| matches!(b, b' ' | b'\t' | 0x0c))),
        b'\r' if bytes.get(1) == Some(&b'\n') => (Newline, 2),
        b'\r' | b'\n' => (Newline, 1),
        b'%' => (Comment, line_len(input)),
        b'\\' => control(input),
        b'{' => (OpenBrace, 1),
        b'}' => (CloseBrace, 1),
        b'[' => (OpenBracket, 1),
        b']' => (CloseBracket, 1),
        b'$' => (Dollar, 1),
        b'*' => (Star, 1),
        b'^' if bytes.get(1) == Some(&b'^') => (OpaqueTail, input.len()),
        b'#' => (Parameter, 1 + usize::from(bytes.get(1).is_some_and(u8::is_ascii_digit))),
        _ => (
            Text,
            run(bytes, |b| {
                !matches!(
                    b,
                    b' ' | b'\t'
                        | 0x0c
                        | b'\r'
                        | b'\n'
                        | b'%'
                        | b'\\'
                        | b'{'
                        | b'}'
                        | b'['
                        | b']'
                        | b'$'
                        | b'*'
                        | b'^'
                        | b'#'
                )
            })
            .max(1),
        ),
    }
}

fn control(input: &str) -> (TokenKind, usize) {
    use TokenKind::*;

    let rest = &input[1..];
    let letters = run(rest.as_bytes(), |b| b.is_ascii_alphabetic());
    if letters == 0 {
        let len = if rest.starts_with("\r\n") {
            2
        } else {
            rest.chars().next().map_or(0, char::len_utf8)
        };
        return (ControlSymbol, 1 + len);
    }

    match &rest[..letters] {
        "verb" => verbatim(&rest[letters..], 1 + letters),
        "begin" => {
            raw_environment(&rest[letters..], 1 + letters).unwrap_or((ControlWord, 1 + letters))
        }
        "catcode" | "makeatletter" | "makeatother" | "ExplSyntaxOn" | "ExplSyntaxOff"
        | "endlinechar" | "escapechar" | "obeylines" | "obeyspaces" | "scantokens" | "csname"
        | "shortverb" | "MakeShortVerb" | "DeleteShortVerb" | "lstinline" | "mintinline"
        | "Verb" | "SaveVerb" | "input" | "include" | "usepackage" | "documentclass" | "def"
        | "gdef" | "edef" | "xdef" | "let" | "futurelet" | "begingroup" | "endgroup" | "bgroup"
        | "egroup" | "global" | "expandafter" | "endinput" => (OpaqueTail, input.len()),
        _ => (ControlWord, 1 + letters),
    }
}

fn verbatim(input: &str, prefix: usize) -> (TokenKind, usize) {
    let rest = input.strip_prefix('*').unwrap_or(input);
    if let Some(delimiter) = rest.chars().next().filter(|ch| !ch.is_whitespace()) {
        let width = delimiter.len_utf8();
        let body = &rest[width..];
        if let Some(end) = body.find([delimiter, '\r', '\n']) {
            if body[end..].starts_with(delimiter) {
                return (
                    TokenKind::Verbatim,
                    prefix + input.len() - rest.len() + width + end + width,
                );
            }
            return (
                TokenKind::UnclosedVerbatim,
                prefix + input.len() - body.len() + end,
            );
        }
        return (TokenKind::UnclosedVerbatim, prefix + input.len());
    }
    (TokenKind::UnclosedVerbatim, prefix + line_len(input))
}

fn raw_environment(input: &str, prefix: usize) -> Option<(TokenKind, usize)> {
    let rest = input.trim_start_matches([' ', '\t', '\r', '\n']);
    let body = rest
        .strip_prefix("{verbatim}")
        .map(|body| (body, "\\end{verbatim}"))
        .or_else(|| {
            rest.strip_prefix("{verbatim*}")
                .map(|body| (body, "\\end{verbatim*}"))
        });
    let (body, end_marker) = body?;
    match body.find(end_marker) {
        Some(end) => Some((
            TokenKind::RawEnvironment,
            prefix + input.len() - body.len() + end + end_marker.len(),
        )),
        None => Some((TokenKind::OpaqueTail, prefix + input.len())),
    }
}

fn run(bytes: &[u8], keep: impl Fn(u8) -> bool) -> usize {
    bytes.iter().take_while(|&&byte| keep(byte)).count()
}

fn line_len(input: &str) -> usize {
    input.find(['\r', '\n']).unwrap_or(input.len())
}
