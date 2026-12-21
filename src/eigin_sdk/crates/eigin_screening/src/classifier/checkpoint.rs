use super::features::{self, DIM, Features};
use safetensors::tensor::{Dtype, SafeTensors};

/// Serialized feature contract.
pub const FORMAT: &str = "eigin.screening.char345.word12.v1";
/// Model weights loaded once and shared across results.
pub(crate) struct Classifier {
    weights: Vec<f32>,
    bias: f32,
}

fn floats(
    data: &SafeTensors<'_>,
    name: &str,
    count: usize,
    expired: &impl Fn() -> bool,
) -> Option<Vec<f32>> {
    let view = data.tensor(name).ok()?;
    if view.dtype() != Dtype::F32 || view.shape() != [count] {
        return None;
    }
    let mut values = Vec::with_capacity(count);
    for chunk in view.data().as_chunks::<4>().0.chunks(4096) {
        if expired() {
            return None;
        }
        let start = values.len();
        values.extend(chunk.iter().copied().map(f32::from_le_bytes));
        if !values[start..].iter().all(|v| v.is_finite()) {
            return None;
        }
    }
    Some(values)
}

impl Classifier {
    pub(super) fn load(bytes: &[u8], expired: &impl Fn() -> bool) -> Option<Classifier> {
        if bytes.len() != 2_097_356 || expired() {
            return None;
        }
        let (_, header) = SafeTensors::read_metadata(bytes).ok()?;
        if header.metadata().as_ref()?.get("format")? != FORMAT {
            return None;
        }
        let data = SafeTensors::deserialize(bytes).ok()?;
        Some(Self {
            bias: floats(&data, "bias", 1, expired)?[0],
            weights: floats(&data, "weights", DIM, expired)?,
        })
    }

    /// Discard incomplete scores if the caller's budget expires.
    pub(crate) fn score_until(
        &self,
        text: &str,
        expired: impl Fn() -> bool,
    ) -> Option<features::Window> {
        features::score_windows(text, expired, |chars| {
            let Features(ids, norm) = Features::extract(chars);
            ids.into_iter().map(|i| self.weights[i]).sum::<f32>() * norm + self.bias
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::classifier::cache::ASSET;

    #[test]
    fn rejects_truncated_and_non_finite_weights() {
        assert!(Classifier::load(&ASSET[..100], &|| false).is_none());
        let mut bad = ASSET.to_vec();
        bad.last_chunk_mut::<4>()
            .unwrap()
            .copy_from_slice(&f32::NAN.to_le_bytes());
        assert!(Classifier::load(&bad, &|| false).is_none());
    }
}
