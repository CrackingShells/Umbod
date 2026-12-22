//! `cargo run --example regen_docs -- [--write|--check] [--bin <path>]`
//!
//! Regenerates the `**Examples**:` blocks of `docs/cli.md` from a real
//! run of the compiled `umbod` binary against a throwaway sandbox repo,
//! so the doc is a verbatim capture instead of hand-maintained prose
//! that drifts from what the renderer actually emits (see the module
//! header of `docs/cli.md` and the `umbod-docs-help` alignment work for
//! the history of that drift — the retired `✓` glyph and the missing
//! `▏ ` gutter are the two symptoms that motivated this generator).
//!
//! # Why an example, not a second `[[bin]]`
//!
//! `cargo install --path .` installs only the `[[bin]] umbod` target, so
//! an example adds nothing to the shipped binary. Examples may also use
//! `[dev-dependencies]` (`tempfile`) without dragging them into the
//! installed binary's dependency graph.
//!
//! # Determinism contract — mirrors `tests/e2e/lib.sh`
//!
//! `tests/e2e/lib.sh` documents WHY a CLI-level scenario harness needs a
//! throwaway sandbox repo with a pinned identity, an unsigned seed
//! commit, an explicit `main` branch, and `NO_COLOR`/`--no-color`
//! discipline. This generator is the same kind of harness (drive the
//! compiled binary as a subprocess, inspect real output) and ports the
//! same five guarantees deliberately, so the two cannot silently
//! diverge:
//!
//! - **Branch `main` explicit.** [`Sandbox::new`] passes
//!   `RepositoryInitOptions::initial_head("refs/heads/main")` to
//!   `Repository::init_opts`, never relying on `init.defaultBranch`
//!   (lib.sh's `git init -q -b main`).
//! - **Throwaway committer identity.** A local (repo-scoped, not
//!   global) `user.name`/`user.email` is set on the sandbox the same
//!   way `tests/common::init_repo_with_main_commit` and lib.sh's
//!   `new_sandbox` do, so identity resolution never touches the
//!   invoking machine's global git config.
//! - **Seed commit without GPG signing.** lib.sh passes
//!   `--no-gpg-sign` to a real `git commit` CLI invocation. This
//!   generator never shells out to `git` at all (see below), and
//!   libgit2's `Repository::commit` has no GPG-signing code path in
//!   the first place — it does not consult `commit.gpgsign` — so there
//!   is no equivalent flag to pass; the guarantee holds structurally
//!   rather than by an explicit override.
//! - **`NO_COLOR=1` plus `--no-color` on every invocation.**
//!   [`Sandbox::run`] sets `NO_COLOR=1` in the child's environment AND
//!   prepends `--no-color` to every `umbod` invocation, exactly like
//!   lib.sh's `_run_umbod_raw`.
//! - **`UMBOD_CONFIG_DIR` pinned to a second, disposable tempdir.** The
//!   Project API's `umbod project`/`umbod discover` sections (and,
//!   transitively, every OTHER captured command, since `main::dispatch`
//!   loads the registry to resolve `--project` even when a given
//!   invocation never passes it) read/write
//!   `<UMBOD_CONFIG_DIR>/projects.toml` via
//!   [`crate::config::config_dir`]'s first resolution tier. Leaving that
//!   var unset would fall through to the invoking machine's real
//!   `~/.config/umbod` — reading and mutating a real user's project
//!   registry from a docs-generation run, and making `--check`
//!   non-hermetic (its outcome would depend on that machine's registry
//!   contents). [`Sandbox::run`] sets it alongside `NO_COLOR`, pointing
//!   at a `TempDir` kept alive for the sandbox's lifetime and never
//!   shared with the git sandbox `dir` itself (so it can never appear as
//!   a spurious `__threads__`-less candidate directory in a `discover`
//!   capture).
//! - **No network, no `dirtree-rdm` dependency.** Every fixture
//!   (`README.md`, the `__reports__/…` artifact, the corrupted
//!   `STATUS.md` used for the `validate` example) is a file
//!   this generator writes itself with `std::fs`. `finish-cycle` is
//!   never invoked with `--roadmap-refs`, so the `dirtree-rdm`
//!   integration is never exercised.
//!
//! One guarantee lib.sh carries that this generator deliberately does
//! **not** port: neutralising `GIT_CONFIG_GLOBAL`/`GIT_CONFIG_SYSTEM`.
//! lib.sh needs that because its scenarios shell out to the real `git`
//! CLI (`git init`, `git commit`, `git checkout`, …), which does read
//! global config (`init.defaultBranch`, `commit.gpgsign`, hooksPath,
//! aliases). This generator never shells out to `git` — repo creation,
//! commits, and branch checkouts all go through `git2` directly (the
//! "no shell, no git CLI" requirement below), and `git2`'s programmatic
//! API does not consult the ambient global/system git config for any
//! of the operations used here. Neutralising two env vars that no code
//! path reads would be a no-op dressed up as a guarantee.
//!
//! # Portability
//!
//! No shell, no `git` binary. The sandbox repo is created with `git2`
//! (already a regular dependency, not just a dev one) inside a
//! `tempfile::TempDir`. Every git operation this file performs — init,
//! commit, branch checkout — goes through `git2`, never
//! `std::process::Command::new("git")`. The only subprocess spawned is
//! the compiled `umbod` binary itself.
//!
//! # Binary resolution
//!
//! Defaults to `target/release/umbod`, resolved against
//! `env!("CARGO_MANIFEST_DIR")` (a compile-time constant) rather than
//! the process's current directory — this is the measurement contract:
//! the doc must be generated from the tree actually being edited, never
//! from whatever `~/.cargo/bin/umbod` happens to hold, and `--check`
//! must behave identically regardless of the caller's cwd. `--bin
//! <path>` overrides the default; a relative path there is resolved
//! against the invoking process's current directory (ordinary relative-path
//! semantics), since the caller supplied it explicitly and controls it.
//!
//! # Normalization — the ONE pass, every substitution named here
//!
//! Real captured output carries values that vary from run to run or
//! from machine to machine even though the underlying behavior is
//! identical. Exactly five substitutions are applied, in this order,
//! and NOTHING else is normalized (in particular: the `▏ ` gutter, the
//! `→` transition glyph, state words, and detail/prompt/answer text are
//! never touched — an undocumented substitution would be exactly the
//! kind of drift this generator exists to remove):
//!
//! 1. **Sandbox project-root path.** The sandbox's own absolute path
//!    (both its as-given and canonicalized forms, since macOS resolves
//!    `/tmp` through a `/private/var` symlink) is stripped wherever it
//!    appears as a prefix, turning e.g.
//!    `/private/var/…/umbod-docgen.XXXX/__threads__/foo/STATUS.md` back
//!    into the project-relative `__threads__/foo/STATUS.md` the reader
//!    expects. `begin-cycle`'s manifest, `inbox-ack`'s archive path, and
//!    `search-reports`' hit paths all print absolute paths for real —
//!    this is the fix, not a cosmetic choice.
//! 2. **RFC-3339 timestamps** (`2026-08-24T06:09:23.674003+00:00` and
//!    similar) → `<timestamp>`. Applied before the bare-date pass below
//!    so a timestamp's date component is not partially matched first.
//! 3. **Git object ids** — both abbreviated (exactly 7 lowercase hex
//!    chars, word-bounded) and full (exactly 40) → `<sha>`. `ack`'s
//!    "N file(s) committed (<sha>)", `inbox-ack`'s "[commit <sha>]", and
//!    `show`'s/`log`'s recent-commit lists all carry a real OID that
//!    changes on every capture.
//! 4. **Bare ISO dates** (`2026-08-24`) → `<date>`. Answer/dismiss/
//!    withdraw signatures (`— PI, 2026-08-24`) and INTENT's `created:`
//!    field both carry `Utc::now()`'s real date.
//! 5. **Trailing whitespace, per line.** `Block::Table`'s human render
//!    (`src/ux/render/human.rs`) right-pads the FINAL column to the
//!    table's computed width, so `status`'s real captured rows (and any
//!    other table render) carry invisible trailing spaces. That padding
//!    carries zero information — a terminal renders the line identically
//!    with or without it — and left in place it is a `--check` time bomb:
//!    the first editor or formatter run over `docs/cli.md` that strips
//!    trailing whitespace would permanently break the gate on a line this
//!    generator does not even consider changed. Stripping it is safe for
//!    column alignment specifically because an inter-column gap is
//!    produced by the CURRENT column's left-justify padding plus the
//!    NEXT column's leading characters — never by trailing padding after
//!    the last column on a line — so no visible alignment depends on the
//!    bytes being removed. Leading and interior whitespace (indentation,
//!    inter-column gaps) are untouched. Applied to every captured
//!    stdout/stderr line before it becomes part of a record (see
//!    [`Sandbox::normalize`]); `main`'s `--check` comparison additionally
//!    re-applies this same per-line strip to BOTH the freshly regenerated
//!    text and the on-disk `docs/cli.md` before comparing, so the gate
//!    stays stable even if something touches the committed file's
//!    trailing whitespace outside this generator.
//!
//! # Prose interleaved inside an Examples block
//!
//! Not every `**Examples**:` block is pure `$ umbod …` + output. `umbod
//! questions`'s block interleaves one hand-authored, column-0 prose
//! paragraph between two example runs (explaining why an empty-looking
//! result is not silent) — landed deliberately in a prior commit
//! (`1259d39 docs(umbod-questions-id-hint): …`), not something this
//! generator can regenerate, since it is editorial commentary rather than
//! command output. An earlier version of this generator replaced an
//! entire block span wholesale and destroyed that paragraph on `--write`.
//!
//! The fix, general on purpose (this is not a `questions`-specific
//! carve-out — any future section could interleave prose the same way):
//! [`rewrite_examples`] never treats an Examples span as one opaque
//! string. It walks the span and classifies every line as either part of
//! an indented Markdown code block (a `$ umbod …` run and its output —
//! blank lines strictly INSIDE such a run, e.g. between `show`'s
//! sections, stay part of it) or column-0 prose/spacing. Only the code
//! portions are substituted, one run at a time, against the freshly
//! captured [`Block::records`] for that command, IN ORDER; every prose
//! segment is copied through byte-for-byte. Substitution only proceeds
//! when the number of runs found in the existing doc equals the number
//! freshly captured — if a section's run count ever needs to change
//! (adding or dropping an example), and that section also contains
//! non-blank prose, [`rewrite_examples`] refuses loudly rather than guess
//! which prose paragraph belongs next to which run. A section with pure
//! `$ umbod …` runs and no interleaved prose (every section except
//! `questions` today) tolerates a run-count change freely — see
//! `rewrite_examples`'s fallback path.
//!
//! # Known, deliberate exception: `umbod doctor`
//!
//! `doctor`'s Check 1 (staleness) compares the binary's compile-time
//! `BUILD_GIT_SHA`/`BUILD_GIT_DIRTY` against the live HEAD of the
//! *crate's own source checkout* (`src/commands/doctor.rs`) — a
//! judgment about the state of the tree this generator itself was built
//! from, not about anything reproducible inside the sandbox. Whether
//! that verdict is "binary is up to date" or "built from dirty tree;
//! provenance unreliable" depends on whether `skills/umbod/scripts/umbod`
//! was clean at `cargo build --release` time, which is true on some
//! runs and false on others (e.g. while this very file is being
//! authored) and is NOT something normalization can paper over without
//! inventing a fake verdict. `docs/cli.md`'s `doctor` section already
//! carries no captured output (`$ umbod doctor` with nothing below it);
//! this generator leaves that section byte-for-byte untouched rather
//! than fabricate a staleness line that would be true on some machines
//! and false on others. `search-reports`, the other command flagged as
//! a plausible exception in the task brief, turned out to be fully
//! drivable: its `__reports__/` fixture is a file this generator writes
//! itself (§ "Portability" above), so it is captured for real like
//! everything else.

