//! Preparation of the host's `{result?, errors?, warnings?}` text envelope.
use crate::{Assessment, Input, Origin, Part, Provenance, screen_part};
pub(crate) mod object;
use object::{Members, members};
use serde_json::value::RawValue;
/// Encoding declared by the owner of the tool.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FieldFormat {
    #[default]
    PlainText,
    Json,
}

/// An ordered field declaration supplied by the executing tool instance.
#[derive(Clone, Debug)]
pub struct Field {
    pub format: FieldFormat,
    pub name: String,
    pub origin: Origin,
    /// Opaque host-supplied references; never extracted from returned text.
    pub sources: Vec<String>,
}

/// Trusted host policy for one completed execution, including any error override.
#[derive(Clone, Debug)]
pub struct Policy {
    pub fields: Vec<Field>,
    pub error_origin: Option<Origin>,
}

/// Original decoded field text, or the untouched full response on fallback.
#[derive(Debug)]
pub struct PreparedPart {
    pub format: FieldFormat,
    pub id: String,
    pub text: String,
    pub provenance: Provenance,
    fallback: bool,
}

impl PreparedPart {
    pub(crate) fn input(&self) -> Input<'_> {
        if self.fallback {
            return Input::Fallback(&self.text);
        }
        match self.format {
            FieldFormat::PlainText => Input::Text(&self.text),
            FieldFormat::Json => Input::Json(&self.text),
        }
    }

    /// Assess this part against the completed execution's revision.
    pub fn assess(&self, revision: &str) -> Assessment {
        screen_part(
            revision,
            Part {
                part_id: self.id.clone(),
                provenance: self.provenance.clone(),
                input: self.input(),
            },
        )
    }
}

/// Prepared evidence and content-free diagnostics for the caller.
#[derive(Debug)]
pub struct Preparation {
    pub parts: Vec<PreparedPart>,
    /// Fixed code describing fallback or additional undeclared fields.
    pub reason: Option<&'static str>,
    /// Number of additional result members and outer envelope fields.
    pub unexpected: usize,
}

/// Prepare declared fields and additional unknown content, with atomic fallback.
pub fn prepare(content: &str, is_error: bool, policy: Option<&Policy>) -> Preparation {
    let Some(policy) = policy else {
        return entire(content, "missing_policy");
    };
    match members(content).and_then(|envelope| split(envelope, is_error, policy)) {
        Ok(preparation) => preparation,
        Err(reason) => entire(content, reason),
    }
}

fn part(id: String, text: String, origin: Origin, sources: Vec<String>) -> PreparedPart {
    PreparedPart {
        id,
        text,
        provenance: Provenance { origin, sources },
        format: FieldFormat::PlainText,
        fallback: false,
    }
}

fn entire(content: &str, reason: &'static str) -> Preparation {
    let mut fallback = part("result".into(), content.into(), Origin::Unknown, vec![]);
    fallback.fallback = true;
    Preparation {
        parts: vec![fallback],
        reason: Some(reason),
        unexpected: 0,
    }
}

fn split(
    mut envelope: Members<'_>,
    is_error: bool,
    policy: &Policy,
) -> Result<Preparation, &'static str> {
    let mut prepared = Preparation {
        parts: Vec::new(),
        reason: None,
        unexpected: 0,
    };
    match envelope.remove("result") {
        Some(result) => prepared.add_result(members(result.get())?, &policy.fields)?,
        None if is_error => {}
        None => return Err("invalid_result"),
    }
    let errors = envelope.remove("errors");
    if is_error && errors.is_none() {
        return Err("invalid_errors");
    }
    prepared.add_messages(
        errors,
        "errors",
        policy.error_origin.unwrap_or(Origin::Unknown),
    )?;
    prepared.add_messages(envelope.remove("warnings"), "warnings", Origin::System)?;
    prepared.add_unknown(envelope, "envelope")?;
    if prepared.parts.is_empty() {
        return Err("empty_output");
    }
    Ok(prepared)
}

impl Preparation {
    fn add_result(
        &mut self,
        mut result: Members<'_>,
        fields: &[Field],
    ) -> Result<(), &'static str> {
        for field in fields {
            let raw = result.remove(&field.name).ok_or("invalid_result")?;
            let text = serde_json::from_str(raw.get()).map_err(|_| "invalid_result")?;
            let mut prepared = part(
                format!("result.{}", field.name),
                text,
                field.origin,
                field.sources.clone(),
            );
            prepared.format = field.format;
            self.parts.push(prepared);
        }
        self.add_unknown(result, "result")
    }

    fn add_messages(
        &mut self,
        raw: Option<&RawValue>,
        name: &str,
        origin: Origin,
    ) -> Result<(), &'static str> {
        let Some(raw) = raw else {
            return Ok(());
        };
        let messages: Vec<String> = serde_json::from_str(raw.get()).map_err(|_| "invalid_array")?;
        self.parts.extend(
            messages
                .into_iter()
                .enumerate()
                .map(|(i, text)| part(format!("{name}[{i}]"), text, origin, vec![])),
        );
        Ok(())
    }

    fn add_unknown(&mut self, values: Members<'_>, scope: &str) -> Result<(), &'static str> {
        for (index, (key, value)) in values.into_iter().enumerate() {
            object::validate(value, 0)?;
            let key = serde_json::to_string(&key).expect("JSON key");
            let text = format!("{{{key}:{}}}", value.get());
            self.parts.push(part(
                format!("unexpected.{scope}[{index}]"),
                text,
                Origin::Unknown,
                vec![],
            ));
            self.unexpected += 1;
            self.reason = Some("unexpected_fields");
        }
        Ok(())
    }
}
