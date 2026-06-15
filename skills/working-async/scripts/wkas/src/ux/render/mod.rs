//! Renderer pipeline — Document model + per-format renderers.
//!
//! This module is the render-from-model foundation described in R01
//! §"Target architecture". Sub-modules added progressively:
//!
//! - [`doc`]: the audience-agnostic [`doc::Document`] / [`doc::Block`] /
//!   [`doc::Field`] model built by every command handler.
//!
//! Human, JSON, and LLM renderers are added in later steps; the model
//! itself is stable from this node forward.

pub mod doc;

pub use doc::{Block, DiffLine, Document, Field, Severity};
