#!/usr/bin/env python3
"""Minimal host-side HTTP bridge to launch Hermes deep research from thoth-ui."""

from __future__ import annotations

import json
import os
import shutil
import signal
import subprocess
import threading
import time
import uuid
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from typing import Any

REPO_ROOT = Path(__file__).resolve().parent.parent
LOG_DIR = Path(os.environ.get("THOTH_BRIDGE_LOG_DIR", "/tmp/thoth-hermes-jobs"))
JOBS_FILE = LOG_DIR / "jobs.json"
HOST = os.environ.get("THOTH_BRIDGE_HOST", "127.0.0.1")
PORT = int(os.environ.get("THOTH_BRIDGE_PORT", "9932"))
ALLOWED_PROFILES = {"thoth-local", "thoth-cloud"}

JOBS: dict[str, dict[str, Any]] = {}
JOBS_LOCK = threading.Lock()


def is_pid_alive(pid: int | None) -> bool:
    if not pid or pid <= 0:
        return False
    try:
        os.kill(pid, 0)
        return True
    except ProcessLookupError:
        return False
    except PermissionError:
        return True


def save_jobs_locked() -> None:
    LOG_DIR.mkdir(parents=True, exist_ok=True)
    tmp_path = JOBS_FILE.with_suffix(".json.tmp")
    tmp_path.write_text(json.dumps(JOBS, indent=2), encoding="utf-8")
    os.replace(tmp_path, JOBS_FILE)


def load_jobs() -> None:
    if not JOBS_FILE.is_file():
        return
    try:
        loaded = json.loads(JOBS_FILE.read_text(encoding="utf-8"))
    except Exception:
        return
    if not isinstance(loaded, dict):
        return
    with JOBS_LOCK:
        JOBS.clear()
        for jid, job in loaded.items():
            if not isinstance(job, dict):
                continue
            if job.get("status") == "running" and not is_pid_alive(job.get("pid")):
                job["status"] = "failed"
                job["finished_at"] = job.get("finished_at") or time.strftime(
                    "%Y-%m-%dT%H:%M:%SZ", time.gmtime()
                )
            JOBS[jid] = job
        save_jobs_locked()


def build_prompt(
    topic_slug: str,
    topic_name: str,
    question: str,
    target_papers: int,
    question_id: str | None = None,
    guidance: str | None = None,
    action: str | None = None,
) -> str:
    if action == "refresh_topic":
        guidance_line = f"- Focus / guidance: {guidance}\n" if guidance else ""
        return (
            "Run the library-refresh skill for the following topic.\n"
            f"- Topic slug: {topic_slug}\n"
            f"- Topic name: {topic_name}\n"
            f"- Target new papers to discover: {target_papers}\n"
            f"{guidance_line}\n"
            "Instructions:\n"
            f"1. Inspect `thoth topic papers --slug {topic_slug}` and `thoth question list --topic {topic_slug}`.\n"
            f"2. Search for {target_papers} new relevant papers and add them at the topic level (`thoth paper add --topic {topic_slug}`).\n"
            "3. Update any relevant existing prompts (including the topic Overview) with the new papers, save updated standalone reports, and record a summary via `thoth change log`."
        )

    if question_id:
        guidance_line = f"- Additional focus / guidance: {guidance}\n" if guidance else ""
        return (
            "Extend an existing research question using the 5-step research-workflow skill.\n"
            f"- Topic slug: {topic_slug}\n"
            f"- Topic name: {topic_name}\n"
            f"- Existing question_id: {question_id}\n"
            f"- Research question: {question}\n"
            f"- Additional papers to add and analyze: {target_papers}\n"
            f"{guidance_line}\n"
            "Instructions:\n"
            "1. Do NOT run `thoth topic create` or `thoth question create`.\n"
            f"2. Run `thoth question status --id {question_id}` and `thoth question context --id {question_id}` first to see all existing papers and analyses.\n"
            f"3. Check `thoth library search` for relevant papers already in the database before calling `thoth search` externally, then add and analyze {target_papers} additional papers not already analyzed for this question (`thoth paper add --question-id {question_id}`, `thoth paper select`, `thoth paper fetch`, `thoth analysis save`).\n"
            f"4. Load the updated `thoth question context --id {question_id}` and compile a cohesive, standalone Markdown report integrating all evidence into one unified narrative. Do not include meta-commentary about paper counts (e.g. '{target_papers} papers'), rounds, extensions, or revisions—write as a single authoritative synthesis answering the research question, then run `thoth report save --question-id {question_id}`."
        )

    return (
        "Run the 5-step research-workflow skill for the following research request.\n"
        f"- Suggested topic name: {topic_name} (slug: {topic_slug}) — feel free to use a cleaner 2-3 word domain topic name/slug if creating a new topic.\n"
        f"- User research prompt: {question}\n"
        f"- Target paper count: {target_papers}\n\n"
        "Instructions:\n"
        "1. First run `thoth topic list` and `thoth question list` to confirm whether an existing question already covers this request; if so, extend that `question_id` instead of creating a duplicate.\n"
        "2. Otherwise, refine the user prompt into a crisp, focused academic research question, create a concise domain-named topic (if needed) and question, check `thoth library search` for existing papers in the database before searching externally with `thoth search`, then complete all 5 steps through the `thoth` CLI and save a cohesive, standalone cited Markdown report."
    )


