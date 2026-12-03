type Result<T> = std::result::Result<T, String>;
macro_rules! bail { ($($arg:tt)*) => { return Err(format!($($arg)*)) }; }

/// A parsed fragment of a prompt template.
///
/// Templates support a deliberately small subset of Jinja: bare variable
/// substitution, emptiness conditionals, and composition via
/// includes. Loops, filters, operators, and attribute access are rejected so
/// the generator stays a simple variables-and-includes mapping rather than a
/// control-flow transpiler.
#[derive(Debug, Clone, PartialEq)]
pub enum Segment {
    /// Literal text, emitted verbatim.
    Text(String),
    /// `{{ name }}` — a `String` substitution.
    Var(String),
    /// `{% include "rel/path.jinja" %}` — resolved within the catalog.
    Include(String),
    /// `{% if cond %}then{% else %}els{% endif %}` — `cond` is a `String`,
    /// truthy when non-empty.
    If {
        cond: String,
        then: Vec<Segment>,
        els: Vec<Segment>,
    },
}

/// Parse a template's source into segments, validating the supported subset.
pub fn parse(src: &str) -> Result<Vec<Segment>> {
    let tokens = tokenize(src)?;
    let mut pos = 0;
    let segments = build_segments(&tokens, &mut pos, false, 0)?;
    Ok(segments)
}

#[derive(Debug, PartialEq)]
enum Token {
    Text(String),
    Var(String),
    Include(String),
    If(String),
    Else,
    Endif,
}

