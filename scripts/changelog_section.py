#!/usr/bin/env python3
"""Print the Keep a Changelog section that belongs on a GitHub Release."""

import argparse
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
HEADING = re.compile(r"^## \[([^\]]+)\]", re.MULTILINE)
TAG_VERSION = re.compile(r"^(?:refs/tags/)?v(\d+\.\d+\.\d+)$")
BARE_VERSION = re.compile(r"^(\d+\.\d+\.\d+)$")
CARGO_VERSION = re.compile(
    r'(\[workspace\.package\][\s\S]*?^\s*version\s*=\s*")(\d+\.\d+\.\d+)(")',
    re.MULTILINE,
)


class ChangelogError(Exception):
    """The tag, changelog, or workspace version cannot be published as-is."""


def version_from_tag(tag: str) -> str:
    """Return MAJOR.MINOR.PATCH from `v1.2.3` or `refs/tags/v1.2.3`."""
    text = tag.strip()
    matched = TAG_VERSION.match(text) or BARE_VERSION.match(text)
    if not matched:
        raise ChangelogError(
            f"Tag {tag!r} is not vMAJOR.MINOR.PATCH. "
            "Push an annotated or lightweight tag such as v0.2.0."
        )
    return matched.group(1)


def extract_section(markdown: str, version: str) -> str:
    """Return the `## [version]` block, stopping before the next release heading."""
    matches = list(HEADING.finditer(markdown))
    for index, match in enumerate(matches):
        if match.group(1) != version:
            continue
        start = match.start()
        end = matches[index + 1].start() if index + 1 < len(matches) else len(markdown)
        section = markdown[start:end].strip()
        if not section:
            break
        return section + "\n"
    raise ChangelogError(
        f"CHANGELOG.md has no '## [{version}]' section. "
        "Move the Unreleased notes into that heading, with today's date, before tagging."
    )


def workspace_version(cargo_toml: str) -> str:
    """Read `[workspace.package] version` from a Cargo.toml document."""
    match = CARGO_VERSION.search(cargo_toml)
    if not match:
        raise ChangelogError("Could not find [workspace.package] version in Cargo.toml")
    return match.group(2)


def assert_cargo_matches(cargo_toml: str, version: str) -> None:
    """Refuse a tag whose number differs from the workspace package version."""
    current = workspace_version(cargo_toml)
    if current != version:
        raise ChangelogError(
            f"Tag version {version} does not match Cargo.toml workspace version {current}. "
            "Bump the workspace version in the release commit before pushing the tag."
        )


def render(tag: str, changelog: str, cargo_toml: str | None = None) -> str:
    """Resolve a tag to its changelog section, optionally checking Cargo.toml."""
    version = version_from_tag(tag)
    if cargo_toml is not None:
        assert_cargo_matches(cargo_toml, version)
    return extract_section(changelog, version)


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(
        description="Print the CHANGELOG.md section for a vMAJOR.MINOR.PATCH tag."
    )
    parser.add_argument("tag", help="Tag name, for example v0.2.0")
    parser.add_argument(
        "--changelog",
        type=Path,
        default=ROOT / "CHANGELOG.md",
        help="Path to CHANGELOG.md",
    )
    parser.add_argument(
        "--cargo",
        type=Path,
        default=None,
        help="When set, require [workspace.package] version to match the tag",
    )
    parser.add_argument("--output", type=Path, default=None, help="Write notes to this file")
    args = parser.parse_args(argv)

    try:
        changelog = args.changelog.read_text(encoding="utf-8")
        cargo_toml = args.cargo.read_text(encoding="utf-8") if args.cargo else None
        notes = render(args.tag, changelog, cargo_toml)
    except (ChangelogError, OSError) as exc:
        print(f"error: {exc}", file=sys.stderr)
        return 1

    if args.output:
        args.output.write_text(notes, encoding="utf-8")
    else:
        sys.stdout.write(notes)
    return 0


if __name__ == "__main__":
    sys.exit(main())
