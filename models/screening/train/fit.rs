//! Fit a pinned training checkpoint using sparse SGD and Burn autodiff.

use crate::{corpus::Pair, examples};
use burn_tensor::activation::softplus;
use burn_tensor::{Device, Tensor, TensorData};
use eigin_screening::tooling::{DIM, FORMAT, Features};
use safetensors::tensor::{Dtype, TensorView, serialize};
use std::collections::HashMap;

struct Trainer {
    weights: Vec<f32>,
    bias: f32,
    device: Device,
}

impl Trainer {
    fn new() -> Self {
        Self {
            weights: vec![0.; DIM],
            bias: 0.,
            device: Device::flex().autodiff(),
        }
    }

    fn step(&mut self, x: &Features, target: f32, rate: f32) {
        // Only active coordinates participate in this example's gradient graph.
        let values: Vec<_> = x.0.iter().map(|&i| self.weights[i]).collect();
        let active = Tensor::<1>::from_data(TensorData::new(values, [x.0.len()]), &self.device)
            .require_grad();
        let bias = Tensor::<1>::from_floats([self.bias], &self.device).require_grad();
        let logit = active.clone().sum() * x.1 + bias.clone();
        let loss = softplus(logit * (1. - 2. * target), 1.);
        let grads = loss.backward();
        let grad = active
            .grad(&grads)
            .unwrap()
            .into_data()
            .try_into_vec::<f32>()
            .unwrap();
        for (&i, g) in x.0.iter().zip(grad) {
            self.weights[i] -= rate * g;
        }
        self.bias -= rate * 0.1 * bias.grad(&grads).unwrap().into_scalar::<f32>();
    }

    fn export(&self) -> Vec<u8> {
        let bytes: Vec<_> = self.weights.iter().flat_map(|w| w.to_le_bytes()).collect();
        let bias = self.bias.to_le_bytes();
        let tensors = [
            (
                "weights",
                TensorView::new(Dtype::F32, vec![self.weights.len()], &bytes).unwrap(),
            ),
            ("bias", TensorView::new(Dtype::F32, vec![1], &bias).unwrap()),
        ];

        serialize(
            tensors,
            Some(HashMap::from([("format".into(), FORMAT.into())])),
        )
        .unwrap()
    }
}

pub(crate) fn train(pairs: &[Pair]) -> Vec<u8> {
    let (train, valid) = examples::split(pairs);
    assert_eq!((train.len(), valid.len()), (3066, 12));
    let mut model = Trainer::new();
    examples::fit(&train, |x, y, rate| model.step(x, y, rate));
    model.export()
}
