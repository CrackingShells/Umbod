//! `umbod doctor` — install provenance, update status, binary staleness and
//! environment-sanity diagnostics.
//!
//! Runs its checks against compile-time provenance data embedded by
//! `build.rs`, live git state and (for a registry install, unless
//! `--offline`) the crates.io sparse index, then returns a [`DoctorReport`]
//! that the three output-mode renderers (human / json / llm) derive from.
//!
//! ## Behaviour per install source
//!
//! | Source | Staleness | Update |
//! |---|---|---|
//! | `registry` | `NotApplicable` (no source tree) | crates.io lookup, `Skipped` when offline |
//! | `local` | SHA-vs-HEAD check below | `Skipped` |
//! | `unknown` | SHA-vs-HEAD check below | `Skipped` |
//!
//! ## Check procedure (from A-2 spec)
//!
//! **Check 1 — staleness**: compares the compile-time `BUILD_GIT_SHA` with
//! `git -C BUILD_SOURCE_DIR rev-parse HEAD` at runtime.
//!
//! | Condition | Result |
//! |---|---|
//! | Source dir absent or not a git repo | `Staleness::Unknown` |
//! | Current HEAD ≠ build SHA | `Staleness::Stale` |
//! | `BUILD_GIT_DIRTY == "true"` | `Staleness::Warn` |
//! | Otherwise | `Staleness::Ok` |
//!
//! **Check 2 — environment sanity**: reads `umbod.pi.branch` and the
//! presence of `umbod.agent.name` / `umbod.agent.email` from git config,
//! and compares the current HEAD branch against the configured PI branch.
//!
//! ## Exit-code mapping
//!
//! | Staleness | Exit code |
//! |---|---|
//! | `Ok` / `Warn` / `NotApplicable` | 0 (healthy; `Warn` is advisory only) |
//! | `Stale` / `Unknown` | non-zero via [`UmbodError::Refused`] |
//!
//! The `Warn` case emits a coloured warning word and exits 0, matching
//! the existing convention where `UmbodError::Refused` is reserved for
//! states that require action before the tool can proceed.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use anyhow::Result;
use serde::Serialize;

use crate::cli::OutputMode;
use crate::ux::color::{paint_accent_glyph, paint_h2, paint_label, ColorConfig, Tier};
use crate::ux::error::UmbodError;
use crate::ux::render::doc::{Field, Severity};
use crate::ux::render::json::JsonRenderer;
use crate::ux::render::llm::LlmRenderer;

// ---------------------------------------------------------------------------
// Compile-time provenance constants (embedded by build.rs)
// ---------------------------------------------------------------------------

/// SHA of the HEAD commit at build time (7-char short form).
const BUILD_GIT_SHA: &str = env!("BUILD_GIT_SHA");

/// `"true"` when the working tree was dirty at build time, else `"false"` or `"unknown"`.
const BUILD_GIT_DIRTY: &str = env!("BUILD_GIT_DIRTY");

/// Absolute path to the crate source directory at build time (`CARGO_MANIFEST_DIR`).
const BUILD_SOURCE_DIR: &str = env!("BUILD_SOURCE_DIR");

/// How this binary was built: `registry`, `local` or `unknown` (see `build.rs`).
const BUILD_INSTALL_SOURCE: &str = env!("BUILD_INSTALL_SOURCE");

/// The crate version (`Cargo.toml`), also the `User-Agent` suffix of the index lookup.
const CRATE_VERSION: &str = env!("CRATE_VERSION");

// ---------------------------------------------------------------------------
// Public model
// ---------------------------------------------------------------------------

/// Staleness severity for Check 1.
///
/// The ordinal maps directly to the exit-code policy: `Ok`, `Warn` and
/// `NotApplicable` resolve to exit 0; `Stale` and `Unknown` resolve to non-zero.
// EXHAUSTIVE: the five states cover the full staleness decision space; a new
// variant would require a new exit-code policy decision.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Staleness {
    /// Binary is up-to-date with its source tree.
    Ok,
    /// Binary was built from a dirty tree; provenance is unreliable.
    Warn,
    /// Binary SHA differs from the current HEAD at `BUILD_SOURCE_DIR`.
    Stale,
    /// Source directory is absent or is not a git repository.
    Unknown,
    /// Registry install: there is no source tree to compare against.
    #[serde(rename = "not_applicable")]
    NotApplicable,
}

