use chrono::{Datelike, NaiveDate};

use crate::prompts::catalog::PromptCatalogError;
use crate::system_hints::{SystemHintProfile, render, text};

/// Local date and display values supplied by a platform environment adapter.
#[derive(Clone, Debug, uniffi::Record)]
pub struct SystemHintEnvironment {
    pub local_year: i32,
    pub local_month: u32,
    pub local_day: u32,
    pub local_time_display: String,
    pub time_zone_display: String,
    pub time_zone_identifier: Option<String>,
    pub region: Option<String>,
}

/// Provider facts from the selected inference request and host display metadata.
#[derive(Clone, Debug, uniffi::Record)]
pub struct SystemHintModel {
    pub model_name: String,
    pub provider_name: String,
    pub is_local: bool,
}

/// Authorized space context, independent of its storage model.
#[derive(Clone, Debug, uniffi::Record)]
pub struct SystemHintSpace {
    pub name: String,
    pub instructions: String,
}

/// Renders general information with the existing full/compact wording.
pub fn general_info(
    environment: &SystemHintEnvironment,
    model: &SystemHintModel,
    profile: SystemHintProfile,
) -> Result<String, PromptCatalogError> {
    let common = [
        ("time", environment.local_time_display.as_str()),
        ("timeZone", environment.time_zone_display.as_str()),
        ("model", model.model_name.as_str()),
    ];
    if profile == SystemHintProfile::Small {
        return render("general_info/compact", &common);
    }
    let provider = if model.is_local {
        format!("{} (on-device)", model.provider_name)
    } else {
        model.provider_name.clone()
    };
    let mut parameters = common.to_vec();
    parameters.push(("provider", &provider));
    render("general_info/full", &parameters)
}

/// Omits spaces without instructions and applies the compact character budget.
pub fn space_hint(
    space: &SystemHintSpace,
    profile: SystemHintProfile,
) -> Result<Option<String>, PromptCatalogError> {
    if space.instructions.is_empty() {
        return Ok(None);
    }
    let instructions = if profile == SystemHintProfile::Small {
        text::truncate(&space.instructions, 120)
    } else {
        space.instructions.clone()
    };
    render(
        "space",
        &[("name", &space.name), ("instructions", &instructions)],
    )
    .map(Some)
}

/// Renders a supplied preferred-language display name.
pub fn language_hint(language: &str) -> Result<String, PromptCatalogError> {
    render("language", &[("language", language)])
}

/// Selects and renders seasonal context from an explicit local date and region.
pub fn seasonal_hint(
    environment: &SystemHintEnvironment,
    profile: SystemHintProfile,
) -> Result<Option<String>, PromptCatalogError> {
    let denmark = environment
        .region
        .as_deref()
        .is_some_and(|region| region.eq_ignore_ascii_case("DK"))
        || environment.time_zone_identifier.as_deref() == Some("Europe/Copenhagen");
    if profile == SystemHintProfile::Small || !denmark {
        return Ok(None);
    }
    NaiveDate::from_ymd_opt(
        environment.local_year,
        environment.local_month,
        environment.local_day,
    )
    .and_then(seasonal_moment)
    .map(|name| render(&format!("seasonal/denmark/{name}"), &[]))
    .transpose()
}

fn seasonal_moment(date: NaiveDate) -> Option<&'static str> {
    let week = date.iso_week().week();
    if (26..=31).contains(&week) {
        return Some("summer_holiday");
    }
    if (41..=42).contains(&week) {
        return Some("autumn_break");
    }
    for (name, month, day, trailing) in [
        ("halloween", 10, 31, 0),
        ("christmas", 12, 24, 2),
        ("new_years_eve", 12, 31, 0),
    ] {
        let anchor = NaiveDate::from_ymd_opt(date.year(), month, day)?;
        if (-7..=trailing).contains(&(date - anchor).num_days()) {
            return Some(name);
        }
    }
    // Seasonal Easter dates are available for 2025–2036.
    let (month, day) = match date.year() {
        2025 => (4, 20),
        2026 => (4, 5),
        2027 => (3, 28),
        2028 => (4, 16),
        2029 => (4, 1),
        2030 => (4, 21),
        2031 => (4, 13),
        2032 => (3, 28),
        2033 => (4, 17),
        2034 => (4, 9),
        2035 => (3, 25),
        2036 => (4, 13),
        _ => return None,
    };
    let easter = NaiveDate::from_ymd_opt(date.year(), month, day)?;
    let days = (date - easter).num_days();
    if (-56..=-49).contains(&days) {
        Some("fastelavn")
    } else if (-7..=1).contains(&days) {
        Some("easter")
    } else {
        None
    }
}