def watch_job(job_id: str, proc: subprocess.Popen[bytes], log_file: Any) -> None:
    rc = proc.wait()
    try:
        log_file.close()
    except Exception:
        pass
    with JOBS_LOCK:
        job = JOBS.get(job_id)
        if job is not None:
            if job.get("status") == "running":
                job["status"] = "completed" if rc == 0 else "failed"
            job["returncode"] = rc
            job["finished_at"] = time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime())
            save_jobs_locked()


def read_agent_log_tail(profile: str, offset: int, max_lines: int = 80) -> str:
    agent_log = Path.home() / ".hermes" / "profiles" / profile / "logs" / "agent.log"
    if not agent_log.is_file():
        return ""
    try:
        size = agent_log.stat().st_size
        start = max(0, min(offset, size))
        with open(agent_log, "rb") as f:
            f.seek(start)
            chunk = f.read().decode("utf-8", errors="replace")
    except OSError:
        return ""

    noisy = ("tools.registry: check_fn", "check_image_generation_requirements")
    lines = [
        line
        for line in chunk.splitlines()
        if line.strip() and not any(n in line for n in noisy)
    ]
    return "\n".join(lines[-max_lines:])


def read_log_tail(log_path: Path, profile: str = "", agent_offset: int = 0, max_lines: int = 120) -> str:
    stdout_text = ""
    if log_path.is_file():
        stdout_text = log_path.read_text(encoding="utf-8", errors="replace").strip()
    if stdout_text:
        lines = stdout_text.splitlines()
        return "\n".join(lines[-max_lines:])
    if profile:
        return read_agent_log_tail(profile, agent_offset, max_lines=max_lines)
    return ""