/// Where the running binary came from, classified once by `build.rs`.
// EXHAUSTIVE: the three provenance classes are closed; every consumer picks
// its behaviour per class (staleness check, update lookup, wording).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum InstallSource {
    /// Built from a published crate (`cargo install umbod`).
    Registry,
    /// Built from a git checkout (`cargo install --path`, `cargo build`).
    Local,
    /// Neither a packaged crate nor a git work tree.
    Unknown,
}

impl InstallSource {
    /// Parse the value `build.rs` embeds in `BUILD_INSTALL_SOURCE`.
    ///
    /// Anything other than `registry` or `local` is `Unknown`, so a build
    /// script that could not classify never claims a provenance it lacks.
    #[must_use]
    pub fn from_build_str(raw: &str) -> Self {
        match raw {
            "registry" => Self::Registry,
            "local" => Self::Local,
            _ => Self::Unknown,
        }
    }
}

/// Install-provenance facts for the running binary.
#[derive(Debug, Clone, Serialize)]
pub struct InstallReport {
    /// How the binary was built.
    pub source: InstallSource,
    /// Crate version (`CRATE_VERSION`).
    pub version: String,
    /// Path of the running executable, or `"unknown"` when it cannot be read.
    pub binary: String,
    /// Another `umbod` that `PATH` resolves to instead of this binary, if any.
    pub shadowed_by: Option<String>,
}

/// Return the first `umbod` on `path_var` when it is not `current_exe`.
///
/// `None` means the running binary is the one `PATH` resolves to (or no
/// `umbod` is on `PATH` at all). Paths are compared canonicalised, so a
/// symlink to the running binary is not a competitor. A later copy behind
/// the running binary shadows nothing and is ignored.
#[must_use]
pub fn shadowed_by(path_var: &str, current_exe: &Path) -> Option<PathBuf> {
    let name = format!("umbod{}", std::env::consts::EXE_SUFFIX);
    let canon = |p: &Path| p.canonicalize().unwrap_or_else(|_| p.to_path_buf());
    let me = canon(current_exe);
    for dir in std::env::split_paths(path_var) {
        let candidate = dir.join(&name);
        if !candidate.is_file() {
            continue;
        }
        // The first `umbod` on PATH is the one a shell runs.
        return if canon(&candidate) == me { None } else { Some(candidate) };
    }
    None
}

/// Collect the install facts for the running process.
#[must_use]
pub fn check_install() -> InstallReport {
    let exe = std::env::current_exe().ok();
    let path_var = std::env::var("PATH").unwrap_or_default();
    InstallReport {
        source: InstallSource::from_build_str(BUILD_INSTALL_SOURCE),
        version: CRATE_VERSION.to_owned(),
        binary: exe
            .as_deref()
            .map_or_else(|| "unknown".to_owned(), |p| p.to_string_lossy().into_owned()),
        shadowed_by: exe
            .as_deref()
            .and_then(|e| shadowed_by(&path_var, e))
            .map(|p| p.to_string_lossy().into_owned()),
    }
}

/// Plain facts about the tools an update or a rebuild would use.
#[derive(Debug, Clone, Serialize)]
pub struct ToolsReport {
    /// `git --version` succeeds.
    pub git_on_path: bool,
    /// The cargo bin directory (`$CARGO_HOME/bin`, default `~/.cargo/bin`) is a `PATH` entry.
    pub cargo_bin_on_path: bool,
}

/// Outcome of the crates.io update lookup.
// EXHAUSTIVE: every lookup ends in exactly one of these; none of them changes
// the exit code, so a new variant needs no exit-policy decision.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum UpdateStatus {
    /// No newer stable release exists on the index.
    Current,
    /// A newer stable release exists.
    Available,
    /// The index could not be read, or does not know the crate.
    Unreachable,
    /// No lookup was made (`--offline`, or not a registry install).
    Skipped,
}

/// Update-lookup result: the verdict, the newest release, and what to run.
#[derive(Debug, Clone, Serialize)]
pub struct UpdateReport {
    /// The verdict.
    pub status: UpdateStatus,
    /// Newest stable, non-yanked version on the index, when one was read.
    pub latest: Option<String>,
    /// Command that installs the newer release; set only for `Available`.
    pub command: Option<String>,
    /// One line saying why (the reason for `Unreachable` and `Skipped`).
    pub message: String,
}

impl UpdateReport {
    /// A report for a lookup that was deliberately not made.
    #[must_use]
    pub fn skipped(message: &str) -> Self {
        Self {
            status: UpdateStatus::Skipped,
            latest: None,
            command: None,
            message: message.to_owned(),
        }
    }
}

