#!/usr/bin/env python3
"""Tell whether one version of a crate is already on crates.io.

CI's ``publish`` job asks this before it mints a token: a re-run, a dispatch and
a push that released nothing then cost one HTTP request and publish nothing.

Exit status:
  0  the version is published (a yanked version counts: crates.io forbids
     publishing it again);
  1  the crate or the version is absent (HTTP 404, or no line for the version);
  2  anything else: a network failure, a 5xx answer, an index body that cannot
     be read, or a wrong argument count. Exit 2 is never "not published": the
     caller must not publish on it.

Usage: python3 tools/crate_published.py <crate> <version>
"""

from __future__ import annotations

import http.client
import json
import re
import sys
import time
import urllib.request
from collections.abc import Callable

INDEX_URL = "https://index.crates.io"
USER_AGENT = "umbod-release-tooling"
TIMEOUT_SECONDS = 10
ATTEMPTS = 3

CRATE_NAME = re.compile(r"[A-Za-z0-9_-]+")
VERSION = re.compile(r"[0-9A-Za-z.+-]+")


class IndexUnavailable(Exception):
    """The index could not be read reliably; the answer is unknown."""


def index_path(crate: str) -> str:
    """The sparse-index path of a crate: ``1/a``, ``2/cc``, ``3/l/log``, ``se/rd/serde``."""
    name = crate.lower()
    if len(name) == 1:
        return f"1/{name}"
    if len(name) == 2:
        return f"2/{name}"
    if len(name) == 3:
        return f"3/{name[0]}/{name}"
    return f"{name[:2]}/{name[2:4]}/{name}"


def fetch_index(
    url: str,
    attempts: int = ATTEMPTS,
    backoff: float = 1.0,
    opener: Callable[..., object] = urllib.request.urlopen,
    sleep: Callable[[float], None] = time.sleep,
) -> str | None:
    """The body at ``url``, or None on HTTP 404; IndexUnavailable after the last failed attempt."""
    request = urllib.request.Request(url, headers={"User-Agent": USER_AGENT})
    reason = "no attempt was made"
    for attempt in range(1, attempts + 1):
        try:
            with opener(request, timeout=TIMEOUT_SECONDS) as response:  # type: ignore[operator]
                return response.read().decode("utf-8")
        except (OSError, http.client.HTTPException, UnicodeDecodeError) as error:
            # HTTPError is an OSError: its status tells a missing crate from a broken index.
            if getattr(error, "code", None) == 404:
                return None
            reason = f"{type(error).__name__}: {error}"
        if attempt < attempts:
            sleep(backoff * attempt)
    raise IndexUnavailable(f"{url}: {reason} (after {attempts} attempts)")


def is_published(
    crate: str,
    version: str,
    fetch: Callable[[str], str | None] = fetch_index,
) -> bool:
    """Whether the index lists ``version`` of ``crate``.

    ``fetch`` maps a URL to the body, or to None for a missing crate, and raises
    IndexUnavailable when the answer is unknown. A line that is not a JSON
    object with a ``vers`` string means the body cannot be trusted: unless the
    version was found first, that is IndexUnavailable too, never False. So is a
    body with no line at all.
    """
    body = fetch(f"{INDEX_URL}/{index_path(crate)}")
    if body is None:
        return False
    malformed = 0
    lines = [line for line in body.splitlines() if line.strip()]
    if not lines:
        # A crate in the index has at least one line; an empty 200 is a broken answer.
        raise IndexUnavailable(f"{crate}: the index answered with an empty body")
    for line in lines:
        try:
            entry = json.loads(line)
            vers = entry["vers"]
        except (ValueError, KeyError, TypeError):
            malformed += 1
            continue
        if vers == version:
            return True
    if malformed:
        raise IndexUnavailable(f"{crate}: {malformed} unreadable index line(s) and no line for {version}")
    return False


def main(argv: list[str] | None = None) -> int:
    args = sys.argv[1:] if argv is None else argv
    if len(args) != 2:
        print("usage: crate_published.py <crate> <version>", file=sys.stderr)
        return 2
    crate, version = args
    if not CRATE_NAME.fullmatch(crate) or not VERSION.fullmatch(version):
        print(f"crate_published: refusing the unusual crate or version {crate!r} {version!r}", file=sys.stderr)
        return 2
    try:
        published = is_published(crate, version)
    except IndexUnavailable as error:
        print(f"crate_published: {error}", file=sys.stderr)
        return 2
    print(f"{crate} {version} {'is' if published else 'is not'} published")
    return 0 if published else 1


if __name__ == "__main__":
    sys.exit(main())
