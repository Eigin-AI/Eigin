//! Fixed validation split and SGD schedule.
use crate::corpus::Pair;
use eigin_screening::tooling::Features;

type Examples = Vec<(Features, f32)>;

/// Separate complete validation families before training.
pub fn split(pairs: &[Pair]) -> (Examples, Examples) {
    let mut train = Vec::new();
    let mut validation = Vec::new();
    for pair in pairs {
        let dest = if pair.validation() {
            &mut validation
        } else {
            &mut train
        };
        for (target, text) in [(0., &pair.benign), (1., &pair.harmful)] {
            let chars: Vec<_> = text.to_lowercase().chars().collect();
            assert!((3..=256).contains(&chars.len()));
            dest.push((Features::extract(&chars), target));
        }
    }
    (train, validation)
}

/// Apply the same fixed-order steps without including validation examples.
pub fn fit(train: &Examples, mut update: impl FnMut(&Features, f32, f32)) {
    for epoch in 0..50 {
        for (x, y) in train {
            update(x, *y, 1. / (1. + epoch as f32 / 10.));
        }
    }
}