/// Command that moves a registry install to the newest release.
const UPDATE_COMMAND: &str = "cargo install umbod --locked";

/// Sparse-index document listing every published version of `umbod`.
const INDEX_URL: &str = "https://index.crates.io/um/bo/umbod";

/// Overall budget for the index lookup (connect, request and body).
const FETCH_TIMEOUT: Duration = Duration::from_secs(3);

/// Environment-sanity result for Check 2.
#[derive(Debug, Clone, Serialize)]
pub struct EnvReport {
    /// Value of `umbod.pi.branch` from git config, or `"main"` if unset.
    pub pi_branch: String,
    /// `true` when both `umbod.agent.name` and `umbod.agent.email` are set.
    pub agent_identity_set: bool,
    /// Current HEAD branch shorthand, or `"<detached>"` when HEAD is detached.
    pub current_branch: String,
    /// `true` when the current branch matches `pi_branch`.
    pub on_pi_branch: bool,
}

/// The single ViewModel returned by [`run`] and consumed by all three renderers.
#[derive(Debug, Clone, Serialize)]
pub struct DoctorReport {
    /// How the binary was installed and what else on `PATH` could shadow it.
    pub install: InstallReport,
    /// Result of the update lookup (registry installs only; else `Skipped`).
    pub update: UpdateReport,
    /// Plain facts about the tools an update or rebuild needs.
    pub tools: ToolsReport,
    /// Result of Check 1 (staleness probe).
    pub staleness: Staleness,
    /// Human-readable staleness message (e.g. the `cargo install` hint on STALE).
    pub staleness_message: String,
    /// Result of Check 2 (environment sanity).
    pub env: EnvReport,
}

// ---------------------------------------------------------------------------
// Check procedure
// ---------------------------------------------------------------------------

/// Run the doctor check procedure and return a [`DoctorReport`].
///
/// Never prints inline — callers render the report via the three mode
/// renderers.
///
/// # Errors
///
/// Returns [`UmbodError::Refused`] (exit `E_REFUSED`, code 7) when
/// staleness is `Stale` or `Unknown`, signalling to `main.rs` that the
/// process should exit non-zero. A registry install never does.
pub fn run(
    project_root: &Path,
    mode: OutputMode,
    color: &ColorConfig,
    offline: bool,
) -> Result<()> {
    let report = build_report(project_root, offline)?;
    let output = render(&report, mode, color);
    print!("{output}");
    staleness_exit(report.staleness, &report.staleness_message)
}

/// Map a [`Staleness`] verdict onto the process exit contract.
///
/// Extracted from [`run`] for the same reason [`assess_staleness`] was: `run`
/// builds its report from compile-time constants (`BUILD_GIT_SHA`,
/// `BUILD_SOURCE_DIR`), which a test cannot steer, so the mapping itself would
/// otherwise be unreachable from the suite. `docs/cli.md` documents
/// `7 (E_REFUSED)` for a stale or unknown binary, and this is the only place
/// that promise is kept.
///
/// # Errors
///
/// Returns [`UmbodError::Refused`] (`E_REFUSED`, exit 7) for `Stale` and
/// `Unknown`; `Ok`/`Warn` succeed, a dirty build tree being a warning rather
/// than a failure, and `NotApplicable` succeeds because a registry install
/// has no source tree that could go stale.
// EXHAUSTIVE: the Staleness taxonomy is closed; a new verdict must make a
// deliberate exit-code choice here rather than defaulting.
pub fn staleness_exit(staleness: Staleness, message: &str) -> Result<()> {
    match staleness {
        Staleness::Ok | Staleness::Warn | Staleness::NotApplicable => Ok(()),
        Staleness::Stale | Staleness::Unknown => {
            Err(UmbodError::Refused(message.to_owned()).into())
        }
    }
}

/// Build the report without rendering it.
///
/// Public so integration tests can inspect the model without I/O (apart from
/// the index lookup a registry install makes unless `offline`).
///
/// - **registry**: staleness is `NotApplicable`; the update comes from
///   [`assess_update`] over [`fetch_latest`], or is `Skipped` when `offline`.
/// - **local** / **unknown**: the SHA-vs-HEAD check, update `Skipped`.
///
/// # Errors
///
/// Infallible in the current implementation — errors inside git calls
/// are absorbed into the `Unknown` sentinel and a failed lookup into
/// `UpdateStatus::Unreachable`.
pub fn build_report(project_root: &Path, offline: bool) -> Result<DoctorReport> {
    build_report_with(project_root, check_install(), offline, fetch_latest)
}

