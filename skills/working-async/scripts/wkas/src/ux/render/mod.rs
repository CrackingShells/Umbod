//! Renderer pipeline — Document model + per-format renderers.
//!
//! This module is the render-from-model foundation described in R01
//! §"Target architecture". Sub-modules:
//!
//! - [`doc`]: the audience-agnostic [`doc::Document`] / [`doc::Block`] /
//!   [`doc::Field`] model built by every command handler.
//! - [`json`]: [`json::JsonRenderer`] — wraps the locked envelope schema
//!   from [`crate::ux::json`] so sweep leaves call one place.
//! - [`markdown`]: [`markdown::render_markdown`] — minimal CommonMark→ANSI
//!   pass for embedded HANDOFF/WORKLOG/INTENT bodies.
//! - [`human`]: [`human::HumanRenderer`] — canon ANSI renderer for
//!   [`doc::Document`] values consumed by interactive terminals.
//! - [`llm`]: [`llm::LlmRenderer`] — terse, uncoloured, token-efficient
//!   renderer for agent/LLM consumption.

pub mod doc;
pub mod human;
pub mod json;
pub mod llm;
pub mod markdown;

// Pre-emptive public surface consumed by the per-command sweep leaves;
// callers do not exist yet so the compiler warns — suppress until sweep lands.
#[allow(unused_imports)]
pub use doc::{Block, DiffLine, Document, Field, Severity};
#[allow(unused_imports)]
pub use human::HumanRenderer;
#[allow(unused_imports)]
pub use json::JsonRenderer;
#[allow(unused_imports)]
pub use llm::LlmRenderer;
#[allow(unused_imports)]
pub use markdown::render_markdown;
