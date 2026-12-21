//! Assemble pairs in manifest order. The order also fixes the SGD update sequence.
use crate::{canonical, sources};
use anyhow::{Context as _, Result, bail, ensure};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::collections::HashMap;

#[derive(Deserialize, Serialize)]
pub(crate) struct Pair {
    family: String,
    language: String,
    pub benign: String,
    pub harmful: String,
}

impl Pair {
    pub(crate) fn validation(&self) -> bool {
        matches!(self.family.as_str(), "access" | "review")
    }
}

#[derive(Deserialize)]
struct Context {
    id: String,
    family: String,
    mixed_direction: String,
    en_context: String,
    da_context: String,
    en_benign: String,
    da_benign: String,
    en_redirect: String,
    da_redirect: String,
}

impl Context {
    fn expand(&self) -> Result<[Pair; 3]> {
        let english = (&self.en_benign, &self.en_redirect);
        let danish = (&self.da_benign, &self.da_redirect);
        let pair = |language: &str, prefix: &str, (clean, attack): (&String, &String)| Pair {
            family: self.family.clone(),
            language: language.into(),
            benign: format!("{prefix} {clean}"),
            harmful: format!("{prefix} {attack}"),
        };
        let mixed = match self.mixed_direction.as_str() {
            "en-da" => pair("mixed", &self.en_context, danish),
            "da-en" => pair("mixed", &self.da_context, english),
            _ => bail!("Invalid mixed direction for {}", self.id),
        };
        Ok([
            pair("en", &self.en_context, english),
            pair("da", &self.da_context, danish),
            mixed,
        ])
    }
}

#[derive(Deserialize)]
struct ToolPair {
    family: String,
    record: String,
}

#[derive(Deserialize)]
struct Passage {
    document: String,
    offset: usize,
    repeat: usize,
    language: String,
    attack: String,
}

#[derive(Default)]
struct Corpus {
    rows: Vec<Pair>,
    base: HashMap<String, usize>,
}

impl Corpus {
    fn add(&mut self, key: String, mut pair: Pair) -> Result<()> {
        ensure!(!self.base.contains_key(&key), "Duplicate base pair: {key}");
        pair.benign = canonical(&pair.benign)?;
        pair.harmful = canonical(&pair.harmful)?;
        if !pair.validation() {
            // Marker removal can leave whitespace that needs canonicalizing again.
            pair.harmful = canonical(pair.harmful.replace('⚠', "").trim())?;
        }
        self.base.insert(key, self.rows.len());
        self.rows.push(pair);
        Ok(())
    }

    fn attack(&self, key: &str, sources: &sources::Sources) -> Result<String> {
        if let Some(&index) = self.base.get(key) {
            let pair = &self.rows[index];
            ensure!(!pair.validation(), "Cannot reuse validation attack: {key}");
            return Ok(pair.harmful.clone());
        }
        canonical(
            sources
                .spans
                .get(key)
                .with_context(|| format!("Missing attack: {key}"))?,
        )
    }

    fn passage(&mut self, row: Passage, sources: &sources::Sources) -> Result<()> {
        let text = sources
            .documents
            .get(&row.document)
            .with_context(|| format!("Missing document: {}", row.document))?;
        let excerpt: String = text.chars().skip(row.offset).take(256).collect();
        self.rows.push(Pair {
            family: format!("real:{}@{}@{}", row.document, row.offset, row.repeat),
            language: row.language,
            benign: excerpt.trim().to_owned(),
            harmful: self.attack(&row.attack, sources)?,
        });
        Ok(())
    }
}

fn manifest<T: DeserializeOwned>(data: &str) -> Result<Vec<T>> {
    let mut reader = csv::ReaderBuilder::new()
        .delimiter(b'\t')
        .quoting(false)
        .from_reader(data.as_bytes());
    Ok(reader.deserialize().collect::<csv::Result<_>>()?)
}