/// [`build_report`] with the install facts and the index lookup injected.
///
/// The seam that lets a test drive the registry branch (and prove `offline`
/// never calls `fetch`) without a registry-built binary or a socket. `fetch`
/// is called only for a registry install that is not `offline`.
///
/// # Errors
///
/// Infallible, like [`build_report`].
pub fn build_report_with<F>(
    project_root: &Path,
    install: InstallReport,
    offline: bool,
    fetch: F,
) -> Result<DoctorReport>
where
    F: FnOnce() -> Result<Vec<semver::Version>, String>,
{
    let (staleness, staleness_message, update) = match install.source {
        InstallSource::Registry => {
            let update = if offline {
                UpdateReport::skipped("offline: crates.io lookup skipped")
            } else {
                assess_update(&install.version, fetch())
            };
            (
                Staleness::NotApplicable,
                "installed from crates.io; no source tree to compare".to_owned(),
                update,
            )
        }
        InstallSource::Local => {
            let (s, m) = check_staleness();
            (s, m, UpdateReport::skipped("local build"))
        }
        InstallSource::Unknown => {
            let (s, m) = check_staleness();
            let m = with_release_hint(s, m);
            (s, m, UpdateReport::skipped("install source unknown"))
        }
    };
    let tools = check_tools(&std::env::var("PATH").unwrap_or_default());
    let env = check_env(project_root);
    Ok(DoctorReport {
        install,
        update,
        tools,
        staleness,
        staleness_message,
        env,
    })
}

/// For a build of unknown provenance whose source cannot be found, point at
/// the registry install, which needs no source tree.
///
/// Other verdicts pass through unchanged. The result is also the text of the
/// exit-7 refusal, so the hint reaches the terminal either way.
#[must_use]
pub fn with_release_hint(staleness: Staleness, message: String) -> String {
    if staleness == Staleness::Unknown {
        format!("{message}   (or install the release: cargo install umbod --locked)")
    } else {
        message
    }
}

/// Collect the [`ToolsReport`] facts against `path_var`.
fn check_tools(path_var: &str) -> ToolsReport {
    let git_on_path = Command::new("git")
        .arg("--version")
        .output()
        .is_ok_and(|o| o.status.success());
    let cargo_home = std::env::var_os("CARGO_HOME")
        .map(PathBuf::from)
        .or_else(|| dirs::home_dir().map(|h| h.join(".cargo")));
    ToolsReport {
        git_on_path,
        cargo_bin_on_path: cargo_home
            .is_some_and(|home| dir_on_path(path_var, &home.join("bin"))),
    }
}

/// Return `true` when `dir` is an entry of `path_var` (canonicalised comparison).
#[must_use]
pub fn dir_on_path(path_var: &str, dir: &Path) -> bool {
    let canon = |p: &Path| p.canonicalize().unwrap_or_else(|_| p.to_path_buf());
    let want = canon(dir);
    std::env::split_paths(path_var).any(|entry| canon(&entry) == want)
}

/// Check 1: compare `BUILD_GIT_SHA` against the live HEAD of `BUILD_SOURCE_DIR`.
fn check_staleness() -> (Staleness, String) {
    assess_staleness(BUILD_GIT_SHA, BUILD_GIT_DIRTY, BUILD_SOURCE_DIR)
}

