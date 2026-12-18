#!/usr/bin/env python3
"""Cut one umbod plugin release from CI, idempotently.

The manual runbook this replaces lived in ``skills/umbod/scripts/umbod/docs/release.md``.
Every release now comes from here: compute the next version from the commits that
touch the plugin, regenerate the changelog, move the version in every file that
carries it, verify the tree, commit, tag, push and publish the GitHub Release.

The crate ``umbod`` shares the plugin's version and tag, so its version files are
in the one unit; CI's ``publish`` job publishes it to crates.io after this script
ran. Units are listed in ``UNITS`` rather than hard-coded, so versioning the
crate apart from the plugin later means another line here (with its own tags),
not a rewrite of the pipeline.

Guards, all before anything is written:
  * a tag that already exists means this release happened: exit 0, do nothing;
  * a dirty worktree means the run would commit somebody else's edits: refuse;
  * a push must be from ``main`` (or from CI's ``refs/heads/main`` checkout).

Usage: python3 tools/release.py [--dry-run] [--no-push] [--unit NAME]
"""

from __future__ import annotations

import argparse
import json
import os
import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent

UNITS = [
    {
        "name": "umbod",
        "paths": ["skills/**", "plugin.json", ".claude-plugin/**"],
        "version_files": [
            "skills/umbod/scripts/umbod/Cargo.toml",
            "skills/umbod/scripts/umbod/Cargo.lock",
            "plugin.json",
            ".claude-plugin/plugin.json",
        ],
        "changelog": "CHANGELOG.md",
        "tag_format": "v{version}",
    },
]


def run(cmd: list[str], **kwargs) -> subprocess.CompletedProcess:
    return subprocess.run(cmd, cwd=ROOT, text=True, capture_output=True, **kwargs)


def git(*args: str) -> subprocess.CompletedProcess:
    return run(["git", *args])


def fail(message: str) -> None:
    print(f"release: {message}", file=sys.stderr)
    raise SystemExit(2)


def include_flags(unit: dict) -> list[str]:
    flags: list[str] = []
    for path in unit["paths"]:
        flags += ["--include-path", path]
    return flags


def next_version(unit: dict) -> str | None:
    """The bumped version for this unit, or None when nothing it shipped changed."""
    result = run(["git", "cliff", "--bumped-version", *include_flags(unit)])
    if result.returncode != 0:
        return None
    version = result.stdout.strip().splitlines()[-1].strip()
    return version or None


def tag_for(unit: dict, version: str) -> str:
    return unit["tag_format"].format(version=version.lstrip("v"))


def tag_exists(tag: str) -> bool:
    return git("rev-parse", "--verify", "--quiet", f"refs/tags/{tag}").returncode == 0


def require_clean_tree() -> None:
    dirty = git("status", "--porcelain").stdout.strip()
    if dirty:
        fail("the worktree is dirty; commit or stash before releasing:\n" + dirty)


def require_release_checkout() -> None:
    """A release, or a rehearsal of one, may only run from main."""
    if os.environ.get("GITHUB_ACTIONS") == "true":
        ref = os.environ.get("GITHUB_REF", "")
        if ref != "refs/heads/main":
            fail(f"CI is releasing from {ref}, not refs/heads/main")
        return
    branch = git("rev-parse", "--abbrev-ref", "HEAD").stdout.strip()
    if branch != "main":
        fail(f"local releases must run on main (currently on {branch!r})")


def set_cargo_version(path: Path, version: str) -> None:
    text = path.read_text()
    package = re.search(r"^\[package\]\n(.*?)(?=^\[|\Z)", text, re.S | re.M)
    if not package:
        fail(f"{path} has no [package] table")
    block, count = re.subn(
        r'^version = "[^"]+"', f'version = "{version}"', package.group(1), count=1, flags=re.M
    )
    if count != 1:
        fail(f"{path} has no double-quoted version line in its [package] table")
    path.write_text(text[: package.start(1)] + block + text[package.end(1) :])


def set_lock_version(path: Path, name: str, version: str) -> None:
    text = path.read_text()
    pattern = re.compile(
        r'(^\[\[package\]\]\nname = "' + re.escape(name) + r'"\nversion = ")[^"]+(")',
        re.M,
    )
    new, count = pattern.subn(rf"\g<1>{version}\g<2>", text)
    if count != 1:
        fail(f"{path} has {count} [[package]] entries named {name!r}; exactly one is expected")
    path.write_text(new)


def set_manifest_version(path: Path, version: str) -> None:
    data = json.loads(path.read_text())
    data["version"] = version
    path.write_text(json.dumps(data, indent=2) + "\n")


def bump_versions(unit: dict, version: str) -> None:
    for rel in unit["version_files"]:
        path = ROOT / rel
        if rel.endswith("Cargo.toml"):
            set_cargo_version(path, version)
        elif rel.endswith("Cargo.lock"):
            set_lock_version(path, unit["name"], version)
        elif rel.endswith(".json"):
            set_manifest_version(path, version)
        else:
            fail(f"no bumper knows how to version {rel}")


