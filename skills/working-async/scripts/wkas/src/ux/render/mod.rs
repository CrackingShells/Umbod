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

pub use doc::{Block, DiffLine, Document, Field, Severity};
pub use json::JsonRenderer;