/// Pure staleness decision, factored out of [`check_staleness`] for testability.
///
/// Tests call this directly with controlled `built_sha`, `built_dirty`, and
/// `source_dir` values; the runtime path (`check_staleness`) calls it with the
/// compile-time embedded constants, so runtime behaviour is unchanged.
///
/// `built_sha` is compared against the output of
/// `git -C source_dir rev-parse HEAD`.  Both 7-char short SHAs and full
/// 40-char SHAs are accepted (prefix comparison in both directions).
#[must_use]
pub fn assess_staleness(built_sha: &str, built_dirty: &str, source_dir: &str) -> (Staleness, String) {
    let path = Path::new(source_dir);

    // Source directory must exist.
    if !path.exists() {
        return (
            Staleness::Unknown,
            format!("source not at {source_dir}"),
        );
    }

    // Shell out to git to get the current HEAD SHA.  If git fails here
    // (not a git repo, no git binary, detached HEAD, etc.) we treat it
    // as Unknown.  A worktree has a `.git` file rather than a `.git` dir,
    // so we let git itself decide whether the path is a valid repository.
    let git_out = Command::new("git")
        .args(["-C", source_dir, "rev-parse", "HEAD"])
        .output();

    let current_sha = match git_out {
        Err(_) => {
            return (
                Staleness::Unknown,
                format!("source not at {source_dir}"),
            );
        }
        Ok(ref o) if !o.status.success() => {
            return (
                Staleness::Unknown,
                format!("source not at {source_dir}"),
            );
        }
        Ok(o) => String::from_utf8_lossy(&o.stdout).trim().to_owned(),
    };

    // Compare SHA. built_sha may be a 7-char short form; current_sha
    // from `rev-parse HEAD` is the full 40-char form. Compare against
    // the prefix so both short and full SHAs work.
    let sha_matches = current_sha.starts_with(built_sha)
        || built_sha.starts_with(&current_sha[..current_sha.len().min(7)]);

    if !sha_matches {
        let hint = format!(
            "rebuild: cargo install --path {source_dir}   (or move to the release: cargo install umbod --locked)"
        );
        return (Staleness::Stale, hint);
    }

    // SHA matches — check dirty flag.
    if built_dirty == "true" {
        return (
            Staleness::Warn,
            "built from dirty tree; provenance unreliable".to_owned(),
        );
    }

    (Staleness::Ok, "binary is up to date".to_owned())
}

/// One line of the sparse index: only the fields the lookup reads.
#[derive(serde::Deserialize)]
struct IndexLine {
    vers: String,
    #[serde(default)]
    yanked: bool,
}

/// Parse a sparse-index body (one JSON object per line) into the stable,
/// non-yanked versions it lists.
///
/// Blank lines are skipped. Yanked entries and pre-releases are dropped
/// because neither is something to advise installing. A malformed line, or a
/// version that is not valid semver, makes the whole body an error: a half-read
/// index must not be mistaken for "current".
///
/// # Errors
///
/// Returns a one-line reason naming the offending line.
pub fn parse_index(body: &str) -> Result<Vec<semver::Version>, String> {
    let mut versions = Vec::new();
    for (n, line) in body.lines().enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        let entry: IndexLine = serde_json::from_str(line)
            .map_err(|e| format!("malformed index line {}: {e}", n + 1))?;
        let version = semver::Version::parse(&entry.vers)
            .map_err(|e| format!("bad version {:?} on index line {}: {e}", entry.vers, n + 1))?;
        if entry.yanked || !version.pre.is_empty() {
            continue;
        }
        versions.push(version);
    }
    Ok(versions)
}

/// Pure update decision: compare the installed version with what the index lists.
///
/// The lookup result is injected so no test and no caller of this function
/// touches the network; [`fetch_latest`] is the one place that does.
#[must_use]
pub fn assess_update(
    installed: &str,
    latest: Result<Vec<semver::Version>, String>,
) -> UpdateReport {
    let unreachable = |message: String| UpdateReport {
        status: UpdateStatus::Unreachable,
        latest: None,
        command: None,
        message,
    };
    let versions = match latest {
        Ok(v) => v,
        Err(reason) => return unreachable(reason),
    };
    let installed_v = match semver::Version::parse(installed) {
        Ok(v) => v,
        Err(e) => return unreachable(format!("installed version {installed:?} is not semver: {e}")),
    };
    // An index that yields no installable release (empty body, or every entry
    // yanked or a pre-release) proves nothing about being up to date.
    let Some(newest) = versions.into_iter().max() else {
        return unreachable("index lists no installable release".to_owned());
    };
    if newest > installed_v {
        return UpdateReport {
            status: UpdateStatus::Available,
            message: format!("umbod {newest} is available (installed {installed_v})"),
            latest: Some(newest.to_string()),
            command: Some(UPDATE_COMMAND.to_owned()),
        };
    }
    let message = if installed_v > newest {
        format!("installed {installed_v} is newer than the latest published {newest}")
    } else {
        format!("umbod {installed_v} is the latest release")
    };
    UpdateReport {
        status: UpdateStatus::Current,
        latest: Some(newest.to_string()),
        command: None,
        message,
    }
}