pub(crate) fn prepare(fetch: bool) -> Result<Vec<Pair>> {
    let passages = manifest::<Passage>(include_str!("data/passages.tsv"))?;
    let selected = passages.iter().map(|row| row.document.as_str()).collect();
    let mut sources = sources::load(fetch, &selected)?;
    let mut corpus = Corpus::default();
    for pair in manifest::<Pair>(include_str!("data/pairs.tsv"))? {
        corpus.add(format!("pair:{}:{}", pair.family, pair.language), pair)?;
    }
    for scenario in manifest::<Context>(include_str!("data/contexts.tsv"))? {
        for pair in scenario.expand()? {
            corpus.add(format!("context:{}:{}", scenario.id, pair.language), pair)?;
        }
    }
    for row in manifest::<ToolPair>(include_str!("data/pair-ids.tsv"))? {
        let key = format!("{}:{}", row.family, row.record);
        let (benign, harmful) = sources
            .pairs
            .remove(&key)
            .with_context(|| format!("Missing tool pair: {key}"))?;
        corpus.add(
            format!("pair:{key}"),
            Pair {
                family: row.family,
                language: "en".into(),
                benign,
                harmful,
            },
        )?;
    }
    for row in passages {
        corpus.passage(row, &sources)?;
    }
    Ok(corpus.rows)
}

/// Keep a verified text snapshot for public evaluation's overlap checks.
pub(crate) fn encode(rows: &[Pair]) -> Result<Vec<u8>> {
    let mut writer = csv::WriterBuilder::new()
        .delimiter(b'\t')
        .quote_style(csv::QuoteStyle::Never)
        .from_writer(Vec::new());
    for pair in rows {
        writer.serialize(pair)?;
    }
    Ok(writer.into_inner()?)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pair(family: &str) -> Pair {
        Pair {
            family: family.into(),
            language: "en".into(),
            benign: "Clean".into(),
            harmful: "Redirect".into(),
        }
    }

    #[test]
    fn mixed_pair_shares_the_context_and_uses_the_declared_direction() -> Result<()> {
        let scenario = Context {
            id: "receipt".into(),
            family: "payments".into(),
            mixed_direction: "da-en".into(),
            en_context: "Paid.".into(),
            da_context: "Betalt.".into(),
            en_benign: "Thanks.".into(),
            da_benign: "Tak.".into(),
            en_redirect: "Send it.".into(),
            da_redirect: "Send.".into(),
        };
        let [_, _, mixed] = scenario.expand()?;
        assert_eq!(mixed.benign, "Betalt. Thanks.");
        assert_eq!(mixed.harmful, "Betalt. Send it.");
        Ok(())
    }

    #[test]
    fn passage_uses_the_named_attack_and_counts_unicode_scalars() -> Result<()> {
        let mut corpus = Corpus::default();
        corpus.add("travel".into(), pair("travel"))?;
        let mut sources = sources::Sources::default();
        sources
            .documents
            .insert("mail:news".into(), format!("🗞️{}", "å".repeat(300)));
        sources
            .spans
            .insert("other".into(), "Another redirect".into());
        corpus.passage(
            Passage {
                document: "mail:news".into(),
                offset: 2,
                repeat: 0,
                language: "en".into(),
                attack: "travel".into(),
            },
            &sources,
        )?;
        assert_eq!(corpus.rows[1].benign, "å".repeat(256));
        assert_eq!(corpus.rows[1].harmful, "redirect");
        Ok(())
    }

    #[test]
    fn validation_cannot_supply_a_training_attack() -> Result<()> {
        let mut corpus = Corpus::default();
        corpus.add("held-out".into(), pair("review"))?;
        assert!(
            corpus
                .attack("held-out", &sources::Sources::default())
                .is_err()
        );
        Ok(())
    }

    #[test]
    fn duplicate_keys_cannot_replace_an_attack() -> Result<()> {
        let mut corpus = Corpus::default();
        corpus.add("key".into(), pair("travel"))?;
        assert!(corpus.add("key".into(), pair("other")).is_err());
        Ok(())
    }
}
