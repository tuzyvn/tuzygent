#!/usr/bin/env python3
"""Parser compatibility for the split research backlog."""

import re
import sys
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parent))
import researcher
import topic_generator

ROOT = Path(__file__).resolve().parent.parent


class BacklogPartitionTests(unittest.TestCase):
    def test_every_topic_id_lives_in_exactly_one_file(self):
        files = {
            "active": (ROOT / "RESEARCH_BACKLOG.md").read_text(encoding="utf-8"),
            "archive": (ROOT / "docs" / "backlog" / "ARCHIVE.md").read_text(encoding="utf-8"),
            "deferred": (ROOT / "docs" / "backlog" / "DEFERRED.md").read_text(encoding="utf-8"),
        }
        # Heading ids, not mentions inside a rationale.
        found = {
            name: set(re.findall(r"^###\s+\[P[0-2]\]\s+(TOPIC-\d{8}-[0-9a-f]{6}):", text, re.M))
            for name, text in files.items()
        }
        self.assertEqual(len(found["active"]), 11)
        self.assertTrue(found["archive"].isdisjoint(found["deferred"]))
        self.assertTrue(found["active"].isdisjoint(found["archive"]))
        self.assertTrue(found["active"].isdisjoint(found["deferred"]))
        self.assertEqual(len(found["archive"] | found["deferred"] | found["active"]), 644)

    def test_extract_returns_only_the_pending_topic(self):
        with patch("researcher.subprocess.run") as run:
            items = researcher.extract_backlog_items()
        run.assert_not_called()
        self.assertEqual([item["topic_id"] for item in items], ["TOPIC-20261108-73897a"])
        self.assertEqual(items[0]["priority"], "P2")

    def test_archive_suppresses_repeat_file_split_topics(self):
        recorded = topic_generator.read_recorded_topics()
        archived = (
            "Phân tách cấu trúc tệp nguyên khối (999 dòng): "
            "crates/agent-runtime/src/mcp_gateway/types.rs"
        )
        self.assertIn("TOPIC-20261108-1138b1", recorded)
        self.assertTrue(topic_generator.is_topic_in_backlog(archived, recorded))
        self.assertIn("TOPIC-20261105-f5dd9c", recorded)

    def test_mark_completed_and_blocked_still_match_pending_status(self):
        original = researcher.RESEARCH_BACKLOG
        block = (
            "### [P1] TOPIC-20261203-abc123: Ví dụ đề tài\n"
            "- **Phân loại**: `Test`\n"
            "- **Trạng thái**: `PENDING_RESEARCH` ⏳\n"
            "- **Lý do cần nghiên cứu**: Kiểm tra regex.\n"
            "- **Tiêu chuẩn nghiệm thu**: Dòng trạng thái đổi đúng.\n\n"
        )
        try:
            with tempfile.TemporaryDirectory() as tmp:
                path = Path(tmp) / "RESEARCH_BACKLOG.md"
                path.write_text("# Backlog\n\n## Danh sách đề tài đang chờ giải quyết\n\n" + block, encoding="utf-8")
                researcher.RESEARCH_BACKLOG = path
                researcher.mark_topic_completed("TOPIC-20261203-abc123")
                completed = path.read_text(encoding="utf-8")
                self.assertIn("`COMPLETED` ✅", completed)
                self.assertNotIn("`PENDING_RESEARCH`", completed)

                path.write_text("# Backlog\n\n" + block, encoding="utf-8")
                researcher.mark_topic_blocked("TOPIC-20261203-abc123", "thử circuit breaker")
                blocked = path.read_text(encoding="utf-8")
                self.assertIn("`BLOCKED` ⚠️", blocked)
                self.assertIn("thử circuit breaker", blocked)
        finally:
            researcher.RESEARCH_BACKLOG = original

    def test_extract_orders_pending_and_skips_closed_blocks(self):
        original = researcher.RESEARCH_BACKLOG
        sample = """# Backlog

### [P2] TOPIC-20261203-0000a2: Việc sau
- **Trạng thái**: `PENDING_RESEARCH` ⏳

### [P0] TOPIC-20261203-0000a0: Việc trước
- **Trạng thái**: `PENDING_RESEARCH` ⏳

### [P0] TOPIC-20261203-0000ff: Đã xong
- **Trạng thái**: `COMPLETED` ✅

### [P1] TOPIC-20261203-0000bb: Đang chặn
- **Trạng thái**: `BLOCKED` ⚠️
"""
        try:
            with tempfile.TemporaryDirectory() as tmp:
                path = Path(tmp) / "RESEARCH_BACKLOG.md"
                path.write_text(sample, encoding="utf-8")
                researcher.RESEARCH_BACKLOG = path
                with patch("researcher.subprocess.run") as run:
                    items = researcher.extract_backlog_items()
                run.assert_not_called()
                self.assertEqual(
                    [item["topic_id"] for item in items],
                    ["TOPIC-20261203-0000a0", "TOPIC-20261203-0000a2"],
                )
        finally:
            researcher.RESEARCH_BACKLOG = original


if __name__ == "__main__":
    unittest.main()
