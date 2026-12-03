#!/usr/bin/env python3
"""Version bumps stay opt-in, and release notes come from CHANGELOG.md."""

import contextlib
import io
import os
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

ROOT = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(ROOT / "harness"))
sys.path.insert(0, str(ROOT / "scripts"))

import changelog_section
import orchestrator
import researcher
import version_manager

SAMPLE_CHANGELOG = """# Changelog

## [Unreleased]

### Added

- pending work

## [0.1.0] - 2026-10-30

### Added

- initial standalone release
"""


class VersionBumpTests(unittest.TestCase):
    def test_compute_next_version_follows_semver(self):
        self.assertEqual(version_manager.compute_next_version("0.1.159", "patch"), "0.1.160")
        self.assertEqual(version_manager.compute_next_version("0.1.159", "minor"), "0.2.0")
        self.assertEqual(version_manager.compute_next_version("0.1.159", "major"), "1.0.0")

    def test_bump_version_files_updates_workspace_crates_only(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            cargo = root / "Cargo.toml"
            lock = root / "Cargo.lock"
            cargo.write_text(
                '[workspace.package]\nversion = "0.1.159"\nedition = "2021"\n',
                encoding="utf-8",
            )
            lock.write_text(
                'name = "agent-cli"\nversion = "0.1.159"\n'
                'name = "tokio"\nversion = "1.54.1"\n'
                'name = "agent-server"\nversion = "0.1.159"\n',
                encoding="utf-8",
            )
            with (
                patch.object(version_manager, "CARGO_TOML", cargo),
                patch.object(version_manager, "CARGO_LOCK", lock),
            ):
                old, new = version_manager.bump_version_files("minor")
            self.assertEqual((old, new), ("0.1.159", "0.2.0"))
            self.assertIn('version = "0.2.0"', cargo.read_text(encoding="utf-8"))
            lock_text = lock.read_text(encoding="utf-8")
            self.assertEqual(lock_text.count('version = "0.2.0"'), 2)
            self.assertIn('version = "1.54.1"', lock_text)

    def test_release_without_opt_in_does_not_touch_git_or_version(self):
        cargo_bytes = (ROOT / "Cargo.toml").read_bytes()
        current = version_manager.get_current_version()
        with patch.object(version_manager.subprocess, "run") as run:
            returned = version_manager.release_and_push(
                summary="benchmark passed",
                force_bump=True,
                opt_in=False,
            )
        run.assert_not_called()
        self.assertEqual(returned, current)
        self.assertEqual((ROOT / "Cargo.toml").read_bytes(), cargo_bytes)

    def test_opt_in_force_bump_commits_without_push(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            cargo = root / "Cargo.toml"
            lock = root / "Cargo.lock"
            home = root / "home"
            cargo.write_text(
                '[workspace.package]\nversion = "0.1.159"\nedition = "2021"\n',
                encoding="utf-8",
            )
            lock.write_text('name = "agent-cli"\nversion = "0.1.159"\n', encoding="utf-8")
            calls = []

            def fake_run(cmd, cwd=None, capture_output=False, text=False, check=False, **kwargs):
                calls.append(list(cmd))
                stdout = ""
                if list(cmd[:2]) == ["git", "status"]:
                    stdout = " M Cargo.toml\n" if 'version = "0.1.160"' in cargo.read_text(encoding="utf-8") else ""
                elif list(cmd[:2]) == ["git", "rev-parse"]:
                    stdout = "main\n"
                elif cmd and cmd[0] == "cargo":
                    binary = root / "target" / "release" / "agent-ctl"
                    binary.parent.mkdir(parents=True, exist_ok=True)
                    binary.write_text("#!/bin/sh\nprintf 'ok\\n'\n", encoding="utf-8")
                    binary.chmod(0o755)
                if check and False:
                    raise subprocess.CalledProcessError(1, cmd)
                return subprocess.CompletedProcess(cmd, 0, stdout, "")

            with (
                patch.object(version_manager, "ROOT_DIR", root),
                patch.object(version_manager, "CARGO_TOML", cargo),
                patch.object(version_manager, "CARGO_LOCK", lock),
                patch.object(version_manager.subprocess, "run", side_effect=fake_run),
                patch.dict(os.environ, {"HOME": str(home)}),
            ):
                new_version = version_manager.release_and_push(
                    summary="opt-in",
                    bump_type="patch",
                    push=False,
                    force_bump=True,
                    opt_in=True,
                )

            self.assertEqual(new_version, "0.1.160")
            self.assertIn('version = "0.1.160"', cargo.read_text(encoding="utf-8"))
            self.assertIn('version = "0.1.160"', lock.read_text(encoding="utf-8"))
            commits = [cmd for cmd in calls if cmd[:2] == ["git", "commit"]]
            self.assertEqual(len(commits), 1)
            self.assertIn("chore(release): v0.1.160 - opt-in", commits[0])
            self.assertFalse(any(cmd[:2] == ["git", "push"] for cmd in calls))
            self.assertTrue((home / ".local" / "bin" / "agent-ctl").is_file())


class OrchestratorPolicyTests(unittest.TestCase):
    def test_plain_run_does_not_release_when_benchmark_passes(self):
        with (
            patch.object(orchestrator, "print_evolution_status"),
            patch.object(orchestrator, "evaluate", return_value=True) as evaluate,
            patch.object(orchestrator, "trigger_self_update") as update,
            patch.object(sys, "argv", ["orchestrator.py"]),
        ):
            orchestrator.main()
        evaluate.assert_called_once()
        update.assert_not_called()

    def test_failed_benchmark_exits_without_release(self):
        with (
            patch.object(orchestrator, "print_evolution_status"),
            patch.object(orchestrator, "evaluate", return_value=False),
            patch.object(orchestrator, "trigger_self_update") as update,
            patch.object(sys, "argv", ["orchestrator.py"]),
        ):
            with self.assertRaises(SystemExit) as raised:
                orchestrator.main()
        self.assertEqual(raised.exception.code, 1)
        update.assert_not_called()

    def test_update_and_release_flags_opt_in(self):
        for flag in ("--update", "--release"):
            with self.subTest(flag=flag):
                with (
                    patch.object(orchestrator, "print_evolution_status"),
                    patch.object(orchestrator, "evaluate") as evaluate,
                    patch.object(orchestrator, "trigger_self_update") as update,
                    patch.object(sys, "argv", ["orchestrator.py", flag, "--no-push", "--bump", "minor"]),
                ):
                    with self.assertRaises(SystemExit) as raised:
                        orchestrator.main()
                self.assertEqual(raised.exception.code, 0)
                evaluate.assert_not_called()
                update.assert_called_once_with(bump_type="minor", push=False, force_bump=False)

    def test_trigger_self_update_passes_opt_in(self):
        with patch.object(orchestrator, "release_and_push", return_value="0.2.0") as release:
            orchestrator.trigger_self_update(
                summary="cut",
                bump_type="minor",
                push=False,
                force_bump=True,
            )
        release.assert_called_once_with(
            summary="cut",
            bump_type="minor",
            push=False,
            force_bump=True,
            opt_in=True,
        )

    def test_benchmark_flag_never_releases(self):
        with (
            patch.object(orchestrator, "print_evolution_status"),
            patch.object(orchestrator, "evaluate", return_value=True),
            patch.object(orchestrator, "trigger_self_update") as update,
            patch.object(sys, "argv", ["orchestrator.py", "--benchmark", "--release"]),
        ):
            with self.assertRaises(SystemExit) as raised:
                orchestrator.main()
        self.assertEqual(raised.exception.code, 0)
        update.assert_not_called()


class ResearcherPolicyTests(unittest.TestCase):
    def test_green_benchmark_without_release_flag_does_not_push(self):
        with patch.object(researcher, "release_and_push") as release:
            researcher.publish_after_green_benchmark(True, False, "topic")
        release.assert_not_called()

    def test_green_benchmark_with_release_flag_opts_in(self):
        with patch.object(researcher, "release_and_push", return_value="0.1.160") as release:
            researcher.publish_after_green_benchmark(True, True, "topic title")
        release.assert_called_once_with(
            summary="topic title",
            bump_type="patch",
            push=True,
            opt_in=True,
        )

    def test_red_benchmark_never_releases(self):
        with patch.object(researcher, "release_and_push") as release:
            researcher.publish_after_green_benchmark(False, True, "topic")
        release.assert_not_called()

    def test_release_failure_is_reported_not_raised(self):
        with patch.object(researcher, "release_and_push", side_effect=RuntimeError("git")):
            researcher.publish_after_green_benchmark(True, True, "topic")


class ChangelogSectionTests(unittest.TestCase):
    def test_extracts_only_the_tagged_section(self):
        notes = changelog_section.extract_section(SAMPLE_CHANGELOG, "0.1.0")
        self.assertIn("## [0.1.0]", notes)
        self.assertIn("initial standalone release", notes)
        self.assertNotIn("pending work", notes)
        self.assertNotIn("Unreleased", notes)

    def test_missing_section_and_bad_tag_fail(self):
        with self.assertRaises(changelog_section.ChangelogError):
            changelog_section.extract_section(SAMPLE_CHANGELOG, "0.2.0")
        with self.assertRaises(changelog_section.ChangelogError):
            changelog_section.version_from_tag("vlatest")
        self.assertEqual(changelog_section.version_from_tag("refs/tags/v0.2.0"), "0.2.0")
        self.assertEqual(changelog_section.version_from_tag("v0.2.0"), "0.2.0")

    def test_cargo_version_must_match_the_tag(self):
        cargo = '[workspace.package]\nversion = "0.1.159"\n'
        with self.assertRaises(changelog_section.ChangelogError):
            changelog_section.assert_cargo_matches(cargo, "0.2.0")
        changelog_section.assert_cargo_matches(cargo, "0.1.159")

    def test_cli_writes_the_section_for_a_matching_tag(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            changelog = root / "CHANGELOG.md"
            cargo = root / "Cargo.toml"
            output = root / "notes.md"
            changelog.write_text(SAMPLE_CHANGELOG, encoding="utf-8")
            cargo.write_text('[workspace.package]\nversion = "0.1.0"\n', encoding="utf-8")
            code = changelog_section.main(
                ["v0.1.0", "--changelog", str(changelog), "--cargo", str(cargo), "--output", str(output)]
            )
            self.assertEqual(code, 0)
            self.assertIn("initial standalone release", output.read_text(encoding="utf-8"))
            with contextlib.redirect_stderr(io.StringIO()):
                mismatch = changelog_section.main(
                    ["v0.2.0", "--changelog", str(changelog), "--cargo", str(cargo)]
                )
            self.assertEqual(mismatch, 1)

    def test_repository_changelog_records_the_first_release(self):
        text = (ROOT / "CHANGELOG.md").read_text(encoding="utf-8")
        for needle in (
            "## [Unreleased]",
            "## [0.2.0] - 2026-12-03",
            "stable",
            "LICENSE-MIT",
            "Last-Event-ID",
            "docs/backlog/ARCHIVE.md",
            "pull request #6",
            "README.md",
        ):
            self.assertIn(needle, text)
        unreleased = text.split("## [Unreleased]", 1)[1].split("## [", 1)[0]
        self.assertNotIn("### ", unreleased)


if __name__ == "__main__":
    unittest.main()
