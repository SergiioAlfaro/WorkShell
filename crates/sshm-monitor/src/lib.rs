//! Agentless remote monitor (RF-MON, ARCHITECTURE §6.4): a closed catalogue
//! of read-only probes, strict parsers and per-metric fallbacks.

pub mod model;
pub mod parse;
pub mod sampler;
pub mod script;

pub use model::{Metric, Sample, Source};
pub use sampler::{Runner, Sampler};