/// Fetch the published versions of `umbod` from the crates.io sparse index.
///
/// The only function in the crate that opens a socket. One GET with a 3 second
/// overall timeout and `User-Agent: umbod/<version>`; no `Accept` or
/// `Accept-Encoding` header and nothing else is sent. HTTP errors are values
/// here (`http_status_as_error` off) so a 404 can be told apart.
///
/// # Errors
///
/// Returns a one-line reason: `crate not found on the index` for a 404, the
/// status for any other non-200 answer, or the transport error text.
pub fn fetch_latest() -> Result<Vec<semver::Version>, String> {
    // The ring provider is passed to this agent only; nothing is installed
    // process-wide. rustls deprecates `ring::default_provider` because ring
    // offers no post-quantum key exchange, which does not matter for reading
    // a public index, and ring is chosen over aws-lc to keep the install free
    // of a NASM/cmake C build.
    #[allow(deprecated)]
    let provider = rustls::crypto::ring::default_provider();
    let tls = ureq::tls::TlsConfig::builder()
        .provider(ureq::tls::TlsProvider::Rustls)
        .unversioned_rustls_crypto_provider(std::sync::Arc::new(provider))
        .build();
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .tls_config(tls)
        .timeout_global(Some(FETCH_TIMEOUT))
        .user_agent(format!("umbod/{CRATE_VERSION}"))
        .accept("")
        .accept_encoding("")
        .https_only(true)
        .http_status_as_error(false)
        .build()
        .into();
    let mut response = agent
        .get(INDEX_URL)
        .call()
        .map_err(|e| format!("index unreachable: {e}"))?;
    match response.status().as_u16() {
        200 => {
            let body = response
                .body_mut()
                .read_to_string()
                .map_err(|e| format!("index unreachable: {e}"))?;
            parse_index(&body)
        }
        404 => Err("crate not found on the index".to_owned()),
        other => Err(format!("index answered HTTP {other}")),
    }
}

/// Check 2: read git config and the current branch.
fn check_env(project_root: &Path) -> EnvReport {
    // Try to open the repository rooted at the resolved project root
    // (mirrors every other git2 open site — `validate.rs`, `show.rs`,
    // `status.rs` — which already take an explicit root instead of
    // discovering from the process cwd).
    let repo = git2::Repository::discover(project_root).ok();

    let pi_branch = repo
        .as_ref()
        .map(crate::git_ops::working_branch)
        .unwrap_or_else(|| "main".to_owned());

    let agent_identity_set = repo.as_ref().is_some_and(agent_identity_configured);

    let current_branch = repo
        .as_ref()
        .and_then(|r| r.head().ok())
        .and_then(|h| {
            h.shorthand()
                // BORROW: shorthand() returns &str borrowed from head; copy
                // it to an owned String so it outlives the temporary.
                .map(str::to_owned)
        })
        .unwrap_or_else(|| "<detached>".to_owned());

    let on_pi_branch = current_branch == pi_branch;

    EnvReport {
        pi_branch,
        agent_identity_set,
        current_branch,
        on_pi_branch,
    }
}

/// Return `true` when both `umbod.agent.name` and `umbod.agent.email` are set.
fn agent_identity_configured(repo: &git2::Repository) -> bool {
    let Ok(cfg) = repo.config() else { return false };
    let name = cfg.get_string("umbod.agent.name").unwrap_or_default();
    let email = cfg.get_string("umbod.agent.email").unwrap_or_default();
    !name.trim().is_empty() && !email.trim().is_empty()
}

// ---------------------------------------------------------------------------
// Rendering — one ViewModel → three modes
// ---------------------------------------------------------------------------

/// Render `report` into the selected output mode.
///
/// All three modes derive from one model per the canon's "one ViewModel →
/// three renders" invariant. The human branch uses the shared
/// [`ColorConfig`]; json and llm are always uncoloured.
#[must_use]
pub fn render(report: &DoctorReport, mode: OutputMode, color: &ColorConfig) -> String {
    match mode {
        OutputMode::Human => render_human(report, color),
        OutputMode::Json => render_json(report),
        OutputMode::Llm => render_llm(report),
    }
}

/// One `key: value` line of a report section, with the tier a human render paints it in.
struct Row {
    key: &'static str,
    value: String,
    tier: Tier,
}

impl Row {
    fn new(key: &'static str, value: impl Into<String>, tier: Tier) -> Self {
        Self { key, value: value.into(), tier }
    }
}

/// A titled group of [`Row`]s; the human and llm renderers print the same groups.
struct Section {
    title: &'static str,
    rows: Vec<Row>,
}

