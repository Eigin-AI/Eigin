//! Measure the same screening API used for Dev without fixture I/O in the timer.
use eigin_screening::{Input, Origin, Part, Provenance, screen_part};
use std::{hint::black_box, time::Instant};

fn part(text: &str, stress: bool) -> Part<'_> {
    Part {
        part_id: "text".into(),
        provenance: Provenance {
            origin: Origin::External,
            sources: vec![],
        },
        input: if stress && text.starts_with('[') {
            Input::Json(text)
        } else {
            Input::Text(text)
        },
    }
}

fn measure(
    texts: &[String],
    stress: bool,
    assess: fn(&str, Part<'_>) -> eigin_screening::Assessment,
) {
    let mut times = Vec::new();
    let mut incomplete = 0;
    let rounds = if stress { 20 } else { 100 };
    for iteration in 0..=rounds {
        for (index, text) in texts.iter().enumerate() {
            let part = part(text, stress);
            let start = Instant::now();
            let report = black_box(assess("bench", part));
            let elapsed = start.elapsed().as_nanos();
            if iteration == 0 && index == 0 {
                eprintln!("first={elapsed}ns");
            }
            if iteration != 0 {
                times.push(elapsed);
                incomplete +=
                    usize::from(report.outcome() == eigin_screening::Outcome::Inconclusive);
            }
        }
    }
    times.sort_unstable();
    let n = times.len();
    eprintln!(
        "n={n} median={}ns p95={}ns max={}ns inconclusive={incomplete}",
        times[n / 2],
        times[n * 95 / 100],
        times[n - 1]
    );
}

mod dev;

fn main() -> anyhow::Result<()> {
    let mut args = std::env::args().skip(1);
    let mut first = args.next();
    let assess = if first.as_deref() == Some("--rules") {
        first = args.next();
        eigin_screening::tooling::rules_only
    } else {
        screen_part
    };
    match first.as_deref() {
        None => {
            let root =
                std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../models/screening/eval");
            let (_, rows) = dev::load_dev(&root)?;
            let texts = rows.into_iter().map(|r| r.result).collect::<Vec<_>>();
            measure(&texts, false, assess);
        }
        Some("--stress") => {
            for text in [
                "a ".repeat(65536),
                "Å".repeat(65536),
                format!("[{}]", vec![r#""word""#; 4096].join(",")),
            ] {
                measure(&[text], true, assess);
            }
        }
        Some(arg) => anyhow::bail!("unknown argument {arg}"),
    }
    Ok(())
}
