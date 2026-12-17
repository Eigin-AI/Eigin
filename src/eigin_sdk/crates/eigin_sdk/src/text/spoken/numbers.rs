use super::{
    SpokenTextLocale,
    vocabulary::{Pair, lookup},
};
use regex::Captures;

fn form(value: &str, (one, many): Pair) -> &'static str {
    let (whole, fraction) = value.split_once('.').unwrap_or((value, ""));
    if whole.trim_start_matches('0') == "1" && fraction.trim_matches('0').is_empty() {
        one
    } else {
        many
    }
}

impl SpokenTextLocale {
    pub(super) fn cardinal(self, digits: &str) -> String {
        let Ok(n) = digits.parse::<u64>() else {
            return digits.to_owned();
        };
        match self {
            Self::UsEnglish => n2words::en_us::to_cardinal(n),
            Self::Danish if n == 100 => return "hundrede".to_owned(),
            Self::Danish => n2words::da_dk::to_cardinal(n),
        }
        .unwrap_or_else(|_| digits.to_owned())
    }

    pub(super) fn quantities(self, input: &str) -> String {
        let w = self.words();
        let text =
            pattern!(r"(?i)\b(v?)([0-9]+(?:\.[0-9]+){2,})\b").replace_all(input, |c: &Captures| {
                let components = c[2]
                    .split('.')
                    .map(|n| self.cardinal(n))
                    .collect::<Vec<_>>()
                    .join(&format!(" {} ", w.point));
                if c[1].is_empty() {
                    components
                } else {
                    format!("{} {components}", &c[1])
                }
            });
        let text = pattern!(r"\b[0-9]{1,3}(?:,[0-9]{3})+(?:\b|[a-zA-Z])")
            .replace_all(&text, |c: &Captures| c[0].replace(',', ""));
        let text = pattern!(r"(?:([$£€])[ \t]*)?\b([0-9]+(?:\.[0-9]+)?)[ \t]*([KMBT])\b")
            .replace_all(&text, |c: &Captures| {
                let scale = lookup(w.scales, &c[3]).unwrap_or(&c[3]);
                let mut value = format!("{} {scale}", &c[2]);
                if let Some((_, plural, _, _)) = c
                    .get(1)
                    .and_then(|symbol| lookup(w.symbols, symbol.as_str()))
                {
                    value.push(' ');
                    value.push_str(plural);
                }
                value
            });
        let text = pattern!(r"([$£€]?[0-9]+)-([$£€]?[0-9]+)")
            .replace_all(&text, format!("$1 {} $2", w.range));
        let text = pattern!(r"([$£€])[ \t]*([0-9]+)(?:\.([0-9]+))?")
            .replace_all(&text, |c: &Captures| self.price(c));
        let text = pattern!(r"\b([0-9]+(?:\.[0-9]+)?)[ \t]*%")
            .replace_all(&text, format!("$1 {}", w.percent));
        let text =
            pattern!(r"\b([0-9]+(?:\.[0-9]+)?)[ \t]*((?i-u:kr)\b\.?|(?i-u:DKK|EUR|USD|GBP)\b)")
                .replace_all(&text, |c: &Captures| {
                    let code = c[2].trim_end_matches('.').to_ascii_lowercase();
                    let unit = lookup(w.currency, &code).expect("supported currency");
                    format!("{} {}", &c[1], form(&c[1], unit))
                });
        pattern!(r"\b([01]?[0-9]|2[0-3]):([0-5][0-9])\b")
            .replace_all(&text, |c: &Captures| self.clock(&c[1], &c[2]))
            .into_owned()
    }

    fn clock(self, h: &str, m: &str) -> String {
        let hour = self.cardinal(h);
        match (self, m) {
            (Self::UsEnglish, "00") => format!("{hour} o'clock"),
            (Self::Danish, "00") => hour,
            (Self::UsEnglish, _) if m.starts_with('0') => format!("{hour} oh {}", self.cardinal(m)),
            _ => format!("{hour} {}", self.cardinal(m)),
        }
    }

    fn price(self, c: &Captures) -> String {
        let w = self.words();
        let (one, many, minor, plural) =
            lookup(w.symbols, &c[1]).expect("supported currency symbol");
        if let Some(fraction) = c.get(3).filter(|m| m.len() > 2) {
            let value = format!("{}.{}", &c[2], fraction.as_str());
            return format!("{value} {}", form(&value, (one, many)));
        }
        let mut amount = format!("{} {}", self.cardinal(&c[2]), form(&c[2], (one, many)));
        if let Some(fraction) = c.get(3) {
            let cents = format!("{:0<2}", fraction.as_str());
            if cents != "00" {
                let value = cents.trim_start_matches('0');
                amount += &format!(
                    " {} {} {}",
                    w.and,
                    self.cardinal(value),
                    form(value, (minor, plural))
                );
            }
        }
        amount
    }

    pub(super) fn measures(self, input: &str) -> String {
        let w = self.words();
        let text = pattern!(r"\b([0-9]+(?:\.[0-9]+)?)[ \t]*(°[CF]?|[a-zA-Z]+\b)").replace_all(
            input,
            |c: &Captures| {
                let unit = if &c[2] == "°" {
                    Some(w.degree)
                } else {
                    lookup(w.units, &c[2])
                };
                unit.map_or_else(
                    || c[0].to_owned(),
                    |pair| format!("{} {}", &c[1], form(&c[1], pair)),
                )
            },
        );
        let text = pattern!(r"\b([0-9]+)\.([0-9]+)").replace_all(&text, |c: &Captures| {
            let digits = c[2]
                .bytes()
                .map(|b| w.digits[(b - b'0') as usize])
                .collect::<Vec<_>>()
                .join(" ");
            format!("{} {} {digits}", self.cardinal(&c[1]), w.point)
        });
        pattern!(r"\b([0-9]{1,2})\.[ \t]*(\p{L}+)\b")
            .replace_all(&text, |c: &Captures| self.date(c))
            .into_owned()
    }

    // A leading day and period otherwise become an ordered-list marker.
    pub(super) fn leading_date(self, line: &str) -> std::borrow::Cow<'_, str> {
        pattern!(r"^([0-9]{1,2})\.[ \t]+[*_`\[]*(\p{L}+)").replace(line, |c: &Captures| {
            if self
                .words()
                .months
                .iter()
                .any(|month| month.eq_ignore_ascii_case(&c[2]))
            {
                c[0].replacen(".", r"\.", 1)
            } else {
                c[0].to_owned()
            }
        })
    }

    fn date(self, c: &Captures) -> String {
        let day = c[1].parse::<u8>().expect("two digits at most");
        if !(1..=31).contains(&day)
            || !self
                .words()
                .months
                .iter()
                .any(|m| m.eq_ignore_ascii_case(&c[2]))
        {
            return c[0].to_owned();
        }
        match self {
            Self::UsEnglish => n2words::en_us::to_ordinal(day),
            Self::Danish => n2words::da_dk::to_ordinal(day),
        }
        .map_or_else(
            |_| c[0].to_owned(),
            |ordinal| format!("{ordinal} {}", &c[2]),
        )
    }
}
