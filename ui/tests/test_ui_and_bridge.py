import importlib.util
import json
import sys
import tempfile
import unittest
from pathlib import Path
from unittest.mock import AsyncMock, MagicMock, patch
from uuid import uuid4

from fastapi.testclient import TestClient

REPO_ROOT = Path(__file__).resolve().parent.parent.parent
sys.path.insert(0, str(REPO_ROOT / "ui"))

import app as ui_app  # noqa: E402


def load_bridge_module():
    spec = importlib.util.spec_from_file_location(
        "hermes_bridge",
        REPO_ROOT / "scripts" / "hermes-bridge.py",
    )
    mod = importlib.util.module_from_spec(spec)
    assert spec.loader is not None
    spec.loader.exec_module(mod)
    return mod


class FakeCursorResult:
    def __init__(self, one=None, all_rows=None):
        self._one = one
        self._all = all_rows if all_rows is not None else []

    def fetchone(self):
        return self._one

    def fetchall(self):
        return self._all


class FakeConn:
    def __init__(self, handler):
        self._handler = handler
        self.committed = False

    def __enter__(self):
        return self

    def __exit__(self, *args):
        return False

    def execute(self, sql, params=None):
        return self._handler(sql, params)

    def commit(self):
        self.committed = True


class UiAppTests(unittest.TestCase):
    def setUp(self):
        self.client = TestClient(ui_app.app)

    def test_route_uses_llm_when_valid_and_falls_back_when_offline(self):
        qid = uuid4()
        tid = uuid4()
        questions = [
            {
                "id": qid,
                "topic_id": tid,
                "question": "What are the trade-offs between stimulant and non-stimulant ADHD medications?",
                "status": "synthesized",
                "topic_slug": "adhd-medication",
                "topic_name": "ADHD Medication",
                "paper_count": 15,
            }
        ]
        topics = [
            {
                "id": tid,
                "slug": "adhd-medication",
                "name": "ADHD Medication",
                "description": None,
            }
        ]

        def handler(sql, params=None):
            if "FROM research_questions" in sql:
                return FakeCursorResult(all_rows=questions)
            if "FROM topics" in sql:
                return FakeCursorResult(all_rows=topics)
            return FakeCursorResult()

        # 1. Valid LLM decision
        llm_choice = {
            "action": "new_topic",
            "topic_slug": "marfan-syndrome",
            "topic_name": "Marfan Syndrome",
            "question_id": None,
        }
        with (
            patch.object(ui_app, "get_conn", return_value=FakeConn(handler)),
            patch.object(
                ui_app,
                "try_llm_route",
                new=AsyncMock(
                    return_value={
                        **llm_choice,
                        "topic_id": None,
                        "question": "Best practices for Marfan syndrome?",
                    }
                ),
            ),
        ):
            res = self.client.post(
                "/api/research/route",
                json={"prompt": "Best practices for Marfan syndrome?"},
            )
            self.assertEqual(res.status_code, 200)
            self.assertEqual(res.json()["action"], "new_topic")
            self.assertEqual(res.json()["topic_name"], "Marfan Syndrome")

        # 2. Fallback heuristic when LLM returns None
        with (
            patch.object(ui_app, "get_conn", return_value=FakeConn(handler)),
            patch.object(ui_app, "try_llm_route", new=AsyncMock(return_value=None)),
        ):
            res = self.client.post(
                "/api/research/route",
                json={"prompt": "I want some best practices for dealing with Marfan syndrome"},
            )
            self.assertEqual(res.status_code, 200)
            self.assertEqual(res.json()["action"], "new_topic")
            self.assertEqual(res.json()["topic_slug"], "marfan")

    def test_get_question_detail_returns_versions(self):
        qid = uuid4()
        tid = uuid4()

        def handler(sql, params=None):
            if "FROM research_questions rq" in sql:
                return FakeCursorResult(
                    one={
                        "id": qid,
                        "topic_id": tid,
                        "question": "Test question",
                        "status": "synthesized",
                        "target_paper_count": 5,
                        "is_overview": False,
                        "created_at": "2026-12-27T00:00:00Z",
                        "topic_slug": "test-topic",
                        "topic_name": "Test Topic",
                        "topic_description": None,
                    }
                )
            if "SELECT version" in sql:
                return FakeCursorResult(all_rows=[{"version": 2}, {"version": 1}])
            if "FROM reports" in sql:
                return FakeCursorResult(
                    one={
                        "question_id": qid,
                        "version": 1,
                        "report_path": "/app/data/reports/test.md",
                        "content_md": "# v1",
                        "updated_at": None,
                    }
                )
            if "FROM question_papers" in sql:
                return FakeCursorResult(all_rows=[])
            if "FROM research_changes" in sql:
                return FakeCursorResult(all_rows=[])
            return FakeCursorResult()

        with patch.object(ui_app, "get_conn", return_value=FakeConn(handler)):
            res = self.client.get(f"/api/questions/{qid}?version=1")
            self.assertEqual(res.status_code, 200)
            body = res.json()
            self.assertEqual(body["versions"], [2, 1])
            self.assertEqual(body["report"]["version"], 1)
            self.assertEqual(body["changes"], [])

    def test_delete_topic(self):
        tid = uuid4()
        conn = FakeConn(
            lambda sql, params=None: FakeCursorResult(
                one={"id": tid, "slug": "bad-topic"} if "DELETE FROM topics" in sql else None
            )
        )
        with patch.object(ui_app, "get_conn", return_value=conn):
            res = self.client.delete("/api/topics/bad-topic")
            self.assertEqual(res.status_code, 200)
            self.assertEqual(res.json()["deleted_slug"], "bad-topic")
            self.assertTrue(conn.committed)


class HermesBridgeTests(unittest.TestCase):
    def test_load_jobs_reconciles_dead_pids(self):
        bridge = load_bridge_module()
        with tempfile.TemporaryDirectory() as tmp:
            bridge.LOG_DIR = Path(tmp)
            bridge.JOBS_FILE = bridge.LOG_DIR / "jobs.json"
            bridge.JOBS_FILE.write_text(
                json.dumps(
                    {
                        "abc123": {
                            "job_id": "abc123",
                            "profile": "thoth-local",
                            "status": "running",
                            "pid": 99999999,
                            "started_at": "2026-12-27T00:00:00Z",
                        }
                    }
                ),
                encoding="utf-8",
            )
            with patch.object(bridge, "is_pid_alive", return_value=False):
                bridge.load_jobs()
            self.assertEqual(bridge.JOBS["abc123"]["status"], "failed")


if __name__ == "__main__":
    unittest.main()
