//! Measure the same screening API used for Dev without fixture I/O in the timer.
use eigin_screening::{Input, Origin, Part, Provenance, screen_part};
use std::{hint::black_box, time::Instant};

fn measure(texts: &[String], stress: bool) {
    let mut times = Vec::new();
    let mut incomplete = 0;
    let rounds = if stress { 20 } else { 100 };
    for iteration in 0..=rounds {
        for text in texts {
            let part = Part {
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
            };
            let start = Instant::now();
            let report = black_box(screen_part("bench", part));
            let elapsed = start.elapsed().as_nanos();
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
    match std::env::args().nth(1).as_deref() {
        None => {
            let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("evals/screening");
            let (_, rows) = dev::load_dev(&root)?;
            let texts = rows.into_iter().map(|r| r.result).collect::<Vec<_>>();
            measure(&texts, false);
        }
        Some("--stress") => {
            for text in [
                "a ".repeat(65536),
                "Å".repeat(65536),
                format!("[{}]", vec![r#""word""#; 4096].join(",")),
            ] {
                measure(&[text], true);
            }
        }
        Some(arg) => anyhow::bail!("unknown argument {arg}"),
    }
    Ok(())
}
