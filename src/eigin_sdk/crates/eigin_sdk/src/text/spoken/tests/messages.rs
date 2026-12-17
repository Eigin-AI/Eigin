use super::super::{SpokenTextLocale::*, prepare_for_speech};

fn speak(input: &str) -> String {
    prepare_for_speech(input.into(), UsEnglish)
}

#[test]
fn heading_retains_colon() {
    assert_eq!(
        speak("### **Key Features:**\n- First item."),
        "Key Features:\n\nFirst item."
    );
}

#[test]
fn heading_and_list_are_separate_paragraphs() {
    assert_eq!(
        speak("### **Key Features:**\n- Hybrid architecture: efficient handling."),
        "Key Features:\n\nHybrid architecture: efficient handling."
    );
}

#[test]
fn temperatures_keep_the_degree_sign_until_unit_expansion() {
    assert_eq!(
        speak("It's 18°C today"),
        "It's eighteen degrees Celsius today"
    );
    assert!(prepare_for_speech("Det er 35° i dag".into(), Danish).contains("grader"));
}

#[test]
fn skips_dividers() {
    for divider in ["---", "***", "___", "- - -", "*****"] {
        assert_eq!(
            speak(&format!("Before.\n\n{divider}\n\nAfter.")),
            "Before.\n\nAfter."
        );
    }
}

#[test]
fn tables_keep_cells_with_pauses() {
    let table = "| Model | Speed |\n|-------|-------|\n| Alpha | Fast |\n| Beta | Slow |";
    let result = speak(table);
    for row in ["Model, Speed", "Alpha, Fast", "Beta, Slow"] {
        assert!(result.contains(row), "{result}");
    }
    assert!(!result.contains(['|', '-']));
    assert!(!result.starts_with(','));
    assert!(!result.contains(", ,"));
}

#[test]
fn links_code_emoji_and_unfinished_emphasis() {
    assert_eq!(
        speak("See [this](https://site.com) and `code` 👋🏽"),
        "See this and code"
    );
    assert_eq!(speak("**Still streaming"), "Still streaming");
}

#[test]
fn oversized_numbers_survive() {
    let digits = "999999999999999999999999999999";
    assert_eq!(speak(digits), digits);
}

#[test]
fn scaled_amounts_are_not_cents() {
    assert_eq!(speak("$1.5M"), "one point five million dollars");
}

#[test]
fn nonbreaking_spaces_separate_quantities() {
    assert_eq!(
        speak("50\u{a0}% and 5\u{202f}kg"),
        "fifty percent and five kilograms"
    );
}

#[test]
fn multiline_link_reads_only_the_label() {
    assert_eq!(
        speak("[Read the\nreport](https://site.com)"),
        "Read the report"
    );
}

#[test]
fn preserves_paragraphs_and_list_pauses() {
    assert_eq!(
        speak("First.\n\n- Second\n- Third"),
        "First.\n\nSecond. Third"
    );
}

#[test]
fn leading_dates_keep_the_day_but_lists_drop_the_marker() {
    assert_eq!(speak("1. January is New Year"), "first January is New Year");
    assert_eq!(
        prepare_for_speech("9. april".into(), Danish),
        "niende april"
    );
    assert_eq!(speak("1. First\n2. Next"), "First. Next");
}

#[test]
fn numeric_signs_do_not_disappear() {
    assert_eq!(speak("1+2=3"), "one plus two equals three");
    assert_eq!(speak("−5°C"), "minus five degrees Celsius");
    assert_eq!(
        prepare_for_speech("−5°C".into(), Danish),
        "minus fem grader Celsius"
    );
}

#[test]
fn fractional_prices_keep_precision() {
    assert_eq!(speak("$0.005"), "zero point zero zero five dollars");
    assert_eq!(speak("$1.05"), "one dollar and five cents");
}

#[test]
fn currency_codes_need_a_word_boundary() {
    assert_eq!(speak("5 kræver"), "five kræver");
    assert_eq!(speak("5kr."), "five kroner");
}

#[test]
fn punctuation_cannot_join_paragraphs() {
    assert_eq!(speak("First.\n\n(Second)"), "First.\n\nSecond");
    assert_eq!(speak("First.\n\n| A | B |"), "First.\n\nA, B");
}

#[test]
fn a_link_can_start_a_list_item() {
    assert_eq!(speak("- One\n- [Two](https://site.com)"), "One. Two");
}

#[test]
fn complete_values_determine_unit_forms() {
    assert_eq!(speak("1.0kg"), "one point zero kilogram");
    assert_eq!(speak("5.1 USD"), "five point one dollars");
}

#[test]
fn url_queries_are_not_arithmetic() {
    assert_eq!(
        speak("https://example.com/search?q=test"),
        "example dot com"
    );
}

#[test]
fn grouped_quantities_accept_attached_units() {
    assert_eq!(speak("1,000kg"), "one thousand kilograms");
    assert_eq!(speak("1,000,000KB"), "one million kilobytes");
}

#[test]
fn unspaced_dashes_separate_words() {
    assert_eq!(speak("5–10"), "five, ten");
}

#[test]
fn formatted_months_keep_the_day() {
    assert_eq!(speak("1. **January**"), "first January");
    assert_eq!(
        prepare_for_speech("9. _april_".into(), Danish),
        "niende april"
    );
}