use std::collections::BTreeMap;
use std::env;
use std::fs;
use std::os::unix::fs::PermissionsExt as _;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use anyhow::{anyhow, bail, Context, Result};
use git2::{Repository, RepositoryInitOptions, Signature};
use regex::Regex;
use serde_json::Value;
use tempfile::TempDir;

fn main() -> Result<()> {
    let args = CliArgs::parse(env::args().skip(1))?;
    let bin = resolve_bin(args.bin.as_deref())?;
    check_bin_executable(&bin)?;

    let blocks = build_examples(&bin).context("driving the sandbox session to capture real output")?;

    let doc_path = manifest_dir().join("docs/cli.md");
    let original = fs::read_to_string(&doc_path)
        .with_context(|| format!("reading {}", doc_path.display()))?;
    let regenerated = rewrite_examples(&original, &blocks)?;

    // Compare trailing-whitespace-normalized on BOTH sides (normalization
    // item 5 in the module header): `regenerated` is already free of
    // trailing whitespace by construction (every captured line was
    // stripped before becoming a record), but the on-disk `original` is
    // not something this generator controls between runs — some other
    // tool could strip it later without touching a single byte this
    // generator cares about. Comparing raw `regenerated == original`
    // would then report "stale" forever on a file whose only difference
    // is invisible padding.
    if strip_trailing_ws(&regenerated) == strip_trailing_ws(&original) {
        println!("docs/cli.md: Examples blocks already match the real capture.");
        return Ok(());
    }

    if args.write {
        fs::write(&doc_path, &regenerated)
            .with_context(|| format!("writing {}", doc_path.display()))?;
        println!("docs/cli.md: Examples blocks regenerated from a real run.");
        Ok(())
    } else {
        print_diff(&original, &regenerated);
        bail!(
            "docs/cli.md's Examples blocks are stale relative to a real `umbod` run; \
             re-run with --write to regenerate, or inspect the diff above."
        );
    }
}

// ---------------------------------------------------------------------------
// CLI args
// ---------------------------------------------------------------------------

struct CliArgs {
    /// `true` for `--write`; `false` (the safe default) for `--check`.
    write: bool,
    /// `--bin <path>`, if given.
    bin: Option<String>,
}

impl CliArgs {
    fn parse<I: Iterator<Item = String>>(mut iter: I) -> Result<Self> {
        let mut write = false;
        let mut checked = false;
        let mut bin = None;
        while let Some(arg) = iter.next() {
            match arg.as_str() {
                "--write" => write = true,
                "--check" => checked = true,
                "--bin" => {
                    let path = iter
                        .next()
                        .ok_or_else(|| anyhow!("--bin requires a path argument"))?;
                    bin = Some(path);
                }
                other => bail!("unrecognized argument: {other} (expected --write, --check, or --bin <path>)"),
            }
        }
        if write && checked {
            bail!("--write and --check are mutually exclusive");
        }
        Ok(Self { write, bin })
    }
}

/// Compile-time crate root — the anchor for every path this generator
/// resolves, so behavior is identical regardless of the caller's cwd.
fn manifest_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

/// Resolve the `umbod` binary path: `--bin <path>` if given (relative to
/// the invoking process's cwd, ordinary relative-path semantics), else
/// `target/release/umbod` anchored at `CARGO_MANIFEST_DIR`.
fn resolve_bin(given: Option<&str>) -> Result<PathBuf> {
    match given {
        Some(p) => {
            let path = PathBuf::from(p);
            if path.is_absolute() {
                Ok(path)
            } else {
                Ok(env::current_dir().context("reading current directory")?.join(path))
            }
        }
        None => Ok(manifest_dir().join("target/release/umbod")),
    }
}

