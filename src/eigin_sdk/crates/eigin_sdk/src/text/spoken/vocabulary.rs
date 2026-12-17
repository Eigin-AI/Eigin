use super::{SpokenTextLocale, danish, english};

pub(super) type Pair = (&'static str, &'static str);
type Vocabulary<T> = &'static [(&'static str, T)];
pub(super) struct Words {
    pub(super) units: Vocabulary<Pair>,
    pub(super) rates: Vocabulary<&'static str>,
    pub(super) abbreviations: Vocabulary<&'static str>,
    pub(super) currency: Vocabulary<Pair>,
    pub(super) symbols: Vocabulary<(&'static str, &'static str, &'static str, &'static str)>,
    pub(super) months: &'static [&'static str],
    pub(super) digits: &'static [&'static str],
    pub(super) range: &'static str,
    pub(super) point: &'static str,
    pub(super) dot: &'static str,
    pub(super) approximately: &'static str,
    pub(super) percent: &'static str,
    pub(super) degree: Pair,
    pub(super) number: &'static str,
    pub(super) at: &'static str,
    pub(super) and: &'static str,
    pub(super) scales: Vocabulary<&'static str>,
}

pub(super) fn lookup<T: Copy>(words: Vocabulary<T>, key: &str) -> Option<T> {
    words.iter().find(|(k, _)| *k == key).map(|p| p.1)
}

impl SpokenTextLocale {
    pub(super) fn words(self) -> &'static Words {
        match self {
            Self::UsEnglish => &english::WORDS,
            Self::Danish => &danish::WORDS,
        }
    }
}
