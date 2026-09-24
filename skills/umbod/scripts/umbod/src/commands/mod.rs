//! Subcommand handlers, grouped by audience.
//!
//! - [`pi`]: PI-facing commands (lifecycle, read, signaling).
//! - [`llm`]: LLM-facing commands (cycle, signaling).
//! - [`shared`]: commands invoked by both audiences.
//! - [`doctor`]: diagnostic subcommand (binary staleness + env sanity).
//! - [`list`] / [`project`] / [`discover`]: config/meta commands —
//!   the cross-project dashboard, registry management, and project-root
//!   discovery under a directory, invoked from outside any single
//!   project's checkout.

pub mod discover;
pub mod doctor;
pub mod list;
pub mod llm;
pub mod pi;
pub mod project;
pub mod shared;
