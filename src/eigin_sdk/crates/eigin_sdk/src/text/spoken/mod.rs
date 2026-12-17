//! Turn complete messages or streaming utterances into speech-ready text.
#[macro_use]
mod patterns;
mod api;
mod cleanup;
mod danish;
mod english;
mod numbers;
mod pronunciation;
#[cfg(test)]
mod tests;
mod vocabulary;

pub use api::{SpokenTextLocale, prepare_for_speech};