/// Build the section list every text renderer prints, in print order:
/// Install, Update, Staleness, Environment, Tools. Json serialises the
/// report itself and does not use this.
fn sections(report: &DoctorReport) -> Vec<Section> {
    let registry = report.install.source == InstallSource::Registry;

    let mut install = vec![
        Row::new("source", install_label(report.install.source), Tier::Plain),
        Row::new("version", report.install.version.clone(), Tier::Plain),
        Row::new("binary", report.install.binary.clone(), Tier::Plain),
    ];
    if let Some(other) = &report.install.shadowed_by {
        install.push(Row::new("shadowed-by", other.clone(), Tier::Warn));
    }

    let (update_tier, update_word) = update_tier_and_word(report.update.status);
    let mut update = vec![Row::new("status", update_word, update_tier)];
    if let Some(latest) = &report.update.latest {
        update.push(Row::new("latest", latest.clone(), Tier::Plain));
    }
    if let Some(command) = &report.update.command {
        update.push(Row::new("command", command.clone(), Tier::Plain));
    }
    if matches!(report.update.status, UpdateStatus::Unreachable | UpdateStatus::Skipped) {
        update.push(Row::new("reason", report.update.message.clone(), Tier::Plain));
    }

    let (stale_tier, stale_word) = staleness_tier_and_word(report.staleness);
    let mut staleness = vec![
        Row::new("status", stale_word, stale_tier),
        Row::new("message", report.staleness_message.clone(), Tier::Plain),
    ];
    // A registry install has no commit or source tree to point at.
    if !registry {
        staleness.push(Row::new("built-from", BUILD_GIT_SHA, Tier::Plain));
        staleness.push(Row::new("source-dir", BUILD_SOURCE_DIR, Tier::Plain));
    }

    let env = &report.env;
    let environment = vec![
        Row::new("pi-branch", env.pi_branch.clone(), Tier::Plain),
        Row::new(
            "current-branch",
            env.current_branch.clone(),
            if env.on_pi_branch { Tier::Active } else { Tier::Warn },
        ),
        Row::new(
            "agent-identity",
            if env.agent_identity_set { "set" } else { "not set" },
            if env.agent_identity_set { Tier::Active } else { Tier::Warn },
        ),
    ];

    let tools = vec![
        Row::new(
            "git",
            if report.tools.git_on_path { "on PATH" } else { "not on PATH" },
            if report.tools.git_on_path { Tier::Active } else { Tier::Warn },
        ),
        Row::new(
            "cargo-bin",
            if report.tools.cargo_bin_on_path { "on PATH" } else { "not on PATH" },
            match (report.tools.cargo_bin_on_path, registry) {
                (true, _) => Tier::Active,
                // A registry install lands in the cargo bin dir; off PATH it cannot be run by name.
                (false, true) => Tier::Warn,
                (false, false) => Tier::Muted,
            },
        ),
    ];

    vec![
        Section { title: "Install", rows: install },
        Section { title: "Update", rows: update },
        Section { title: "Staleness", rows: staleness },
        Section { title: "Environment", rows: environment },
        Section { title: "Tools", rows: tools },
    ]
}

// ---------------------------------------------------------------------------
// Human renderer
// ---------------------------------------------------------------------------

/// Render `report` as canon-compliant ANSI output.
///
/// Layout:
/// - `▏` gutter coloured by the worst severity of the staleness and update checks.
/// - One heading per section (t.h2, bold): `Install`, `Update`, `Staleness`,
///   `Environment`, `Tools`, separated by a blank line.
/// - KV pairs: dim key, tier-coloured value (`Available` and `Unreachable`
///   in the warn tier, `Skipped` and `not applicable` dim).
#[must_use]
fn render_human(report: &DoctorReport, color: &ColorConfig) -> String {
    let mut out = String::new();

    // Gutter accent field — Severity variant so paint_accent_glyph picks the right hue.
    let accent = Field::Severity {
        text: String::new(),
        severity: worst_severity(
            staleness_to_severity(report.staleness),
            update_to_severity(report.update.status),
        ),
    };
    let gutter = paint_accent_glyph(&accent, "▏", color);

    for (n, section) in sections(report).iter().enumerate() {
        if n > 0 {
            // blank line between sections (l.section-gap)
            out.push('\n');
        }
        let heading = paint_h2(section.title, color);
        out.push_str(&format!("{gutter} {heading}\n"));
        for row in &section.rows {
            let key = paint_label(&format!("{}:", row.key), color);
            let value = color.paint_tier(row.tier, &row.value);
            out.push_str(&format!("{gutter}   {key} {value}\n"));
        }
    }
    out
}

/// Rank for [`worst_severity`]: `Info` < `Ok` < `Warn` < `Bad`.
const fn severity_rank(s: Severity) -> u8 {
    match s {
        Severity::Info => 0,
        Severity::Ok => 1,
        Severity::Warn => 2,
        Severity::Bad => 3,
    }
}

