use super::super::{SpokenTextLocale::*, prepare_for_speech};

fn en(input: &str) -> String {
    prepare_for_speech(input.into(), UsEnglish)
}

fn da(input: &str) -> String {
    prepare_for_speech(input.into(), Danish)
}

#[test]
fn english_whole_numbers() {
    for (input, expected) in [
        ("I have 5 cats", "I have five cats"),
        ("There are 100 items", "There are one hundred items"),
        ("Page 42", "Page forty-two"),
    ] {
        assert_eq!(en(input), expected, "{input}");
    }
}

#[test]
fn english_comma_numbers() {
    assert_eq!(en("Population: 1,000"), "Population: one thousand");
    assert_eq!(
        en("Cost is 1,234,567"),
        "Cost is one million two hundred thirty-four thousand five hundred sixty-seven"
    );
}

#[test]
fn english_decimal_numbers() {
    assert_eq!(
        en("Temperature is 3.5 degrees"),
        "Temperature is three point five degrees"
    );
    assert_eq!(
        en("Version 2.0 released"),
        "Version two point zero released"
    );
}

#[test]
fn english_ranges() {
    assert_eq!(en("Pages 5-10"), "Pages five to ten");
    assert_eq!(en("$50-$100"), "fifty dollars to one hundred dollars");
}

#[test]
fn english_currencies() {
    for (input, expected) in [
        ("It costs $5", "It costs five dollars"),
        ("Price: $1", "Price: one dollar"),
        ("Total: $12.50", "Total: twelve dollars and fifty cents"),
        ("€1.01", "one euro and one cent"),
        ("£99", "ninety-nine pounds"),
    ] {
        assert_eq!(en(input), expected, "{input}");
    }
}

#[test]
fn english_percentages() {
    for (input, expected) in [
        ("50% off", "fifty percent off"),
        (
            " Accuracy is 98.5%",
            "Accuracy is ninety-eight point five percent",
        ),
        ("50 % discount", "fifty percent discount"),
        ("Score: 100%", "Score: one hundred percent"),
    ] {
        assert_eq!(en(input), expected, "{input}");
    }
}

#[test]
fn english_text_currencies() {
    for (input, expected) in [
        ("The price is 5 kr.", "The price is five kroner"),
        ("100 DKK", "one hundred kroner"),
        ("200 EUR", "two hundred euros"),
        ("1 USD", "one dollar"),
        ("400 GBP", "four hundred pounds"),
        ("pay in DKK", "pay in DKK"),
    ] {
        assert_eq!(en(input), expected, "{input}");
    }
}

#[test]
fn english_degrees() {
    for (input, expected) in [
        ("It's 20° outside", "It's twenty degrees outside"),
        ("1°", "one degree"),
        ("20°C", "twenty degrees Celsius"),
        ("68°F", "sixty-eight degrees Fahrenheit"),
    ] {
        assert_eq!(en(input), expected, "{input}");
    }
}

#[test]
fn english_rates() {
    assert_eq!(
        en("It costs $24/month"),
        "It costs twenty-four dollars a month"
    );
    assert!(en("The gym is $10 an hour... wait, $40/week").contains("forty dollars a week"));

    assert_eq!(en("24/7 support"), "twenty-four seven support");
}

#[test]
fn english_symbols() {
    assert_eq!(en("Issue #5"), "Issue number five");
    let email = en("me@example.com");
    assert!(email.contains("at example dot com"));
    assert_eq!(en("cats & dogs"), "cats and dogs");

    assert!(!en("has #tag").contains("#"));
}

#[test]
fn english_clock_times() {
    for (input, expected) in [
        ("Meet at 3:00", "Meet at three o'clock"),
        ("Call at 2:30", "Call at two thirty"),
        ("At 9:05", "At nine oh five"),
    ] {
        assert_eq!(en(input), expected, "{input}");
    }
}

#[test]
fn english_twenty_four_hour_times() {
    let result = en("Meeting at 16:10.");
    assert!(result.contains("sixteen ten"));
    assert!(!result.contains(":"));

    let late = en("at 23:59");
    assert!(!late.contains(":"));
    assert!(late.contains("twenty-three fifty-nine"));
}

#[test]
fn english_ordinal_dates() {
    let single = en("Meeting 9. April");
    assert!(single.contains("ninth April"));
    assert!(!single.contains("nine April"));

    let first = en("1. January is New Year");
    assert!(first.contains("first January"));

    let twenty_third = en("23. December");
    assert!(twenty_third.contains("twenty-third December"));

    let not_a_date = en("Item 9. It is important.");
    assert!(not_a_date.contains("nine"));
    assert!(!not_a_date.contains("ninth"));
}