/// Fail loudly (per the task contract) rather than let a missing/stale
/// binary produce a confusing downstream error from the first `umbod`
/// invocation.
fn check_bin_executable(bin: &Path) -> Result<()> {
    let meta = fs::metadata(bin).with_context(|| {
        format!(
            "umbod binary not found at {}. Run `cargo build --release` first \
             (or pass --bin <path> to point at a different build).",
            bin.display()
        )
    })?;
    // INDEX: mode() returns the full st_mode word; masking with 0o111
    // (the three executable bits) is the standard POSIX executable
    // check, not an out-of-bounds concern.
    if meta.permissions().mode() & 0o111 == 0 {
        bail!(
            "umbod binary at {} is not executable. Run `cargo build --release` \
             (or check the --bin path).",
            bin.display()
        );
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Sandbox: a throwaway git2 repo the whole capture session runs inside
// ---------------------------------------------------------------------------

struct Captured {
    stdout: String,
    stderr: String,
    exit_code: i32,
}

struct Sandbox {
    /// Kept alive for the sandbox's lifetime; dropping it removes the
    /// tempdir. Never read directly — `dir` is the path to use.
    _tmp: TempDir,
    /// Kept alive for the sandbox's lifetime, exactly like `_tmp` above;
    /// dropping it removes the config tempdir. Never read directly —
    /// `config_dir` is the path to use. Deliberately a SEPARATE `TempDir`
    /// from `_tmp`/`dir` (not a subdirectory of the git sandbox), so
    /// `UMBOD_CONFIG_DIR`'s contents can never be walked as a candidate
    /// directory by a `discover` capture against `dir`.
    _config_tmp: TempDir,
    dir: PathBuf,
    /// `UMBOD_CONFIG_DIR` for every `umbod` invocation in this session —
    /// see [`Sandbox::run`] and the module header's determinism-contract
    /// bullet on config isolation.
    config_dir: PathBuf,
    bin: PathBuf,
    /// Every absolute-path prefix that must be normalized away (the
    /// sandbox root as given by `TempDir`, and its canonicalized form —
    /// see the module header's normalization list, item 1).
    root_prefixes: Vec<String>,
}

impl Sandbox {
    fn new(bin: PathBuf) -> Result<Self> {
        let tmp = TempDir::new().context("creating sandbox tempdir")?;
        let dir = tmp.path().to_path_buf();
        let config_tmp = TempDir::new().context("creating sandbox config tempdir")?;
        let config_dir = config_tmp.path().to_path_buf();

        let mut opts = RepositoryInitOptions::new();
        opts.initial_head("refs/heads/main");
        let repo = Repository::init_opts(&dir, &opts).context("git2 init sandbox repo")?;
        {
            let mut cfg = repo.config().context("opening sandbox repo config")?;
            cfg.set_str("user.name", "umbod-docgen")?;
            cfg.set_str("user.email", "umbod-docgen@invalid.local")?;
        }
        fs::write(dir.join("README.md"), "# seed\n").context("writing seed README")?;
        {
            let mut index = repo.index().context("opening sandbox index")?;
            index.add_path(Path::new("README.md"))?;
            index.write()?;
            let tree_oid = index.write_tree()?;
            let tree = repo.find_tree(tree_oid)?;
            let sig = Signature::now("umbod-docgen", "umbod-docgen@invalid.local")?;
            repo.commit(Some("HEAD"), &sig, &sig, "seed", &tree, &[])
                .context("seed commit")?;
        }

        let raw = dir.display().to_string();
        let canon = dir
            .canonicalize()
            .map(|p| p.display().to_string())
            .unwrap_or_else(|_| raw.clone());
        // Every captured absolute path is `<root>/__threads__/...` (or
        // `__reports__/...`) — i.e. root, then a path separator, then
        // the project-relative tail. Stripping `<root>` alone would
        // leave that joining `/` behind (`/__threads__/...`); folding
        // the separator into the prefix removes it cleanly.
        let mut root_prefixes = vec![format!("{raw}/"), format!("{canon}/")];
        root_prefixes.sort_by_key(|s| std::cmp::Reverse(s.len()));
        root_prefixes.dedup();

        Ok(Self {
            _tmp: tmp,
            _config_tmp: config_tmp,
            dir,
            config_dir,
            bin,
            root_prefixes,
        })
    }

    /// Run `umbod <args>` with `--no-color` prepended, `NO_COLOR=1` set,
    /// and `UMBOD_CONFIG_DIR` pinned to this session's disposable config
    /// tempdir, from the sandbox directory. Never panics on a nonzero
    /// exit — callers decide what a given exit code means (mirrors
    /// lib.sh's `_run_umbod_raw`).
    fn run(&self, args: &[&str]) -> Captured {
        let mut cmd = Command::new(&self.bin);
        cmd.current_dir(&self.dir);
        cmd.env("NO_COLOR", "1");
        cmd.env("UMBOD_CONFIG_DIR", &self.config_dir);
        cmd.arg("--no-color");
        cmd.args(args);
        let output = cmd.output().expect("spawn umbod binary");
        Captured {
            stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
            stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
            // CAST: process exit codes are documented as fitting `1..=15`
            // (docs/cli.md §3); `code()` returns `Option<i32>`, and
            // `unwrap_or(-1)` is not a cast at all — no truncation risk.
            exit_code: output.status.code().unwrap_or(-1),
        }
    }

    /// Run `umbod <args>`, asserting success. Panics with the full
    /// stdout+stderr on an unexpected failure — a silently-swallowed
    /// error here would mean capturing a failure transcript as if it
    /// were a documented success example.
    fn run_ok(&self, args: &[&str]) -> Captured {
        let c = self.run(args);
        if c.exit_code != 0 {
            panic!(
                "expected success for `umbod {}`, got exit {}\nstdout: {}\nstderr: {}",
                args.join(" "),
                c.exit_code,
                c.stdout,
                c.stderr
            );
        }
        c
    }

    /// Run `umbod <args>`, asserting the given nonzero exit code. Used
    /// for the two documented refusal examples (`reopen` without
    /// `--confirm`, an ambiguous `-t` pattern on `answer`).
    fn run_expect_exit(&self, args: &[&str], expected: i32) -> Captured {
        let c = self.run(args);
        if c.exit_code != expected {
            panic!(
                "expected exit {expected} for `umbod {}`, got {}\nstdout: {}\nstderr: {}",
                args.join(" "),
                c.exit_code,
                c.stdout,
                c.stderr
            );
        }
        c
    }

    fn path(&self, rel: &str) -> PathBuf {
        self.dir.join(rel)
    }

    fn write_file(&self, rel: &str, content: &str) -> Result<()> {
        let p = self.path(rel);
        if let Some(parent) = p.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(&p, content).with_context(|| format!("writing {}", p.display()))
    }

    fn read_file(&self, rel: &str) -> Result<String> {
        fs::read_to_string(self.path(rel)).with_context(|| format!("reading {rel}"))
    }

    /// Make `rel` writable (`begin-cycle` seeds `WORKLOG.md` read-only,
    /// 0444, per protocol) and append `text`.
    fn append_worklog(&self, rel: &str, text: &str) -> Result<()> {
        let p = self.path(rel);
        let mut perms = fs::metadata(&p)?.permissions();
        perms.set_mode(0o644);
        fs::set_permissions(&p, perms)?;
        let mut current = fs::read_to_string(&p)?;
        current.push_str(text);
        fs::write(&p, current)?;
        Ok(())
    }

    /// Stage exactly `paths` and commit them as the throwaway sandbox
    /// identity — standing in for the agent's own intra-cycle commit
    /// (mirrors `tests/e2e/06_questions_answer_dismiss.sh`'s manual
    /// mid-cycle commit) or for a directly-authored fixture edit (the
    /// `grant-2026-jst` schema-violation demo). Always via `git2` —
    /// never `git commit`, so `umbod init`'s pre-commit hook (which
    /// `exec`s `umbod validate` by relying on `umbod` being on `PATH`)
    /// never fires here, matching lib.sh's own reasoning for exactly
    /// this call shape.
    fn commit_paths(&self, paths: &[&str], message: &str) -> Result<()> {
        let repo = Repository::open(&self.dir)?;
        let mut index = repo.index()?;
        for p in paths {
            index.add_path(Path::new(p))?;
        }
        index.write()?;
        let tree_oid = index.write_tree()?;
        let tree = repo.find_tree(tree_oid)?;
        let sig = Signature::now("umbod-docgen", "umbod-docgen@invalid.local")?;
        let parent = repo.head()?.peel_to_commit()?;
        repo.commit(Some("HEAD"), &sig, &sig, message, &tree, &[&parent])?;
        Ok(())
    }

    /// Check out an existing local branch by name (`"main"` or
    /// `"topic/<slug>"`), standing in for "the runtime emulates this
    /// checkout step before spawning a cycle agent" — the same
    /// convention `tests/e2e/02_full_cycle.sh` and
    /// `tests/precommit_e2e.rs`'s `setup_initialised` fixture document.
    /// Always via `git2`, never `git checkout`.
    fn checkout_branch(&self, branch: &str) -> Result<()> {
        let repo = Repository::open(&self.dir)?;
        let obj = repo.revparse_single(&format!("refs/heads/{branch}"))?;
        repo.checkout_tree(&obj, None)?;
        repo.set_head(&format!("refs/heads/{branch}"))?;
        Ok(())
    }

    /// Sleep just past one wall-clock second.
    ///
    /// `umbod show`'s "Recent commits" section (captured for the `show`
    /// example) walks the real commit graph and displays the most
    /// recent entries. `git2::Signature::now()` timestamps have 1-second
    /// resolution, and this generator drives dozens of commit-producing
    /// `umbod` invocations back-to-back in well under a second of real
    /// time — verified empirically: two separate `--write` runs produced
    /// two DIFFERENT orderings of the same ten commits, because ties
    /// among same-second commits are broken by OID (which differs every
    /// run) rather than by anything stable. Spacing every commit-
    /// producing step by just over a second gives every commit a
    /// distinct, strictly increasing timestamp, which is what makes the
    /// walk order reproducible run over run — the whole point of
    /// `--check`. Called after every command that creates a commit, up
    /// through the last commit visible in the `show` capture's window;
    /// commands that only write a working-tree file (`ask`, `inbox`,
    /// `answer`) never call this.
    fn settle(&self) {
        std::thread::sleep(Duration::from_millis(1100));
    }

    /// Apply the five normalization substitutions documented in the
    /// module header, in the documented order.
    fn normalize(&self, text: &str) -> String {
        let mut s = text.to_owned();
        // 1. Sandbox project-root absolute path -> project-relative.
        for prefix in &self.root_prefixes {
            s = s.replace(prefix.as_str(), "");
        }
        // 2. RFC-3339 timestamps -> <timestamp> (before the bare-date pass).
        let re_ts = Regex::new(r"\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}(\.\d+)?(Z|[+-]\d{2}:\d{2})")
            .expect("static regex");
        s = re_ts.replace_all(&s, "<timestamp>").into_owned();
        // 3. Git object ids (7 or 40 lowercase hex chars) -> <sha>.
        let re_sha40 = Regex::new(r"\b[0-9a-f]{40}\b").expect("static regex");
        s = re_sha40.replace_all(&s, "<sha>").into_owned();
        let re_sha7 = Regex::new(r"\b[0-9a-f]{7}\b").expect("static regex");
        s = re_sha7.replace_all(&s, "<sha>").into_owned();
        // 4. Bare ISO dates -> <date>.
        let re_date = Regex::new(r"\b\d{4}-\d{2}-\d{2}\b").expect("static regex");
        s = re_date.replace_all(&s, "<date>").into_owned();
        // 5. Trailing whitespace, per line -> stripped. `status`'s table
        // (and every other `Block::Table` render) right-pads its FINAL
        // column to the table's computed width (`src/ux/render/human.rs`
        // around the column-join logic), so real captured rows carry
        // invisible trailing spaces. That padding is non-semantic (a
        // terminal renders it identically either way) and is a `--check`
        // time bomb: the first editor or formatter that strips trailing
        // whitespace from `docs/cli.md` would otherwise permanently break
        // the gate. Column alignment survives this strip intact because
        // the GAP between two columns comes from the left-justify padding
        // of the earlier columns and the leading characters of the next
        // column — never from trailing padding after the last column on
        // a line — so only bytes with zero visual meaning are removed.
        // Leading and interior whitespace (indentation, inter-column
        // gaps) are untouched.
        s = s.lines().map(str::trim_end).collect::<Vec<_>>().join("\n");
        s
    }
}

// ---------------------------------------------------------------------------
// Block building
// ---------------------------------------------------------------------------

/// Accumulates one section's `**Examples**:` block as an ORDERED list of
/// individual `$ umbod …` + real-output records (`records`, exposed
/// directly — every caller in `build_examples` reads it after filling a
/// `Block`, never `Block` itself). Each record is one self-contained run;
/// keeping them separate (rather than pre-joining into one block string)
/// is what lets [`rewrite_examples`] substitute runs one at a time and
/// leave any hand-authored prose interleaved between them untouched — see
/// that function's doc comment.
#[derive(Default)]
struct Block {
    records: Vec<String>,
}

impl Block {
    /// Record one invocation with its (already-normalized) stdout.
    fn stdout(&mut self, invocation: &str, output: &str) -> &mut Self {
        self.push_record(invocation, output);
        self
    }

    /// Record one invocation with its (already-normalized) stderr —
    /// used only for the documented refusal examples.
    fn stderr(&mut self, invocation: &str, output: &str) -> &mut Self {
        self.push_record(invocation, output);
        self
    }

    fn push_record(&mut self, invocation: &str, output: &str) {
        let mut s = format!("    $ umbod {invocation}\n");
        for line in output.lines() {
            if line.is_empty() {
                s.push('\n');
            } else {
                s.push_str("    ");
                s.push_str(line);
                s.push('\n');
            }
        }
        while s.ends_with('\n') {
            // BORROW: pop() on a String is a char-level mutation, not a
            // borrow, but the trailing-newline trim below reads via
            // ends_with on the owned buffer we already hold.
            s.pop();
        }
        self.records.push(s);
    }
}

/// Format an argv for display as `$ umbod …`, quoting any argument that
/// contains whitespace (free-text question/answer bodies) the way a
/// human would type it at a shell.
fn display_argv(args: &[&str]) -> String {
    args.iter()
        .map(|a| {
            if a.contains(' ') {
                format!("\"{a}\"")
            } else {
                (*a).to_owned()
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

// ---------------------------------------------------------------------------
// The driven session
// ---------------------------------------------------------------------------

/// Drive the full documented command surface against one sandbox and
/// return the regenerated block content for every command this
/// generator captures (every documented command except `doctor` — see
/// the module header's "Known, deliberate exception").
fn build_examples(bin: &Path) -> Result<BTreeMap<&'static str, Vec<String>>> {
    let sb = Sandbox::new(bin.to_path_buf())?;
    let mut out: BTreeMap<&'static str, Vec<String>> = BTreeMap::new();
    let n = |s: &Sandbox, t: &str| s.normalize(t);

    // --- init ---------------------------------------------------------
    let c = sb.run_ok(&["init", "crp-structure-function"]);
    sb.settle();
    let mut b = Block::default();
    b.stdout("init crp-structure-function", &n(&sb, &c.stdout));
    out.insert("init", b.records);

    // --- PI lifecycle walkthrough on crp-structure-function -----------
    // Every step here commits, so each is followed by `sb.settle()` —
    // see that method's doc comment for why (commit-timestamp ties
    // make `show`'s "Recent commits" window order-unstable otherwise).
    let ack1 = sb.run_ok(&["ack", "crp-structure-function"]);
    sb.settle();
    let pri = sb.run_ok(&["priority", "crp-structure-function", "high"]);
    sb.settle();
    let pause = sb.run_ok(&["pause", "crp-structure-function"]);
    sb.settle();
    let resume = sb.run_ok(&["resume", "crp-structure-function"]);
    sb.settle();
    let close = sb.run_ok(&["close", "crp-structure-function"]);
    sb.settle();
    let reopen_ok = sb.run_ok(&["reopen", "crp-structure-function", "--confirm"]);
    sb.settle();
    // `reopen` without `--confirm` now refuses via
    // `UmbodError::Refused` (`src/commands/pi/reopen.rs`), correctly
    // mapping to `E_REFUSED` (exit 7) — the `--confirm` gate runs
    // before the FSM check, so this refuses regardless of the topic's
    // current state and needs no state setup of its own. No commit is
    // produced on this path, so no `sb.settle()` follows, same as the
    // `answer` ambiguous-pattern refusal below.
    let reopen_refused = sb.run_expect_exit(&["reopen", "crp-structure-function"], 7);

    let mut b = Block::default();
    b.stdout("ack crp-structure-function", &n(&sb, &ack1.stdout));
    out.insert("ack", b.records);

    let mut b = Block::default();
    b.stdout("priority crp-structure-function high", &n(&sb, &pri.stdout));
    out.insert("priority", b.records);

    let mut b = Block::default();
    b.stdout("pause crp-structure-function", &n(&sb, &pause.stdout));
    out.insert("pause", b.records);

    let mut b = Block::default();
    b.stdout("resume crp-structure-function", &n(&sb, &resume.stdout));
    out.insert("resume", b.records);

    let mut b = Block::default();
    b.stdout("close crp-structure-function", &n(&sb, &close.stdout));
    out.insert("close", b.records);

    let mut b = Block::default();
    b.stdout(
        "reopen crp-structure-function --confirm",
        &n(&sb, &reopen_ok.stdout),
    );
    b.stderr(
        "reopen crp-structure-function",
        &n(&sb, reopen_refused.stderr.trim_end()),
    );
    out.insert("reopen", b.records);

    // --- inbox + ack, then the worker's cycle-000 ----------------------
    let inbox_new_argv = [
        "inbox",
        "-t",
        "crp-structure-function",
        "please prioritise the migration path",
    ];
    let inbox_new = sb.run_ok(&inbox_new_argv);

    // Three more INBOX entries, undocumented on their own — these exist
    // purely to give `inbox-ack` (below) four REAL items so it can
    // demonstrate BOTH accepted `--items` syntaxes (space-separated and
    // comma-separated) as two genuine drains instead of one.
    for text in [
        "context: the migration touches the auth service too",
        "context: coordinate with the platform team before cutover",
        "context: freeze window starts next Friday",
    ] {
        sb.run_ok(&["inbox", "-t", "crp-structure-function", text]);
    }

    // The three edit modes. `--add` and `--replace` touch entries the
    // ack below drains; `--remove` deletes a fifth, throwaway entry so
    // exactly four remain for `inbox-ack`.
    sb.run_ok(&["inbox", "-t", "crp-structure-function", "scratch note, removed below"]);
    let inbox_add_argv = [
        "inbox",
        "-t",
        "crp-structure-function",
        "-i",
        "N-1",
        "--add",
        "start with the read path",
    ];
    let inbox_add = sb.run_ok(&inbox_add_argv);
    let inbox_replace_argv = [
        "inbox",
        "-t",
        "crp-structure-function",
        "-i",
        "N-4",
        "--replace",
        "context: freeze window starts the Friday after next",
    ];
    let inbox_replace = sb.run_ok(&inbox_replace_argv);
    let inbox_remove_argv = ["inbox", "-t", "crp-structure-function", "-i", "N-5", "--remove"];
    let inbox_remove = sb.run_ok(&inbox_remove_argv);

    let mut b = Block::default();
    b.stdout(&display_argv(&inbox_new_argv), &n(&sb, &inbox_new.stdout));
    b.stdout(&display_argv(&inbox_add_argv), &n(&sb, &inbox_add.stdout));
    b.stdout(&display_argv(&inbox_replace_argv), &n(&sb, &inbox_replace.stdout));
    b.stdout(&display_argv(&inbox_remove_argv), &n(&sb, &inbox_remove.stdout));
    out.insert("inbox", b.records);

    sb.run_ok(&["ack", "crp-structure-function"]);
    sb.settle();

    sb.checkout_branch("topic/crp-structure-function")?;
    let begin0 = sb.run_ok(&["begin-cycle", "crp-structure-function"]);
    sb.settle();
    let mut b = Block::default();
    b.stdout("begin-cycle crp-structure-function", &n(&sb, &begin0.stdout));
    out.insert("begin-cycle", b.records);

    let show_json = sb.run_ok(&["show", "crp-structure-function", "--json"]);
    let show_view: Value = serde_json::from_str(&show_json.stdout).context("parsing show --json")?;
    let inbox_ids: Vec<String> = show_view["inbox"]
        .as_array()
        .ok_or_else(|| anyhow!("show --json: expected inbox to be an array"))?
        .iter()
        .map(|item| {
            item["id"]
                .as_str()
                .ok_or_else(|| anyhow!("show --json: expected inbox[].id"))
                .map(str::to_owned)
        })
        .collect::<Result<Vec<String>>>()?;
    // INDEX: five `inbox` adds minus one `--remove` leave exactly four
    // entries above, so `inbox_ids` always has (at least) 4 elements here.
    let [id1, id2, id3, id4] = [
        inbox_ids[0].as_str(),
        inbox_ids[1].as_str(),
        inbox_ids[2].as_str(),
        inbox_ids[3].as_str(),
    ];

    // Two REAL drains, one per accepted `--items` syntax: space-separated
    // (the LLM-friendly shape, `--items id1 id2`) and comma-separated
    // (the legacy shape, a single `id3,id4` argv value) — both need to be
    // documented since both are part of the real CLI contract, not just
    // one arbitrarily kept over the other.
    let inbox_ack_space = sb.run_ok(&["inbox-ack", "crp-structure-function", "--items", id1, id2]);
    sb.settle();
    let comma_arg = format!("{id3},{id4}");
    let inbox_ack_comma = sb.run_ok(&["inbox-ack", "crp-structure-function", "--items", &comma_arg]);
    sb.settle();

    let mut b = Block::default();
    b.stdout(
        "inbox-ack crp-structure-function --items i1 i2",
        &n(&sb, &inbox_ack_space.stdout).replace(id1, "i1").replace(id2, "i2"),
    );
    b.stdout(
        "inbox-ack crp-structure-function --items i3,i4",
        &n(&sb, &inbox_ack_comma.stdout).replace(id3, "i3").replace(id4, "i4"),
    );
    out.insert("inbox-ack", b.records);

    // --- ask: create (soft), create (hard), create (inferred topic),
    //     revise, withdraw -------------------------------------------
    let ask1 = sb.run_ok(&[
        "ask",
        "-t",
        "crp-structure-function",
        "Concentration range for the binding assay?",
    ]);
    let ask2 = sb.run_ok(&[
        "ask",
        "-t",
        "crp-structure-function",
        "Is the disulfide pattern even correct?",
        "--hard",
    ]);
    let ask3 = sb.run_ok(&["ask", "another soft question mid-cycle"]);
    let ask_revise = sb.run_ok(&[
        "ask",
        "--revise",
        "-i",
        "Q-002",
        "Revised: does the disulfide pattern match the canonical knot motif?",
    ]);
    let ask_withdraw = sb.run_ok(&["ask", "--withdraw", "-i", "Q-002"]);

    let mut b = Block::default();
    b.stdout(
        "ask -t crp-structure-function \"Concentration range for the binding assay?\"",
        &n(&sb, &ask1.stdout),
    );
    b.stdout(
        "ask -t crp-structure-function \"Is the disulfide pattern even correct?\" --hard",
        &n(&sb, &ask2.stdout),
    );
    b.stdout(
        "ask \"another soft question mid-cycle\"",
        &n(&sb, &ask3.stdout),
    );
    b.stdout(
        "ask --revise -i Q-002 \"Revised: does the disulfide pattern match the canonical knot motif?\"",
        &n(&sb, &ask_revise.stdout),
    );
    b.stdout("ask --withdraw -i Q-002", &n(&sb, &ask_withdraw.stdout));
    out.insert("ask", b.records);

    // --- author the cycle, file the report artifact, commit, finish ---
    sb.write_file(
        "__reports__/crp-structure-function/r01-knowledge.md",
        "# r01 - knowledge - disulfide pattern survey\n\n\
         Findings on the inhibitor-cystine-knot disulfide pattern for\n\
         crp-structure-function.\n",
    )?;
    sb.append_worklog(
        "__threads__/crp-structure-function/cycles/cycle-000/WORKLOG.md",
        "\n- investigated the disulfide pattern; filed report r01\n",
    )?;
    sb.commit_paths(
        &[
            "__reports__/crp-structure-function/r01-knowledge.md",
            "__threads__/crp-structure-function/QUESTIONS.md",
        ],
        "docs(crp-structure-function): file r01 knowledge report; record Q-001..Q-003",
    )?;
    sb.settle();

    let finish0 = sb.run_ok(&[
        "finish-cycle",
        "crp-structure-function",
        "--outcome",
        "open",
        "--next-decision",
        "scan literature for canonical knot variants",
        "--artifacts",
        "__reports__/crp-structure-function/r01-knowledge.md",
    ]);
    let mut b = Block::default();
    b.stdout(
        "finish-cycle crp-structure-function \\\n        --outcome open \\\n        \
         --next-decision \"scan literature for canonical knot variants\" \\\n        \
         --artifacts __reports__/crp-structure-function/r01-knowledge.md",
        &n(&sb, &finish0.stdout),
    );
    out.insert("finish-cycle", b.records);
    sb.settle();

    // --- diff (cycle-000 snapshot vs. the now-current working tree) ---
    let diff0 = sb.run_ok(&["diff", "crp-structure-function", "--from", "0"]);
    let mut b = Block::default();
    b.stdout(
        "diff crp-structure-function --from 0",
        &n(&sb, &diff0.stdout),
    );
    out.insert("diff", b.records);

    // --- log (index + single-cycle render) -----------------------------
    let log_idx = sb.run_ok(&["log", "crp-structure-function"]);
    let log_one = sb.run_ok(&["log", "crp-structure-function", "--cycle", "0"]);
    let mut b = Block::default();
    b.stdout("log crp-structure-function", &n(&sb, &log_idx.stdout));
    b.stdout(
        "log crp-structure-function --cycle 0",
        &n(&sb, &log_one.stdout),
    );
    out.insert("log", b.records);

    // --- search-reports (self-written __reports__/ fixture, filed above) ---
    let sr = sb.run_ok(&["search-reports", "disulfide", "--topic", "crp-structure-function"]);
    let mut b = Block::default();
    b.stdout(
        "search-reports disulfide --topic crp-structure-function",
        &n(&sb, &sr.stdout),
    );
    out.insert("search-reports", b.records);

    // --- PI acks the finished cycle, then a second cycle is opened and
    //     aborted (crash-recovery demo) — still single-topic, so no
    //     other topic's branch staleness can leak in (see the checkout
    //     ordering rationale near the end of this function) -----------
    sb.run_ok(&["ack", "crp-structure-function"]);
    sb.settle();
    sb.checkout_branch("topic/crp-structure-function")?;
    let begin1 = sb.run_ok(&["begin-cycle", "crp-structure-function"]);
    sb.settle();
    let _ = begin1; // manifest already demonstrated by cycle-000's capture above
    let abort1 = sb.run_ok(&["abort-cycle", "crp-structure-function"]);
    let mut b = Block::default();
    b.stdout(
        "abort-cycle crp-structure-function",
        &n(&sb, &abort1.stdout),
    );
    out.insert("abort-cycle", b.records);
    sb.checkout_branch("main")?;

    // --- the remaining topics are created ONLY now, after every
    //     checkout of topic/crp-structure-function is done. Checking
    //     out an old topic branch that was cut before these topics
    //     existed on `main` leaves their untracked `.umbod/` debris
    //     behind (git checkout only removes tracked paths), which
    //     trips `enumerate_topics`'s on-disk scan with a dangling
    //     `STATUS.md` read. Creating them after crp-structure-function's
    //     last checkout sidesteps that entirely — no topic branch other
    //     than crp-structure-function's is ever checked out in this
    //     session. -----------------------------------------------------
    sb.run_ok(&["init", "grant-2026-jst"]);
    sb.settle();
    sb.run_ok(&["init", "demo-topic"]);
    sb.settle();
    sb.run_ok(&["init", "demo-topic-two"]);
    sb.settle();
    sb.run_ok(&["ack", "demo-topic"]);
    sb.settle();
    sb.run_ok(&["ack", "demo-topic-two"]);
    sb.settle();

    // --- PI read: status / show / next --explain -----------------------
    // Captured with every topic schema-clean: `enumerate_topics` (which
    // backs `status`/`show`/`next`/`questions`/`ack`/...) fails HARD for
    // the whole project — not just the one offending topic — the moment
    // any topic's `STATUS.md` fails schema parsing (verified empirically:
    // `umbod status` with `grant-2026-jst` corrupted returns E_INTERNAL,
    // exit 15, for the ENTIRE command). `validate` is the one exception —
    // it is built to enumerate and report per-topic violations rather
    // than bail out — so the corruption below is scoped tightly around
    // just the validate capture and reverted immediately after.
    let status = sb.run_ok(&["status"]);
    let mut b = Block::default();
    b.stdout("status", &n(&sb, &status.stdout));
    out.insert("status", b.records);

    let show_human = sb.run_ok(&["show", "crp-structure-function"]);
    let mut b = Block::default();
    b.stdout(
        "show crp-structure-function",
        &n(&sb, &show_human.stdout),
    );
    out.insert("show", b.records);

    let next_explain = sb.run_ok(&["next", "--explain"]);
    let mut b = Block::default();
    b.stdout("next --explain", &n(&sb, &next_explain.stdout));
    out.insert("next", b.records);

    // --- validate: a real, currently-implemented schema
    //     violation (`StatusFrontmatterSchema`, "`stall_threshold` must
    //     be >= 1") — NOT the topic-field-mismatch check the previous
    //     hand-written doc described, which does not exist in
    //     `src/validate.rs` (see the finding in this generator's
    //     accompanying report). The corruption is a fixture this
    //     generator writes itself, committed via git2 (never a manual
    //     `git commit`), exactly like the report artifact above, and
    //     reverted the same way immediately after so every command run
    //     afterward sees a schema-clean project again.
    let status_path = "__threads__/grant-2026-jst/STATUS.md";
    let clean_status = sb.read_file(status_path)?;
    let corrupted = clean_status.replace("stall_threshold: 3", "stall_threshold: 0");
    sb.write_file(status_path, &corrupted)?;
    sb.commit_paths(
        &[status_path],
        "fixture: corrupt grant-2026-jst stall_threshold for validate demo",
    )?;
    sb.settle();

    let validate = sb.run_expect_exit(&["validate"], 1);
    let mut b = Block::default();
    b.stdout("validate", &n(&sb, &validate.stdout));
    out.insert("validate", b.records);

    sb.write_file(status_path, &clean_status)?;
    sb.commit_paths(
        &[status_path],
        "fixture: revert grant-2026-jst stall_threshold after validate demo",
    )?;
    sb.settle();

    // --- questions / answer, on demo-topic (+ demo-topic-two for the
    //     ambiguous-pattern refusal) --------------------------------
    sb.run_ok(&[
        "ask",
        "-t",
        "demo-topic",
        "Concentration range for the binding assay?",
    ]);
    sb.run_ok(&["ack", "demo-topic"]);
    let ans_fill = sb.run_ok(&[
        "answer",
        "-t",
        "demo-topic",
        "-i",
        "Q-001",
        "1 nM to 10 uM, log-spaced",
    ]);
    let ans_add = sb.run_ok(&[
        "answer",
        "-t",
        "demo-topic",
        "-i",
        "Q-001",
        "--add",
        "additionally verified against the 2024 reference panel",
    ]);
    let ans_replace = sb.run_ok(&[
        "answer",
        "-t",
        "demo-topic",
        "-i",
        "Q-001",
        "--replace",
        "0.5 nM to 10 uM, log-spaced (corrected lower bound)",
    ]);

    sb.run_ok(&["ask", "-t", "demo-topic", "Should we widen scope to mutants?"]);
    sb.run_ok(&["ack", "demo-topic"]);
    let ans_dismiss = sb.run_ok(&["answer", "-t", "demo-topic", "-i", "Q-002", "--dismiss"]);
    // Captured HERE, between dismiss and clear, while Q-002 is still
    // genuinely dismissed — this is the real capture backing the
    // `questions` section's "--full" card example (see below); clearing
    // first would leave nothing dismissed left to show a card for.
    let q_full = sb.run_ok(&[
        "questions",
        "--id",
        "Q-002",
        "-t",
        "demo-topic",
        "--status",
        "all",
        "--full",
    ]);
    let ans_clear = sb.run_ok(&["answer", "-t", "demo-topic", "-i", "Q-002", "--clear"]);

    // Q-003: a question that is BOTH answered AND dismissed at once, so
    // `--clear` removes the dismissal tombstone and REVEALS the
    // still-present answer underneath (`dismissed -> answered`, detail
    // "revealed existing answer: …") — genuinely distinct from Q-002's
    // `--clear` above (`dismissed -> open`, no prior answer to reveal).
    // Mirrors `tests/e2e/06_questions_answer_dismiss.sh`'s "gamma" Q-004
    // case, which exists precisely to exercise this composed-summary
    // path at the process boundary.
    // The fill + dismiss setup steps are driven but NOT documented as
    // their own examples — same convention the original doc used for
    // this exact case (only the final `--clear` result was shown; the
    // fill/dismiss that put the question into that state happened
    // off-camera).
    sb.run_ok(&["ask", "-t", "demo-topic", "Should the batch job alert on partial failures?"]);
    sb.run_ok(&["ack", "demo-topic"]);
    sb.run_ok(&[
        "answer",
        "-t",
        "demo-topic",
        "-i",
        "Q-003",
        "yes, page on-call above a 5 percent failure rate",
    ]);
    sb.run_ok(&[
        "answer",
        "-t",
        "demo-topic",
        "-i",
        "Q-003",
        "--dismiss",
        "superseded by the on-call paging policy already answered above",
    ]);
    let ans_q3_clear = sb.run_ok(&["answer", "-t", "demo-topic", "-i", "Q-003", "--clear"]);

    let mut b = Block::default();
    b.stdout(
        "answer -t demo-topic -i Q-001 \"1 nM to 10 uM, log-spaced\"",
        &n(&sb, &ans_fill.stdout),
    );
    b.stdout(
        "answer -t demo-topic -i Q-001 \"additionally verified against the 2024 reference panel\" --add",
        &n(&sb, &ans_add.stdout),
    );
    b.stdout(
        "answer -t demo-topic -i Q-001 \"0.5 nM to 10 uM, log-spaced (corrected lower bound)\" --replace",
        &n(&sb, &ans_replace.stdout),
    );
    b.stdout(
        "answer -t demo-topic -i Q-002 --dismiss",
        &n(&sb, &ans_dismiss.stdout),
    );
    b.stdout(
        "answer -t demo-topic -i Q-002 --clear",
        &n(&sb, &ans_clear.stdout),
    );
    b.stdout(
        "answer -t demo-topic -i Q-003 --clear",
        &n(&sb, &ans_q3_clear.stdout),
    );
    // Real, runnable command — no editorial annotation baked into the
    // `$ umbod …` line. The refusal is signalled by the real
    // `▏ error[E_REFUSED]: …` output line below, exactly like every
    // other example lets its output speak for itself.
    let ambiguous = sb.run_expect_exit(&["answer", "-t", "demo", "-i", "Q-001", "x"], 7);
    b.stderr("answer -t demo -i Q-001 x", &n(&sb, ambiguous.stderr.trim_end()));
    out.insert("answer", b.records);

    let q_digest = sb.run_ok(&["questions"]);
    let q_table = sb.run_ok(&["questions", "--status", "all"]);
    // Both scoped `-t demo-topic`, unlike the doc's original un-scoped
    // `-i Q-1` invocations — a deliberate, disclosed adaptation (see this
    // generator's accompanying report). `crp-structure-function` carries
    // its own permanently-open Q-001 (part of the already-verified
    // `show`/`diff`/`log`/`status` narrative elsewhere in this file, not
    // touched here), and the padding-hint candidate pool is cross-topic
    // whenever `-t` is absent (`src/commands/shared/questions.rs`,
    // `ids_ignoring_id_filter`) — verified empirically: un-scoped
    // `questions -i Q-1` fires the hint even under the DEFAULT (open-only)
    // status filter as soon as ANY topic anywhere has an open Q-001,
    // which would defeat the very contrast (silent vs. hinted) this pair
    // exists to demonstrate. Scoping to `-t demo-topic` isolates the
    // real mechanism the surrounding prose describes without disturbing
    // `crp-structure-function`'s open Q-001.
    let q_no_hint = sb.run_ok(&["questions", "-t", "demo-topic", "-i", "Q-1"]);
    let q_hint = sb.run_ok(&["questions", "-t", "demo-topic", "-i", "Q-1", "--status", "all"]);
    let mut b = Block::default();
    b.stdout("questions", &n(&sb, &q_digest.stdout));
    b.stdout("questions --status all", &n(&sb, &q_table.stdout));
    b.stdout(
        "questions --id Q-002 -t demo-topic --status all --full",
        &n(&sb, &q_full.stdout),
    );
    b.stdout("questions -t demo-topic -i Q-1", &n(&sb, &q_no_hint.stdout));
    b.stdout(
        "questions -t demo-topic -i Q-1 --status all",
        &n(&sb, &q_hint.stdout),
    );
    out.insert("questions", b.records);

    // --- project: list (empty) / --add preview / --add --confirm /
    //     list (populated) / show / --reassign --confirm / --remove
    //     --confirm --------------------------------------------------
    // Every registered path is relative-then-absolutized (mirrors real
    // usage: a caller types a short relative path, `ProjectRegistry::add`
    // absolutizes it against the sandbox's own cwd at add-time), so the
    // captured, rendered path always carries the sandbox root prefix
    // normalization item 1 strips back to a project-relative form.
    let proj_list_empty = sb.run_ok(&["project"]);
    let mut b = Block::default();
    b.stdout("project", &n(&sb, &proj_list_empty.stdout));
    out.insert("project_list_empty", b.records);

    // `project --add`/`--reassign` now require the target to already
    // look like a genuine umbod project (a `__threads__/` directory
    // under it) — see `crate::config::ProjectRegistry::add`/`reassign`
    // — so the fixture directory needs one, mirroring `discover`'s own
    // `scan-root/.../__threads__/.keep` fixtures below.
    sb.write_file("registered-projects/demo-project/__threads__/.keep", "")?;
    let proj_add_preview = sb.run_ok(&["project", "demo-project", "--add", "registered-projects/demo-project"]);
    let mut b = Block::default();
    b.stdout(
        "project demo-project --add registered-projects/demo-project",
        &n(&sb, &proj_add_preview.stdout),
    );
    out.insert("project_add_preview", b.records);

    let proj_add_confirm = sb.run_ok(&[
        "project",
        "demo-project",
        "--add",
        "registered-projects/demo-project",
        "--confirm",
    ]);
    let mut b = Block::default();
    b.stdout(
        "project demo-project --add registered-projects/demo-project --confirm",
        &n(&sb, &proj_add_confirm.stdout),
    );
    out.insert("project_add_confirm", b.records);

    let proj_list_populated = sb.run_ok(&["project"]);
    let mut b = Block::default();
    b.stdout("project", &n(&sb, &proj_list_populated.stdout));
    out.insert("project_list_populated", b.records);

    // `umbod list` — the cross-project dashboard — with `demo-project`
    // already registered above, so this Examples block captures a
    // populated (not empty) run, matching `project_list_populated`'s
    // own "at least one registered project" shape.
    let list_populated = sb.run_ok(&["list"]);
    let mut b = Block::default();
    b.stdout("list", &n(&sb, &list_populated.stdout));
    out.insert("list", b.records);

    let proj_show = sb.run_ok(&["project", "demo-project"]);
    let mut b = Block::default();
    b.stdout("project demo-project", &n(&sb, &proj_show.stdout));
    out.insert("project_show", b.records);

    sb.write_file("registered-projects/demo-project-moved/__threads__/.keep", "")?;
    let proj_reassign = sb.run_ok(&[
        "project",
        "demo-project",
        "--reassign",
        "registered-projects/demo-project-moved",
        "--confirm",
    ]);
    let mut b = Block::default();
    b.stdout(
        "project demo-project --reassign registered-projects/demo-project-moved --confirm",
        &n(&sb, &proj_reassign.stdout),
    );
    out.insert("project_reassign", b.records);

    let proj_remove = sb.run_ok(&["project", "demo-project", "--remove", "--confirm"]);
    let mut b = Block::default();
    b.stdout(
        "project demo-project --remove --confirm",
        &n(&sb, &proj_remove.stdout),
    );
    out.insert("project_remove", b.records);

    // Fold the whole `project` walkthrough into ONE Examples block, in
    // narrative order — mirrors how `ask`/`inbox-ack`/`answer` above
    // fold their own multi-step walkthroughs into one ordered `Block`.
    let project_records: Vec<String> = [
        "project_list_empty",
        "project_add_preview",
        "project_add_confirm",
        "project_list_populated",
        "project_show",
        "project_reassign",
        "project_remove",
    ]
    .iter()
    .flat_map(|k| out.remove(*k).expect("just inserted"))
    .collect();
    out.insert("project", project_records);

    // --- discover: non-recursive (finds only the immediate-child
    //     candidate) / --recursive (also finds the nested one) /
    //     --recursive --confirm (registers both) ----------------------
    // `scan-root` itself is deliberately NOT an umbod project (no
    // `__threads__` directly under it) — only its descendants are — so
    // the candidate table never has to carry the sandbox's own randomly-
    // named tempdir root as a row (see this file's module docs on the
    // config-dir tempdir for the same "never let a randomly-named tempdir
    // leak into captured output" concern).
    sb.write_file("scan-root/demo-project-alpha/__threads__/.keep", "")?;
    sb.write_file("scan-root/nested/demo-project-beta/__threads__/.keep", "")?;

    let disc_shallow = sb.run_ok(&["discover", "scan-root"]);
    let mut b = Block::default();
    b.stdout("discover scan-root", &n(&sb, &disc_shallow.stdout));
    out.insert("discover_shallow", b.records);

    let disc_recursive = sb.run_ok(&["discover", "scan-root", "--recursive"]);
    let mut b = Block::default();
    b.stdout(
        "discover scan-root --recursive",
        &n(&sb, &disc_recursive.stdout),
    );
    out.insert("discover_recursive", b.records);

    let disc_confirm = sb.run_ok(&["discover", "scan-root", "--recursive", "--confirm"]);
    let mut b = Block::default();
    b.stdout(
        "discover scan-root --recursive --confirm",
        &n(&sb, &disc_confirm.stdout),
    );
    out.insert("discover_confirm", b.records);

    let discover_records: Vec<String> = ["discover_shallow", "discover_recursive", "discover_confirm"]
        .iter()
        .flat_map(|k| out.remove(*k).expect("just inserted"))
        .collect();
    out.insert("discover", discover_records);

    Ok(out)
}

// ---------------------------------------------------------------------------
// Doc rewriting
// ---------------------------------------------------------------------------

/// Re-express `original` with every `### `umbod <cmd>`` section's
/// `**Examples**:` block regenerated from the real captures in `blocks`,
/// when an entry exists for that command. A command with no entry
/// (currently only `doctor` — see the module header) is left
/// byte-for-byte untouched. Nothing outside an `**Examples**:` span is
/// ever touched: not prose, not tables, not `**Flags**`/`**Exit
/// codes**` sections, not headings.
///
/// Within a span, regeneration is run-by-run, not whole-block: see the
/// module header's "Prose interleaved inside an Examples block" section
/// for why (a wholesale replace once destroyed a hand-authored paragraph
/// in the `questions` section). [`segment_span`] tells apart indented
/// `$ umbod …`-run content from column-0 prose/spacing; runs are
/// substituted 1:1 against `blocks[cmd]` IN ORDER via
/// [`substitute_runs`], and prose is copied through unchanged. That
/// substitution only fires when the span's existing run count equals
/// `blocks[cmd].len()` — when a section's run count needs to change
/// (an example added or dropped) and the span also contains non-blank
/// prose, this function refuses (`bail!`) rather than guess which prose
/// paragraph a shifted run count still belongs next to. A span with no
/// prose at all tolerates a run-count change freely (whole-span
/// replace), since there is nothing to lose.
fn rewrite_examples(original: &str, blocks: &BTreeMap<&str, Vec<String>>) -> Result<String> {
    let heading_re = Regex::new(r"^### `umbod ([a-z][a-z-]*)`").expect("static regex");
    let lines: Vec<&str> = original.lines().collect();
    let mut out = String::new();
    let mut current_cmd: Option<String> = None;
    let mut i = 0usize;
    while i < lines.len() {
        let line = lines[i];
        if let Some(caps) = heading_re.captures(line) {
            // INDEX: capture group 1 always exists when the regex
            // matches at all (it is not optional in the pattern), so
            // `&caps[1]` cannot panic here.
            current_cmd = Some(caps[1].to_owned());
        }
        if line.trim() == "**Examples**:" {
            out.push_str(line);
            out.push('\n');
            i += 1;
            let start = i;
            let mut end = lines.len();
            for (j, candidate) in lines.iter().enumerate().skip(start) {
                // NOTE: the boundary check for a horizontal rule is
                // `candidate == "---"` (column 0, no `.trim()`) — real
                // top-level `---` separators in this doc are never
                // indented, but captured command output legitimately
                // contains indented `    ---` lines (YAML frontmatter
                // delimiters inside a HANDOFF.md dump, e.g. the `log`
                // and `show` examples). Trimming before comparing would
                // match those too and truncate the block early — verified
                // empirically: two consecutive `--write` runs kept
                // appending another copy of `log`'s HANDOFF/WORKLOG dump
                // because each run mis-detected the block's end at the
                // frontmatter's own `---` line and left the real
                // remainder behind as untouched trailing prose.
                if candidate.starts_with("**See also**")
                    || candidate.starts_with("### ")
                    || candidate.starts_with("## ")
                    || *candidate == "---"
                {
                    end = j;
                    break;
                }
            }
            let cmd = current_cmd
                .clone()
                .ok_or_else(|| anyhow!("found **Examples**: before any `### `umbod ...`` heading"))?;
            let span = &lines[start..end];
            match blocks.get(cmd.as_str()) {
                Some(fresh_runs) => {
                    let segments = segment_span(span);
                    let existing_run_count: usize = segments
                        .iter()
                        .map(|s| match s {
                            Segment::Runs(n) => *n,
                            Segment::Verbatim(_) => 0,
                        })
                        .sum();
                    if existing_run_count == fresh_runs.len() {
                        substitute_runs(&segments, fresh_runs, &mut out);
                    } else {
                        let has_prose = segments.iter().any(|s| match s {
                            Segment::Verbatim(vlines) => vlines.iter().any(|l| !l.is_empty()),
                            Segment::Runs(_) => false,
                        });
                        if has_prose {
                            bail!(
                                "cmd `{cmd}`: freshly captured run count ({}) differs from \
                                 the doc's existing run count ({existing_run_count}), AND the \
                                 existing **Examples** block contains non-blank prose outside \
                                 any `$ umbod` run. Refusing to blow the whole block away and \
                                 silently destroy that prose — reconcile the run counts (match \
                                 the number of examples `build_examples` captures to the number \
                                 already documented, or vice versa) instead.",
                                fresh_runs.len()
                            );
                        }
                        // No prose to lose: a plain whole-span replace is safe.
                        out.push('\n');
                        out.push_str(&fresh_runs.join("\n\n"));
                        out.push_str("\n\n");
                    }
                }
                None => {
                    // Untouched command (doctor): reproduce the original
                    // span verbatim, including its original blank-line
                    // shape, so this branch is a true no-op.
                    for l in span {
                        out.push_str(l);
                        out.push('\n');
                    }
                }
            }
            i = end;
            continue;
        }
        out.push_str(line);
        out.push('\n');
        i += 1;
    }
    Ok(out)
}

/// One homogeneous stretch of an `**Examples**:` span: either verbatim
/// prose/spacing (`Verbatim`, copied through byte-for-byte and never
/// regenerated) or an indented Markdown code-block island holding some
/// number of `$ umbod …` runs (`Runs`, regenerated one run at a time by
/// [`substitute_runs`]). See [`segment_span`] for how a span is split
/// into these.
enum Segment<'a> {
    Verbatim(&'a [&'a str]),
    Runs(usize),
}

/// Split `span` (the lines strictly between `**Examples**:` and the next
/// section boundary) into [`Segment`]s.
///
/// A line is part of an indented code block ("in code") if it starts
/// with the 4-space Markdown indent, or if it is blank AND the next
/// non-blank line is itself indented — this is CommonMark's own rule for
/// indented code blocks (interior blank lines stay part of the block;
/// blank lines before it, or trailing ones before a following paragraph,
/// do not). Getting this right is what lets a multi-section command's
/// output (e.g. `show`, whose sections are separated by genuinely blank
/// lines) survive as ONE run instead of being shattered at every blank
/// line. Everything not classified as code is `Verbatim` prose/spacing,
/// copied through unchanged by the caller.
///
/// Within a maximal code stretch, the number of `Runs` is the count of
/// lines that, once the 4-space indent is stripped, start with
/// `"$ umbod "` — i.e. the number of distinct invocations documented
/// there.
fn segment_span<'a>(span: &'a [&'a str]) -> Vec<Segment<'a>> {
    let n = span.len();
    let mut in_code_block = vec![false; n];
    let mut in_code = false;
    for idx in 0..n {
        let line = span[idx];
        if line.is_empty() {
            if in_code {
                let mut j = idx + 1;
                while j < n && span[j].is_empty() {
                    j += 1;
                }
                let next_is_indented = j < n && span[j].starts_with("    ");
                in_code_block[idx] = next_is_indented;
                if !next_is_indented {
                    in_code = false;
                }
            } else {
                in_code_block[idx] = false;
            }
        } else if line.starts_with("    ") {
            in_code = true;
            in_code_block[idx] = true;
        } else {
            in_code = false;
            in_code_block[idx] = false;
        }
    }

    let mut segments = Vec::new();
    let mut idx = 0;
    while idx < n {
        let start = idx;
        let code = in_code_block[idx];
        while idx < n && in_code_block[idx] == code {
            idx += 1;
        }
        // INDEX: `start..idx` is exactly the maximal run just measured
        // by the `while` above, so it is always a valid range into `span`.
        let chunk = &span[start..idx];
        if code {
            let run_count = chunk
                .iter()
                .filter(|l| l.strip_prefix("    ").is_some_and(|rest| rest.starts_with("$ umbod ")))
                .count();
            segments.push(Segment::Runs(run_count));
        } else {
            segments.push(Segment::Verbatim(chunk));
        }
    }
    segments
}

/// Emit `segments` (as produced by [`segment_span`]) into `out` with
/// every code-block run replaced by the matching entry of `fresh_runs`
/// (consumed in order, one per run found across every [`Segment::Runs`]
/// island) and every [`Segment::Verbatim`] stretch copied through
/// byte-for-byte. Callers must have already checked that the total run
/// count in `segments` equals `fresh_runs.len()`.
fn substitute_runs(segments: &[Segment<'_>], fresh_runs: &[String], out: &mut String) {
    let mut k = 0usize;
    for segment in segments {
        match segment {
            Segment::Verbatim(vlines) => {
                for l in *vlines {
                    out.push_str(l);
                    out.push('\n');
                }
            }
            Segment::Runs(count) => {
                for r in 0..*count {
                    // INDEX: the caller guarantees
                    // `sum(Segment::Runs counts) == fresh_runs.len()`, so
                    // `k` never exceeds `fresh_runs.len() - 1` here.
                    out.push_str(&fresh_runs[k]);
                    out.push('\n');
                    k += 1;
                    if r + 1 < *count {
                        // Blank-line separator between two runs in the
                        // same island, matching `Block`'s own "\n\n"
                        // join convention.
                        out.push('\n');
                    }
                }
            }
        }
    }
}

/// Strip trailing whitespace from every line, for a comparison that is
/// stable regardless of trailing-whitespace churn outside this
/// generator's control — see normalization item 5 in the module header.
fn strip_trailing_ws(s: &str) -> String {
    s.lines().map(str::trim_end).collect::<Vec<_>>().join("\n")
}

/// Print a minimal unified-style line diff of `old` vs `new` to stdout,
/// for the `--check` failure path.
fn print_diff(old: &str, new: &str) {
    let old_lines: Vec<&str> = old.lines().collect();
    let new_lines: Vec<&str> = new.lines().collect();
    let max = old_lines.len().max(new_lines.len());
    for i in 0..max {
        let o = old_lines.get(i).copied();
        let n = new_lines.get(i).copied();
        if o != n {
            if let Some(o) = o {
                println!("- {o}");
            }
            if let Some(n) = n {
                println!("+ {n}");
            }
        }
    }
}
