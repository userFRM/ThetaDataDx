#!/usr/bin/env python3
"""Refresh the pinned upstream OpenAPI snapshot.

``scripts/ci/data/upstream_openapi.yaml`` keeps the published routes of
ThetaData's OpenAPI spec, its ``paths:`` section without comments, which is
everything the SDK surface generator reads: each endpoint's minimum
subscription tier, its ``expiration`` parameter and its example response, so
the reference pages and the OpenAPI document follow the capture. Run with
``--refresh-snapshot`` when ThetaData publishes a new spec, then rerun the
generator.
"""

from __future__ import annotations

import argparse
import re
import sys
import time
import urllib.error
import urllib.request
from pathlib import Path

SNAPSHOT_PATH = Path(__file__).resolve().parents[2] / "scripts/ci/data/upstream_openapi.yaml"
UPSTREAM_URL = "https://thetadata.net/docs/openapiv3.yaml"
FETCH_ATTEMPTS = 4

FRONTMATTER = """\
# _captured_at: {captured_at}
# _source: {source}
# _refresh_with: python3 scripts/ci/check_tier_badges.py --refresh-snapshot
#
# This file keeps the published routes of ThetaData's OpenAPI v3 spec, which is
# everything the SDK surface generator (xtask/src/bin/generate_sdk_surfaces/)
# reads: endpoint min-subscription tiers, expiration-wildcard support and
# example responses, so the docs and the generated surfaces agree on one pinned
# schema. Refresh with the command above when ThetaData publishes a new spec.
"""

# A mapping entry's key and separator, optionally as a sequence item.
KEY = r"\s*(?:-\s+)?[^\s#][^:]*?:\s+"
# A double-quoted, single-quoted or plain scalar value.
SCALAR = r"""(?:"(?:[^"\\]|\\.)*"|'(?:[^']|'')*'(?!')|[^\s"'#].*?)"""
TRAILING_COMMENT = re.compile(rf"^({KEY}{SCALAR})\s+#.*$")
BLOCK_SCALAR = re.compile(rf"^{KEY}[|>][0-9+-]*$")
OPENING_QUOTE = re.compile(rf"^{KEY}([\"'])")
# The rest of a quoted scalar up to and including its closing quote.
CLOSING_QUOTE = {'"': re.compile(r'^(?:[^"\\]|\\.)*"'), "'": re.compile(r"^(?:[^']|'')*'(?!')")}


def fetch() -> str:
    with urllib.request.urlopen(UPSTREAM_URL, timeout=30) as resp:  # noqa: S310
        return resp.read().decode("utf-8")


def routes(spec: str) -> str:
    """The spec's ``paths:`` section, up to the next top-level key, without
    comments. Block and multi-line quoted scalars are copied as they are,
    since a ``#`` inside one is text rather than a comment."""
    out: list[str] = []
    in_paths = False
    block_indent: int | None = None
    closing_quote: re.Pattern[str] | None = None
    for line in spec.splitlines():
        if closing_quote:
            out.append(line)
            if closing_quote.match(line):
                closing_quote = None
            continue
        indent = len(line) - len(line.lstrip())
        if block_indent is not None:
            if not line.strip() or indent > block_indent:
                out.append(line)
                continue
            block_indent = None
        if line[:1] not in ("", " ", "#"):
            in_paths = line.rstrip() == "paths:"
        if not in_paths or line.lstrip().startswith("#"):
            continue
        line = TRAILING_COMMENT.sub(r"\1", line)
        if BLOCK_SCALAR.match(line):
            block_indent = indent
        elif (quote := OPENING_QUOTE.match(line)) and not CLOSING_QUOTE[quote[1]].match(
            line[quote.end() :]
        ):
            closing_quote = CLOSING_QUOTE[quote[1]]
        out.append(line)
    if not out:
        raise SystemExit("the fetched spec has no paths: section")
    return "\n".join(out) + "\n"


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument(
        "--refresh-snapshot",
        action="store_true",
        required=True,
        help=f"fetch {UPSTREAM_URL} and overwrite {SNAPSHOT_PATH.name}",
    )
    parser.parse_args()

    for attempt in range(1, FETCH_ATTEMPTS):
        try:
            body = fetch()
            break
        except (urllib.error.URLError, TimeoutError, ConnectionError) as exc:
            print(f"fetch attempt {attempt} failed ({exc}); retrying", file=sys.stderr)
            time.sleep(2 ** (attempt - 1))
    else:
        body = fetch()

    captured_at = time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime())
    SNAPSHOT_PATH.write_text(
        FRONTMATTER.format(captured_at=captured_at, source=UPSTREAM_URL) + routes(body)
    )
    print(f"wrote {SNAPSHOT_PATH} (captured_at={captured_at})")
    return 0


if __name__ == "__main__":
    sys.exit(main())