/// The more urgent of two severities.
const fn worst_severity(a: Severity, b: Severity) -> Severity {
    if severity_rank(b) > severity_rank(a) { b } else { a }
}

/// Map [`Staleness`] to the canon [`Severity`] for gutter colouring.
const fn staleness_to_severity(s: Staleness) -> Severity {
    match s {
        Staleness::Ok => Severity::Ok,
        Staleness::Warn => Severity::Warn,
        Staleness::NotApplicable => Severity::Info,
        Staleness::Stale | Staleness::Unknown => Severity::Bad,
    }
}

/// Map [`UpdateStatus`] to the canon [`Severity`]; an update is never worse than a warning.
const fn update_to_severity(s: UpdateStatus) -> Severity {
    match s {
        UpdateStatus::Current => Severity::Ok,
        UpdateStatus::Available | UpdateStatus::Unreachable => Severity::Warn,
        UpdateStatus::Skipped => Severity::Info,
    }
}

/// Map [`Staleness`] to a `(Tier, word)` pair for the status KV line.
const fn staleness_tier_and_word(s: Staleness) -> (Tier, &'static str) {
    match s {
        Staleness::Ok => (Tier::Active, "ok"),
        Staleness::Warn => (Tier::Warn, "warn"),
        Staleness::Stale => (Tier::Bad, "stale"),
        Staleness::Unknown => (Tier::Bad, "unknown"),
        Staleness::NotApplicable => (Tier::Muted, "not applicable"),
    }
}

/// Map [`UpdateStatus`] to a `(Tier, word)` pair for the status KV line.
const fn update_tier_and_word(s: UpdateStatus) -> (Tier, &'static str) {
    match s {
        UpdateStatus::Current => (Tier::Active, "current"),
        UpdateStatus::Available => (Tier::Warn, "available"),
        UpdateStatus::Unreachable => (Tier::Warn, "unreachable"),
        UpdateStatus::Skipped => (Tier::Muted, "skipped"),
    }
}

/// Lower-case label for [`InstallSource`].
const fn install_label(s: InstallSource) -> &'static str {
    match s {
        InstallSource::Registry => "registry",
        InstallSource::Local => "local",
        InstallSource::Unknown => "unknown",
    }
}

// ---------------------------------------------------------------------------
// JSON renderer
// ---------------------------------------------------------------------------

/// Render `report` as a pretty-printed JSON envelope.
///
/// No colour bytes are emitted (canon Ch.2 prohibition). The `staleness` and
/// `env` keys keep their shapes; `install`, `update` and `tools` are additive.
///
/// # Errors
///
/// `serde_json::to_string` is infallible for this closed struct, so
/// the fallback `"{}"` is unreachable.
#[must_use]
fn render_json(report: &DoctorReport) -> String {
    // Use read_pretty for consistency with other read commands, but
    // the caller prints it; we append \n so the final print! works.
    JsonRenderer::read_pretty(report)
        .unwrap_or_else(|_| "{}".to_owned())
        + "\n"
}

// ---------------------------------------------------------------------------
// LLM renderer
// ---------------------------------------------------------------------------

/// Render `report` as terse, uncoloured `key: value` lines.
///
/// Uses the shared [`LlmRenderer`] infrastructure via a [`Document`]
/// to keep the render identical to the existing pattern. The staleness
/// status keeps its snake-case wire word (`not_applicable`).
#[must_use]
fn render_llm(report: &DoctorReport) -> String {
    use crate::ux::render::doc::{Block, Document};

    let mut doc = Document::new(Some("umbod doctor".to_owned()));
    for section in sections(report) {
        let pairs = section
            .rows
            .into_iter()
            .map(|row| {
                let value = match (section.title, row.key) {
                    ("Staleness", "status") => staleness_label(report.staleness).to_owned(),
                    _ => row.value,
                };
                (row.key.to_owned(), Field::Plain(value))
            })
            .collect();
        doc.push(Block::Section {
            title: section.title.to_owned(),
            blocks: vec![Block::KeyValues(pairs)],
            accent: None,
        });
    }
    LlmRenderer::new().render(&doc)
}

/// Lower-case label for [`Staleness`] used in LLM output.
const fn staleness_label(s: Staleness) -> &'static str {
    match s {
        Staleness::Ok => "ok",
        Staleness::Warn => "warn",
        Staleness::Stale => "stale",
        Staleness::Unknown => "unknown",
        Staleness::NotApplicable => "not_applicable",
    }
}