class BridgeHandler(BaseHTTPRequestHandler):
    def _send_json(self, code: int, payload: Any) -> None:
        body = json.dumps(payload).encode("utf-8")
        self.send_response(code)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def log_message(self, format: str, *args: Any) -> None:
        # Keep stdout quiet except startup and errors.
        pass

    def do_GET(self) -> None:
        if self.path == "/health":
            hermes_path = shutil.which(
                "hermes",
                path=f"{Path.home() / '.local/bin'}:{os.environ.get('PATH', '')}",
            )
            self._send_json(
                200,
                {
                    "status": "ok",
                    "hermes_installed": bool(hermes_path),
                },
            )
            return

        if self.path == "/jobs":
            with JOBS_LOCK:
                items = list(JOBS.values())
            items.sort(key=lambda j: j["started_at"], reverse=True)
            self._send_json(200, items)
            return

        if self.path.startswith("/jobs/"):
            job_id = self.path.removeprefix("/jobs/").strip("/")
            with JOBS_LOCK:
                job = JOBS.get(job_id)
                snapshot = dict(job) if job else None
            if snapshot is None:
                self._send_json(404, {"detail": "Job not found"})
                return
            snapshot["log_tail"] = read_log_tail(
                Path(snapshot["log_path"]),
                profile=snapshot.get("profile", ""),
                agent_offset=int(snapshot.get("agent_log_offset", 0)),
            )
            self._send_json(200, snapshot)
            return

        self._send_json(404, {"detail": "Not found"})

    def do_POST(self) -> None:
        if self.path.startswith("/jobs/") and self.path.endswith("/stop"):
            job_id = self.path.removeprefix("/jobs/").removesuffix("/stop").strip("/")
            with JOBS_LOCK:
                job = JOBS.get(job_id)
                if job is None:
                    self._send_json(404, {"detail": "Job not found"})
                    return
                pid = job.get("pid")
                if job.get("status") == "running" and is_pid_alive(pid):
                    try:
                        os.killpg(pid, signal.SIGTERM)
                    except ProcessLookupError:
                        pass
                job["status"] = "stopped"
                job["finished_at"] = time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime())
                save_jobs_locked()
                snapshot = dict(job)
            self._send_json(200, snapshot)
            return

        if self.path != "/run":
            self._send_json(404, {"detail": "Not found"})
            return

        length = int(self.headers.get("Content-Length", "0"))
        raw = self.rfile.read(length) if length > 0 else b"{}"
        try:
            data = json.loads(raw.decode("utf-8"))
        except Exception:
            self._send_json(400, {"detail": "Invalid JSON body"})
            return

        profile = str(data.get("profile") or "thoth-local").strip()
        if profile not in ALLOWED_PROFILES:
            self._send_json(400, {"detail": f"Invalid profile: {profile}"})
            return

        if profile == "thoth-local":
            with JOBS_LOCK:
                active_local = next(
                    (
                        j
                        for j in JOBS.values()
                        if j.get("profile") == "thoth-local"
                        and j.get("status") == "running"
                        and is_pid_alive(j.get("pid"))
                    ),
                    None,
                )
            if active_local is not None:
                self._send_json(
                    409,
                    {
                        "detail": (
                            f"A thoth-local job ({active_local['job_id']}) is already running. "
                            "Wait for it to finish, stop it, or switch to thoth-cloud."
                        )
                    },
                )
                return

        question = str(data.get("question") or "").strip()
        if not question:
            self._send_json(400, {"detail": "question is required"})
            return

        topic_name = str(data.get("topic_name") or "").strip()
        topic_slug = str(data.get("topic_slug") or "").strip()
        if not topic_slug and topic_name:
            topic_slug = "-".join(
                "".join(ch.lower() if ch.isalnum() else " " for ch in topic_name).split()
            )
        if not topic_slug:
            topic_slug = f"research-{uuid.uuid4().hex[:6]}"
        if not topic_name:
            topic_name = topic_slug.replace("-", " ").title()

        question_id = str(data.get("question_id") or "").strip() or None
        guidance = str(data.get("guidance") or "").strip() or None
        model = str(data.get("model") or "").strip() or None
        action = str(data.get("action") or "").strip() or None

        try:
            target_papers = max(1, min(20, int(data.get("target_papers") or 5)))
        except (TypeError, ValueError):
            target_papers = 5

        LOG_DIR.mkdir(parents=True, exist_ok=True)
        job_id = uuid.uuid4().hex[:12]
        log_path = LOG_DIR / f"{job_id}.log"
        prompt = build_prompt(
            topic_slug,
            topic_name,
            question,
            target_papers,
            question_id=question_id,
            guidance=guidance,
            action=action,
        )

        skill_name = "library-refresh" if action == "refresh_topic" else "research-workflow"
        cmd = [
            "hermes",
            "-p",
            profile,
            "--yolo",
            "--skills",
            skill_name,
            "--in",
            str(REPO_ROOT),
        ]
        if model:
            cmd.extend(["-m", model])
        cmd.extend(["-z", prompt])

        log_file = open(log_path, "wb")
        env = os.environ.copy()
        env["PATH"] = f"{Path.home() / '.local/bin'}:{env.get('PATH', '')}"

        try:
            proc = subprocess.Popen(
                cmd,
                cwd=str(REPO_ROOT),
                stdout=log_file,
                stderr=subprocess.STDOUT,
                env=env,
                start_new_session=True,
            )
        except Exception as exc:
            log_file.close()
            self._send_json(500, {"detail": f"Failed to start hermes: {exc}"})
            return

        agent_log_path = Path.home() / ".hermes" / "profiles" / profile / "logs" / "agent.log"
        agent_log_offset = agent_log_path.stat().st_size if agent_log_path.is_file() else 0

        job = {
            "job_id": job_id,
            "profile": profile,
            "model": model,
            "topic_slug": topic_slug,
            "topic_name": topic_name,
            "question_id": question_id,
            "question": question,
            "target_papers": target_papers,
            "status": "running",
            "pid": proc.pid,
            "returncode": None,
            "started_at": time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime()),
            "finished_at": None,
            "log_path": str(log_path),
            "agent_log_offset": agent_log_offset,
        }
        with JOBS_LOCK:
            JOBS[job_id] = job
            save_jobs_locked()

        threading.Thread(
            target=watch_job,
            args=(job_id, proc, log_file),
            daemon=True,
        ).start()

        self._send_json(202, job)


def main() -> None:
    load_jobs()
    server = ThreadingHTTPServer((HOST, PORT), BridgeHandler)
    print(f"Thoth Hermes bridge listening on http://{HOST}:{PORT}", flush=True)
    server.serve_forever()


if __name__ == "__main__":
    main()
