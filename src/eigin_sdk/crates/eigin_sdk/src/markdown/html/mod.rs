mod blocks;
mod chrome;
mod convert;
mod inline;
mod renderer;

pub use convert::html_to_markdown;
use renderer::{Renderer, collapse, ticks};
