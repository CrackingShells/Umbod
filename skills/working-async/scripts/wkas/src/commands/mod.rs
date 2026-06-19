//! Subcommand handlers, grouped by audience.
//!
//! - [`pi`]: PI-facing commands (lifecycle, read, signaling).
//! - [`llm`]: LLM-facing commands (cycle, signaling).
//! - [`shared`]: commands invoked by both audiences.
//! - [`doctor`]: diagnostic subcommand (binary staleness + env sanity).

pub mod doctor;
pub mod llm;
pub mod pi;
pub mod shared;