def regenerate_changelog(unit: dict, version: str) -> None:
    result = run(
        [
            "git",
            "cliff",
            "--tag",
            tag_for(unit, version),
            "--output",
            unit["changelog"],
            *include_flags(unit),
        ]
    )
    if result.returncode != 0:
        fail("git-cliff failed to regenerate the changelog:\n" + result.stderr)


def verify_tree() -> None:
    result = run([sys.executable, "tools/check_plugin.py", "--root", ".", "--spec", "plugin.spec.json"])
    if result.returncode != 0:
        fail("the plugin tree is inconsistent:\n" + result.stdout + result.stderr)
    versions = {
        "plugin.json": json.loads((ROOT / "plugin.json").read_text())["version"],
        ".claude-plugin/plugin.json": json.loads((ROOT / ".claude-plugin/plugin.json").read_text())["version"],
        "Cargo.toml": re.search(
            r'^version = "([^"]+)"',
            (ROOT / "skills/umbod/scripts/umbod/Cargo.toml").read_text(),
            re.M,
        ).group(1),
        "Cargo.lock": re.search(
            r'^\[\[package\]\]\nname = "umbod"\nversion = "([^"]+)"',
            (ROOT / "skills/umbod/scripts/umbod/Cargo.lock").read_text(),
            re.M,
        ).group(1),
    }
    if len(set(versions.values())) != 1:
        fail(f"the version files disagree: {versions}")


def already_bumped(unit: dict, version: str) -> bool:
    """The bump commit landed but its tag did not: finish the tag, do not re-bump.

    Recomputing here would find the same version, stage nothing, and fail on an
    empty commit, leaving the tag missing for every later run too.
    """
    for rel in unit["version_files"]:
        path = ROOT / rel
        if rel.endswith("Cargo.toml"):
            text = path.read_text()
            package = re.search(r"^\[package\]\n(.*?)(?=^\[|\Z)", text, re.S | re.M)
            found = package and re.search(r'^version = "([^"]+)"', package.group(1), re.M)
        elif rel.endswith("Cargo.lock"):
            found = re.search(
                r'^\[\[package\]\]\nname = "' + re.escape(unit["name"]) + r'"\nversion = "([^"]+)"',
                path.read_text(),
                re.M,
            )
        else:
            data = json.loads(path.read_text())
            return_version = data.get("version")
            if return_version != version:
                return False
            continue
        if not found or found.group(1) != version:
            return False
    subject = git("log", "-1", "--format=%s").stdout.strip()
    return subject == f"chore(release): {version} [skip ci]"


def commit_release(unit: dict, version: str) -> None:
    message = (
        f"chore(release): {version} [skip ci]\n\n"
        f"Cut by tools/release.py from the commits touching {', '.join(unit['paths'])}.\n"
        "The marker keeps the bump from starting a run that would find nothing to release.\n"
    )
    git("add", "--", *unit["version_files"], unit["changelog"])
    result = git("commit", "-m", message)
    if result.returncode != 0:
        fail("could not commit the release:\n" + result.stdout + result.stderr)


def tag_release(unit: dict, version: str) -> str:
    tag = tag_for(unit, version)
    result = git("tag", "-a", tag, "-m", f"release: {tag}")
    if result.returncode != 0:
        fail(f"could not create {tag}:\n" + result.stdout + result.stderr)
    return tag


def push(tag: str) -> None:
    for args in (("push", "origin", "HEAD:main"), ("push", "origin", tag)):
        result = git(*args)
        if result.returncode != 0:
            fail(f"git {' '.join(args)} failed:\n" + result.stderr)


def create_release(tag: str) -> None:
    result = run(["gh", "release", "create", tag, "--title", tag, "--generate-notes"])
    if result.returncode != 0:
        fail(f"gh release create {tag} failed:\n" + result.stderr)


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--unit", default="umbod", choices=[u["name"] for u in UNITS])
    parser.add_argument("--dry-run", action="store_true", help="print the decision and write nothing")
    parser.add_argument("--no-push", action="store_true", help="commit and tag, but push nothing and publish nothing")
    args = parser.parse_args(argv)

    unit = next(u for u in UNITS if u["name"] == args.unit)
    version = next_version(unit)
    if version is None:
        print("nothing to release")
        return 0
    tag = tag_for(unit, version)
    if tag_exists(tag):
        print("nothing to release")
        return 0
    print(f"next {tag}")
    if args.dry_run:
        return 0

    require_clean_tree()
    require_release_checkout()

    plain = version.lstrip("v")
    if already_bumped(unit, plain):
        print(f"{plain} is already committed; completing the missing tag")
    else:
        regenerate_changelog(unit, plain)
        bump_versions(unit, plain)
        verify_tree()
        commit_release(unit, plain)
    tag = tag_release(unit, plain)
    if args.no_push:
        print(f"prepared {tag} locally; push and publish skipped")
        return 0
    push(tag)
    create_release(tag)
    print(f"released {tag}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
