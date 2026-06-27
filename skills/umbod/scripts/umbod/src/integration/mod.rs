//! Cross-skill integration glue.
//!
//! Modules under `integration/` adapt `umbod` to skills it composes with
//! at runtime via subprocess invocations. Each submodule encapsulates
//! the shape of one external skill so that the rest of `umbod` does not
//! depend on the external skill's binary layout, exit-code conventions,
//! or argument shapes.
//!
//! - [`roadmap`]: shells out to `dirtree-rdm.sh` for `__roadmap__/`
//!   node-status updates from the `managing-roadmaps` skill.

pub mod roadmap;