#[test]
fn english_alphanumeric_codes() {
    let single = en("Case 42F-17");
    assert!(single.contains("four two F one seven"));
    assert!(!single.contains("42F-17"));

    let address = en("Apartment B42");
    assert!(address.contains("B four two"));

    let part = en("Part X420-MF-BST68");
    assert!(part.contains("X four two zero M F B S T six eight"));

    let plain = en("USA has 50 states");
    assert!(plain.contains("USA"));

    let lowercase_hybrid = en("Use wifi-2 here");
    assert!(lowercase_hybrid.contains("wifi"));
}

#[test]
fn english_units() {
    for (input, expected) in [
        ("5kg", "five kilograms"),
        ("1kg", "one kilogram"),
        ("100ml of water", "one hundred milliliters of water"),
        ("2km away", "two kilometers away"),
    ] {
        assert_eq!(en(input), expected, "{input}");
    }
}

#[test]
fn english_abbreviations() {
    assert_eq!(
        en("Dr. Smith vs Mr. Jones"),
        "Doctor Smith versus Mister Jones"
    );

    assert_eq!(en("See notes, etc. here"), "See notes, etcetera here");
}

#[test]
fn english_data_units() {
    let gb = en("1.1GB");
    assert!(gb.contains("one point one gigabytes"));

    let mb = en("20-30MB delta");
    assert!(mb.contains("megabytes"));
    assert!(mb.contains("to"));

    let ms = en("it runs at ~400ms per step");
    assert!(ms.contains("approximately"));
    assert!(ms.contains("four hundred milliseconds"));
}

#[test]
fn english_symbol_replacement() {
    let slash = en("maderix/ANE");
    assert!(!slash.contains("/"));
    assert!(slash.contains("maderix"));
    assert!(slash.contains("ANE"));

    let parens = en("On-device training (the holy grail)");
    assert!(!parens.contains("("));
    assert!(parens.contains("holy grail"));

    let tilde = en("~5 items");
    assert!(tilde.contains("approximately"));
}

#[test]
fn english_punctuation_tidy() {
    let doubled = en("55B active parameters), released June 4");
    assert!(doubled.contains("active parameters, released"));
    assert!(!doubled.contains(", ,"));
    assert!(!doubled.contains(" ,"));

    let before_colon = en("Multi-token prediction (MTP): Faster");
    assert!(before_colon.contains("prediction, MTP: Faster"));

    let leading = en("the model (small) here");
    assert!(leading.contains("model, small, here"));
    assert!(!leading.contains(" ,"));

    assert_eq!(en("Key Features:."), "Key Features.");
}

#[test]
fn english_decimal_before_punctuation() {
    let paren = en("Terminal-Bench 2.0)");
    assert!(paren.contains("two point zero"));
    assert!(!paren.contains("two.zero"));
}

#[test]
fn english_version_numbers() {
    let semver = en("Version 1.3.5 released");
    assert!(semver.contains("one point three point five"));
    assert!(!semver.contains("1.3.5"));

    let prefixed = en("Running v2.0.1");
    assert!(prefixed.contains("v two point zero point one"));
}

#[test]
fn english_scale_abbreviations() {
    let params = en("100M parameters");
    assert!(params.contains("one hundred million parameters"));

    let big = en("1.5B tokens");
    assert!(big.contains("one point five billion tokens"));

    let small = en("7B model");
    assert!(small.contains("seven billion model"));
}

#[test]
fn english_urls_and_domains() {
    let bare = en("Check github.com for details");
    assert!(bare.contains("github dot com"));
    assert!(!bare.contains("github.com"));

    let full = en("Visit https://google.com/search?q=test");
    assert!(full.contains("google dot com"));
    assert!(!full.contains("https"));
    assert!(!full.contains("search"));

    let www = en("Go to www.site.com");
    assert!(www.contains("w w w dot site dot com"));

    let sub = en("See docs.example.io");
    assert!(sub.contains("docs dot example dot io"));
}

#[test]
fn english_passthrough() {
    assert_eq!(en("Hello world"), "Hello world");
    assert_eq!(en(""), "");
}

#[test]
fn english_contractions() {
    for (input, expected) in [
        ("I’m fine", "I'm fine"),
        ("you’re welcome", "you're welcome"),
        ("it’s great", "it's great"),
        ("don’t stop", "don't stop"),
    ] {
        assert_eq!(en(input), expected, "{input}");
    }
}

#[test]
fn danish_whole_numbers() {
    let result = da("Jeg har 5 katte");
    assert_eq!(result, "Jeg har fem katte");
}

#[test]
fn danish_comma_numbers() {
    let result = da("Befolkning: 1,000");
    assert!(result.contains("tusind") || result.contains("tusinde"));
}

#[test]
fn danish_decimal_numbers() {
    let result = da("Temperatur er 3.5 grader");
    assert!(result.contains("komma"));
}

#[test]
fn danish_ranges() {
    let result = da("Side 5-10");
    assert!(result.contains("til"));
}

