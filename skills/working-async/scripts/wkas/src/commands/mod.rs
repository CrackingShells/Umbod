//! Subcommand handlers, grouped by audience.
//!
//! - [`pi`]: PI-facing commands (lifecycle, read, signaling).
//! - [`llm`]: LLM-facing commands (cycle, signaling).
//! - [`shared`]: commands invoked by both audiences.

pub mod llm;
pub mod pi;
pub mod shared;