fn is_ident(s: &str) -> bool {
    let mut chars = s.chars();
    match chars.next() {
        Some(c) if c.is_ascii_alphabetic() || c == '_' => {}
        _ => return false,
    }
    chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

enum Delimiter {
    Variable,
    Tag,
    Comment,
}

impl Delimiter {
    fn bounds(&self) -> (&'static str, &'static str) {
        match self {
            Self::Variable => ("{{", "}}"),
            Self::Tag => ("{%", "%}"),
            Self::Comment => ("{#", "#}"),
        }
    }
}

fn tokenize(src: &str) -> Result<Vec<Token>> {
    let mut tokens = Vec::new();
    let mut cursor = 0;
    while let Some((offset, delimiter)) = next_delimiter(&src[cursor..]) {
        let (open, close) = delimiter.bounds();
        let start = cursor + offset;
        push_text(&mut tokens, &src[cursor..start]);
        let rest = &src[start + open.len()..];
        let end = rest
            .find(close)
            .ok_or_else(|| format!("byte {start}: unclosed `{open}` tag"))?;
        let inner = rest[..end].trim();
        match delimiter {
            Delimiter::Variable => tokens.push(parse_variable(inner, start)?),
            Delimiter::Tag => {
                parse_tag(inner, &mut tokens).map_err(|error| format!("byte {start}: {error}"))?
            }
            Delimiter::Comment => {}
        }
        cursor = start + open.len() + end + close.len();
    }
    push_text(&mut tokens, &src[cursor..]);
    Ok(tokens)
}

fn next_delimiter(tail: &str) -> Option<(usize, Delimiter)> {
    let bytes = tail.as_bytes();
    bytes
        .windows(2)
        .enumerate()
        .find_map(|(offset, pair)| match pair {
            b"{{" => Some((offset, Delimiter::Variable)),
            b"{%" => Some((offset, Delimiter::Tag)),
            b"{#" => Some((offset, Delimiter::Comment)),
            _ => None,
        })
}

fn push_text(tokens: &mut Vec<Token>, text: &str) {
    if !text.is_empty() {
        tokens.push(Token::Text(text.to_string()));
    }
}

fn parse_variable(inner: &str, position: usize) -> Result<Token> {
    if !is_ident(inner) {
        bail!(
            "byte {position}: unsupported expression `{{{{ {inner} }}}}` — only bare variables are allowed (no filters, attributes, or operators)"
        );
    }
    Ok(Token::Var(inner.to_string()))
}

fn parse_tag(inner: &str, tokens: &mut Vec<Token>) -> Result<()> {
    let mut parts = inner.splitn(2, char::is_whitespace);
    let keyword = parts.next().unwrap_or("");
    let arg = parts.next().map(str::trim).unwrap_or("");

    match keyword {
        "if" => {
            if !is_ident(arg) {
                bail!(
                    "unsupported condition `{{% if {arg} %}}` — only `{{% if <variable> %}}` is supported (no operators or filters)"
                );
            }
            tokens.push(Token::If(arg.to_string()));
        }
        "else" => {
            if !arg.is_empty() {
                bail!("`{{% else %}}` takes no arguments");
            }
            tokens.push(Token::Else);
        }
        "endif" => {
            if !arg.is_empty() {
                bail!("`{{% endif %}}` takes no arguments");
            }
            tokens.push(Token::Endif);
        }
        "include" => tokens.push(Token::Include(parse_string_literal(arg)?)),
        other => bail!(
            "unsupported tag `{{% {other} ... %}}` — only if/else/endif/include are allowed (no loops, set, macros, or filters)"
        ),
    }

    Ok(())
}

fn parse_string_literal(arg: &str) -> Result<String> {
    let arg = arg.trim();
    let inner = ['"', '\''].into_iter().find_map(|quote| {
        let inner = arg.strip_prefix(quote)?.strip_suffix(quote)?;
        (!inner.contains(quote)).then_some(inner)
    });
    match inner {
        Some(inner) => Ok(inner.to_string()),
        None => bail!("include target must be a quoted path, got `{arg}`"),
    }
}

fn build_segments(
    tokens: &[Token],
    pos: &mut usize,
    in_block: bool,
    depth: usize,
) -> Result<Vec<Segment>> {
    if depth > 64 {
        bail!("conditional nesting exceeds 64");
    }
    let mut segments = Vec::new();

    while *pos < tokens.len() {
        match &tokens[*pos] {
            Token::Text(t) => {
                segments.push(Segment::Text(t.clone()));
                *pos += 1;
            }
            Token::Var(v) => {
                segments.push(Segment::Var(v.clone()));
                *pos += 1;
            }
            Token::Include(p) => {
                segments.push(Segment::Include(p.clone()));
                *pos += 1;
            }
            Token::If(cond) => {
                let cond = cond.clone();
                *pos += 1;
                let then = build_segments(tokens, pos, true, depth + 1)?;
                let mut els = Vec::new();
                match tokens.get(*pos) {
                    Some(Token::Else) => {
                        *pos += 1;
                        els = build_segments(tokens, pos, true, depth + 1)?;
                        expect_endif(tokens, pos)?;
                    }
                    Some(Token::Endif) => *pos += 1,
                    _ => bail!("missing `{{% endif %}}`"),
                }
                segments.push(Segment::If { cond, then, els });
            }
            Token::Else | Token::Endif => {
                if in_block {
                    return Ok(segments);
                }
                bail!("`{{% else %}}`/`{{% endif %}}` without a matching `{{% if %}}`");
            }
        }
    }

    if in_block {
        bail!("missing `{{% endif %}}`");
    }
    Ok(segments)
}

fn expect_endif(tokens: &[Token], pos: &mut usize) -> Result<()> {
    match tokens.get(*pos) {
        Some(Token::Endif) => {
            *pos += 1;
            Ok(())
        }
        _ => bail!("missing `{{% endif %}}`"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_text() {
        assert_eq!(
            parse("hello world").unwrap(),
            vec![Segment::Text("hello world".into())]
        );
    }

    #[test]
    fn variable_substitution() {
        assert_eq!(
            parse("Hi {{ name }}!").unwrap(),
            vec![
                Segment::Text("Hi ".into()),
                Segment::Var("name".into()),
                Segment::Text("!".into()),
            ]
        );
    }

    #[test]
    fn include_tag() {
        assert_eq!(
            parse("{% include \"system/behavioral.jinja\" %}").unwrap(),
            vec![Segment::Include("system/behavioral.jinja".into())]
        );
    }

    fn conditional(name: &str, then: Vec<Segment>, els: Vec<Segment>) -> Segment {
        Segment::If {
            cond: name.into(),
            then,
            els,
        }
    }

    #[test]
    fn if_else_block() {
        let segs = parse("a{% if x %}b{% else %}c{% endif %}d").unwrap();
        assert_eq!(
            segs,
            vec![
                Segment::Text("a".into()),
                conditional(
                    "x",
                    vec![Segment::Text("b".into())],
                    vec![Segment::Text("c".into())]
                ),
                Segment::Text("d".into()),
            ]
        );
    }

    #[test]
    fn nested_if() {
        let segs = parse("{% if a %}{% if b %}x{% endif %}{% endif %}").unwrap();
        assert_eq!(
            segs,
            vec![conditional(
                "a",
                vec![conditional("b", vec![Segment::Text("x".into())], vec![])],
                vec![]
            )]
        );
    }

    #[test]
    fn comments_are_dropped() {
        assert_eq!(
            parse("a{# note #}b").unwrap(),
            vec![Segment::Text("a".into()), Segment::Text("b".into())]
        );
    }

    #[test]
    fn rejects_filters() {
        assert!(parse("{{ name | upper }}").is_err());
    }

    #[test]
    fn rejects_attribute_access() {
        assert!(parse("{{ intent.content }}").is_err());
    }

    #[test]
    fn rejects_for_loop() {
        assert!(parse("{% for x in xs %}{{ x }}{% endfor %}").is_err());
    }

    #[test]
    fn rejects_set() {
        assert!(parse("{% set x = 1 %}").is_err());
    }

    #[test]
    fn rejects_unbalanced_if() {
        assert!(parse("{% if x %}no end").is_err());
        assert!(parse("dangling{% endif %}").is_err());
    }

    #[test]
    fn rejects_unclosed_delimiter() {
        assert_eq!(
            parse("é {x {{ name ").unwrap_err(),
            "byte 6: unclosed `{{` tag"
        );
    }
}
