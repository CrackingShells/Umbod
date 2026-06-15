//! Renderer pipeline — Document model + per-format renderers.
//!
//! This module is the render-from-model foundation described in R01
//! §"Target architecture". Sub-modules:
//!
//! - [`doc`]: the audience-agnostic [`doc::Document`] / [`doc::Block`] /
//!   [`doc::Field`] model built by every command handler.
//! - [`json`]: [`json::JsonRenderer`] — wraps the locked envelope schema
//!   from [`crate::ux::json`] so sweep leaves call one place.
//!
//! Human and LLM renderers are added in later sweep leaves; the model
//! itself is stable from this node forward.

pub mod doc;
pub mod json;

// Pre-emptive public surface consumed by the per-command sweep leaves;
// callers do not exist yet so the compiler warns — suppress until sweep lands.
#[allow(unused_imports)]
pub use doc::{Block, DiffLine, Document, Field, Severity};
#[allow(unused_imports)]
pub use json::JsonRenderer;