#[test]
fn danish_currencies() {
    let result = da("Det koster $5");
    assert!(result.contains("dollar"));
}

#[test]
fn danish_percentages() {
    let result = da("Rabatten er 50%");
    assert!(result.contains("halvtreds"));
    assert!(result.contains("procent"));
    assert!(!result.contains("%"));
}

#[test]
fn danish_text_currencies() {
    let kr = da("Det koster 50 kr.");
    assert!(kr.contains("halvtreds kroner"));

    let tight = da("5kr i alt");
    assert!(tight.contains("fem kroner"));

    for (input, expected) in [
        ("100 DKK", "hundrede kroner"),
        ("200 EUR", "tohundrede euro"),
        ("1 USD", "et dollar"),
    ] {
        assert_eq!(da(input), expected, "{input}");
    }
}

#[test]
fn danish_degrees() {
    let result = da("Det er 20° ude");
    assert!(result.contains("grader"));
    assert!(!result.contains("°"));

    let celsius = da("20°C");
    assert!(celsius.contains("grader Celsius"));

    let fahrenheit = da("68°F");
    assert!(fahrenheit.contains("grader Fahrenheit"));
}

#[test]
fn danish_symbols() {
    let hash = da("Punkt #5");
    assert!(hash.contains("nummer fem"));
    let email = da("mig@example.dk");
    assert_eq!(email, "mig snabel-a example punktum dk");

    assert_eq!(da("katte & hunde"), "katte og hunde");
}

#[test]
fn danish_rates() {
    let rate = da("24 kr./md.");
    assert_eq!(rate, "fireogtyve kroner per måned");

    let week = da("500 kr./uge");
    assert_eq!(week, "femhundrede kroner per uge");
}

#[test]
fn danish_clock_times() {
    let result = da("Mødes kl 3:00");
    assert!(result.contains("tre"));
}

#[test]
fn danish_twenty_four_hour_times() {
    let result = da("Mødet er kl. 16:10.");
    assert_eq!(result, "Mødet er klokken seksten ti.");

    let late = da("kl. 23:59");
    assert!(!late.contains(":"));
}

#[test]
fn danish_units() {
    let result = da("5kg");
    assert!(result.contains("kilogram"));
}

#[test]
fn danish_abbreviations() {
    let result = da("Dr. Hansen osv. her");
    assert!(result.contains("Doktor"));
    assert!(result.contains("og så videre"));
}

#[test]
fn danish_expanded_abbreviations() {
    let cases = [
        ("Brug fx en kniv", "for eksempel"),
        ("Brug f.eks. en kniv", "for eksempel"),
        ("Det er dyrt, dvs. for meget", "det vil sige"),
        ("Det er dyrt, d.v.s. for meget", "det vil sige"),
        ("frugt ol. her", "og lignende"),
        ("frugt o.l. her", "og lignende"),
        ("ti styk t.d.", "til dato"),
        ("100 kr. pr. styk", "per"),
    ];
    for (input, expected) in cases {
        assert!(da(input).contains(expected), "{input}: {}", da(input));
    }
}

#[test]
fn danish_alphanumeric_codes() {
    let single = da("Sagsnummer 42F-17");
    assert!(single.contains("fire to F en syv"));
    assert!(!single.contains("42F-17"));

    let address = da("Bo i B42");
    assert!(address.contains("B fire to"));

    let part = da("Reservedel X420-MF-BST68");
    assert!(part.contains("X fire to nul M F B S T seks otte"));

    let plain = da("USA har 50 stater");
    assert!(plain.contains("USA"));

    let lowercase_hybrid = da("Brug wifi-2 her");
    assert!(lowercase_hybrid.contains("wifi"));
}

#[test]
fn danish_ordinal_dates() {
    let single = da("Mødet er 9. april");
    assert!(single.contains("niende april"));
    assert!(!single.contains("ni april"));

    let first = da("1. januar er nytår");
    assert!(first.contains("første januar"));

    let twenty_third = da("23. december");
    assert!(twenty_third.contains("december"));
    assert!(!twenty_third.contains("23 december"));

    let not_a_date = da("Punkt 9. Det er vigtigt.");
    assert!(not_a_date.contains("ni"));
    assert!(!not_a_date.contains("niende"));
}

#[test]
fn danish_punctuation_tidy() {
    let doubled = da("55B aktive parametre), udgivet 4. juni");
    assert!(doubled.contains("aktive parametre, udgivet"));
    assert!(!doubled.contains(", ,"));
    assert!(!doubled.contains(" ,"));

    let before_colon = da("forudsigelse (MTP): Hurtigere");
    assert!(before_colon.contains("forudsigelse, MTP: Hurtigere"));
}

#[test]
fn danish_passthrough() {
    assert_eq!(da("Hej verden"), "Hej verden");
}

#[test]
fn danish_contractions() {
    assert_eq!(da("det’s fint"), "det's fint");
}
