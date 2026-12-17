use super::{
    SpokenTextLocale, cleanup,
    vocabulary::{Words, lookup},
};
use regex::Captures;

pub(super) fn normalize(input: &str, locale: SpokenTextLocale) -> String {
    let words = locale.words();
    let input = input.replace(['’', '‘', 'ʼ', '＇'], "'");
    let text = domains(&input, words);
    let text = cleanup::operators(&text, locale);
    let text = locale.quantities(&text);
    let text = symbols(&text, words);
    let text = locale.measures(&text);
    let text = codes(&text, words);
    let text = abbreviations(&text, words);
    let text = pattern!(r"\b[0-9]+\b").replace_all(&text, |c: &Captures| locale.cardinal(&c[0]));
    cleanup::punctuation(&text, words.approximately)
}

fn domains(input: &str, w: &Words) -> String {
    let speak = |host: &str| {
        host.split('.')
            .map(|s| {
                if s.eq_ignore_ascii_case("www") {
                    "w w w"
                } else {
                    s
                }
            })
            .collect::<Vec<_>>()
            .join(&format!(" {} ", w.dot))
    };
    let text = pattern!(r"(?i)https?://([^/\s,;)>?#]+)[^\s,;)>]*")
        .replace_all(input, |c: &Captures| speak(c[1].trim_end_matches('.')));
    pattern!(r"(?i)\b(?:[a-z0-9][a-z0-9-]*\.)+(?:com|org|net|io|dev|app|ai|co|dk|uk|de|eu|info|me|tv|se|no|fi|is)\b").replace_all(&text,|c:&Captures|speak(&c[0])).into_owned()
}

fn symbols(input: &str, w: &Words) -> String {
    let text = pattern!(r"#([0-9])")
        .replace_all(input, format!(" {} $1", w.number))
        .replace('@', &format!(" {} ", w.at))
        .replace('&', &format!(" {} ", w.and))
        .replace('#', " hashtag ");
    pattern!(r"[ \t]*/[ \t]*(\p{L}+)\.?")
        .replace_all(&text, |c: &Captures| {
            lookup(w.rates, &c[1].to_lowercase())
                .map_or_else(|| c[0].to_owned(), |rate| format!(" {rate}"))
        })
        .into_owned()
}

fn codes(input: &str, w: &Words) -> String {
    pattern!(r"\b[A-Z0-9-]+\b")
        .replace_all(input, |c: &Captures| {
            let token = &c[0];
            if !token.contains(|ch: char| ch.is_ascii_digit())
                || !token.contains(|ch: char| ch.is_ascii_uppercase())
            {
                return token.to_owned();
            }
            token
                .chars()
                .filter(|ch| *ch != '-')
                .map(|ch| {
                    ch.to_digit(10)
                        .map_or_else(|| ch.to_string(), |d| w.digits[d as usize].to_owned())
                })
                .collect::<Vec<_>>()
                .join(" ")
        })
        .into_owned()
}

fn abbreviations(input: &str, w: &Words) -> String {
    pattern!(r"\b(?:\p{L}+\.){2,}|\b\p{L}+\b\.?")
        .replace_all(input, |c: &Captures| {
            w.abbreviations
                .iter()
                .find(|(key, _)| key.eq_ignore_ascii_case(&c[0]))
                .map_or_else(|| c[0].to_owned(), |entry| entry.1.to_owned())
        })
        .into_owned()
}
