import json
import os
import re
from pathlib import Path
from typing import Any, Literal, Optional
from uuid import UUID

import httpx
import psycopg
from fastapi import FastAPI, HTTPException, Query
from fastapi.responses import FileResponse, HTMLResponse
from fastapi.staticfiles import StaticFiles
from psycopg.rows import dict_row
from pydantic import BaseModel

DATABASE_URL = os.environ.get(
    "DATABASE_URL",
    "postgresql://thoth_user:changeme@db:5432/thoth",
)
DATA_DIR = Path(os.environ.get("THOTH_DATA_DIR", "/app/data"))
HERMES_BRIDGE_URL = os.environ.get(
    "THOTH_HERMES_BRIDGE_URL",
    "http://host.docker.internal:9932",
).rstrip("/")

app = FastAPI(title="Thoth Research UI")
app.mount("/static", StaticFiles(directory=Path(__file__).parent / "static"), name="static")


def get_llm_config() -> dict[str, str]:
    provider = (os.environ.get("THOTH_LLM_PROVIDER") or "local").strip().lower()
    base_url_override = (os.environ.get("THOTH_LLM_BASE_URL") or "").strip().rstrip("/")
    model_override = (os.environ.get("THOTH_LLM_MODEL") or "").strip()

    if provider in ("cloud", "gemini"):
        return {
            "provider": "cloud",
            "base_url": base_url_override
            or (os.environ.get("THOTH_CLOUD_BASE_URL") or "").strip().rstrip("/")
            or "https://generativelanguage.googleapis.com/v1beta/openai",
            "model": model_override
            or (os.environ.get("THOTH_CLOUD_MODEL") or "").strip()
            or "gemini-2.5-pro",
            "api_key": (
                os.environ.get("THOTH_CLOUD_API_KEY")
                or os.environ.get("THOTH_LLM_API_KEY")
                or os.environ.get("GEMINI_API_KEY")
                or ""
            ).strip(),
        }
    return {
        "provider": "local",
        "base_url": base_url_override or "http://host.docker.internal:9931/v1",
        "model": model_override or "Qwen3.8-27B-UD-Q8_K_XL",
        "api_key": (os.environ.get("THOTH_LLM_API_KEY") or "not-needed").strip(),
    }


def get_conn() -> psycopg.Connection[Any]:
    return psycopg.connect(DATABASE_URL, row_factory=dict_row)


def resolve_data_file(stored_path: Optional[str], fallback_rel: str) -> Optional[Path]:
    candidates: list[Path] = []
    if stored_path:
        p = Path(stored_path)
        if p.is_absolute():
            candidates.append(p)
        else:
            parts = p.parts
            if parts and parts[0] in (".", "data"):
                trimmed = [part for part in parts if part not in (".", "data")]
                candidates.append(DATA_DIR.joinpath(*trimmed))
            candidates.append(DATA_DIR / p)
    candidates.append(DATA_DIR / fallback_rel)
    for candidate in candidates:
        if candidate.is_file():
            return candidate
    return None


@app.get("/", response_class=HTMLResponse)
def index() -> HTMLResponse:
    html_path = Path(__file__).parent / "static" / "index.html"
    return HTMLResponse(html_path.read_text(encoding="utf-8"))


@app.get("/api/health")
async def health() -> dict[str, Any]:
    with get_conn() as conn:
        conn.execute("SELECT 1").fetchone()
    cfg = get_llm_config()
    bridge_ok = False
    try:
        async with httpx.AsyncClient(timeout=1.5) as client:
            r = await client.get(f"{HERMES_BRIDGE_URL}/health")
            if r.status_code == 200:
                payload = r.json()
                bridge_ok = bool(payload.get("hermes_installed", True))
    except Exception:
        bridge_ok = False

    return {
        "status": "ok",
        "bridge_connected": bridge_ok,
        "llm": {
            "provider": cfg["provider"],
            "model": cfg["model"],
            "base_url": cfg["base_url"],
            "configured": bool(cfg["api_key"]) if cfg["provider"] == "cloud" else True,
        },
    }


@app.get("/api/topics")
def list_topics() -> list[dict[str, Any]]:
    with get_conn() as conn:
        rows = conn.execute(
            """
            SELECT t.id, t.slug, t.name, t.description, t.created_at,
                   COUNT(rq.id)::int AS question_count
            FROM topics t
            LEFT JOIN research_questions rq ON rq.topic_id = t.id
            GROUP BY t.id
            ORDER BY t.created_at DESC
            """
        ).fetchall()
    return rows


@app.delete("/api/topics/{slug}")
def delete_topic(slug: str) -> dict[str, Any]:
    with get_conn() as conn:
        row = conn.execute(
            "DELETE FROM topics WHERE slug = %s RETURNING id, slug",
            (slug,),
        ).fetchone()
        if not row:
            raise HTTPException(status_code=404, detail="Topic not found")
        conn.execute(
            "DELETE FROM papers p WHERE NOT EXISTS (SELECT 1 FROM question_papers qp WHERE qp.paper_id = p.id)"
        )
        conn.commit()
    return {"id": str(row["id"]), "deleted_slug": row["slug"]}


@app.get("/api/questions")
def list_questions(topic_id: Optional[UUID] = Query(default=None)) -> list[dict[str, Any]]:
    with get_conn() as conn:
        if topic_id is not None:
            rows = conn.execute(
                """
                SELECT rq.id, rq.topic_id, rq.question, rq.status, rq.target_paper_count, rq.is_overview, rq.created_at,
                       t.slug AS topic_slug, t.name AS topic_name,
                       EXISTS(SELECT 1 FROM reports r WHERE r.question_id = rq.id) AS has_report,
                       COUNT(qp.paper_id)::int AS paper_count
                FROM research_questions rq
                JOIN topics t ON t.id = rq.topic_id
                LEFT JOIN question_papers qp ON qp.question_id = rq.id
                WHERE rq.topic_id = %s
                GROUP BY rq.id, t.slug, t.name
                ORDER BY rq.is_overview DESC, rq.created_at DESC
                """,
                (topic_id,),
            ).fetchall()
        else:
            rows = conn.execute(
                """
                SELECT rq.id, rq.topic_id, rq.question, rq.status, rq.target_paper_count, rq.is_overview, rq.created_at,
                       t.slug AS topic_slug, t.name AS topic_name,
                       EXISTS(SELECT 1 FROM reports r WHERE r.question_id = rq.id) AS has_report,
                       COUNT(qp.paper_id)::int AS paper_count
                FROM research_questions rq
                JOIN topics t ON t.id = rq.topic_id
                LEFT JOIN question_papers qp ON qp.question_id = rq.id
                GROUP BY rq.id, t.slug, t.name
                ORDER BY rq.is_overview DESC, rq.created_at DESC
                """
            ).fetchall()
    return rows


@app.get("/api/questions/similar")
def find_similar_questions(q: str = Query(..., min_length=3)) -> list[dict[str, Any]]:
    stop_words = {
        "the", "and", "for", "with", "that", "this", "from", "what", "which",
        "how", "are", "was", "were", "does", "between", "into", "about", "terms",
    }
    query_tokens = {
        tok
        for tok in re.findall(r"[a-z0-9]{3,}", q.lower())
        if tok not in stop_words
    }
    if not query_tokens:
        return []

    with get_conn() as conn:
        rows = conn.execute(
            """
            SELECT rq.id, rq.topic_id, rq.question, rq.status, rq.target_paper_count,
                   t.slug AS topic_slug, t.name AS topic_name,
                   COUNT(qp.paper_id)::int AS paper_count
            FROM research_questions rq
            JOIN topics t ON t.id = rq.topic_id
            LEFT JOIN question_papers qp ON qp.question_id = rq.id
            GROUP BY rq.id, t.slug, t.name
            ORDER BY rq.created_at DESC
            """
        ).fetchall()

    scored: list[dict[str, Any]] = []
    for row in rows:
        target_tokens = {
            tok
            for tok in re.findall(r"[a-z0-9]{3,}", row["question"].lower())
            if tok not in stop_words
        }
        if not target_tokens:
            continue
        overlap = len(query_tokens & target_tokens)
        union = len(query_tokens | target_tokens)
        jaccard = overlap / union if union else 0.0
        containment = overlap / len(query_tokens)
        score = round(max(jaccard, containment * 0.85), 3)
        if overlap >= 2 or score >= 0.35:
            item = dict(row)
            item["similarity"] = score
            scored.append(item)

    scored.sort(key=lambda x: x["similarity"], reverse=True)
    return scored[:3]


@app.get("/api/questions/{question_id}")
def get_question_detail(
    question_id: UUID,
    version: Optional[int] = Query(default=None),
) -> dict[str, Any]:
    with get_conn() as conn:
        question = conn.execute(
            """
            SELECT rq.id, rq.topic_id, rq.question, rq.status, rq.target_paper_count, rq.is_overview, rq.created_at,
                   t.slug AS topic_slug, t.name AS topic_name, t.description AS topic_description
            FROM research_questions rq
            JOIN topics t ON t.id = rq.topic_id
            WHERE rq.id = %s
            """,
            (question_id,),
        ).fetchone()
        if not question:
            raise HTTPException(status_code=404, detail="Research question not found")

        versions_rows = conn.execute(
            """
            SELECT version
            FROM reports
            WHERE question_id = %s
            ORDER BY version DESC
            """,
            (question_id,),
        ).fetchall()
        versions = [r["version"] for r in versions_rows]

        if version is not None:
            report = conn.execute(
                """
                SELECT question_id, version, report_path, content_md, updated_at
                FROM reports
                WHERE question_id = %s AND version = %s
                """,
                (question_id, version),
            ).fetchone()
        else:
            report = conn.execute(
                """
                SELECT question_id, version, report_path, content_md, updated_at
                FROM reports
                WHERE question_id = %s
                ORDER BY version DESC
                LIMIT 1
                """,
                (question_id,),
            ).fetchone()

        if not report:
            fallback = resolve_data_file(
                None,
                f"reports/{question['topic_slug']}-{question_id}.md",
            )
            if fallback:
                report = {
                    "question_id": str(question_id),
                    "report_path": str(fallback),
                    "content_md": fallback.read_text(encoding="utf-8"),
                    "updated_at": None,
                }

        if question["is_overview"]:
            papers = conn.execute(
                """
                SELECT DISTINCT ON (p.id)
                       p.id, p.doi, p.arxiv_id, p.title, p.authors, p.abstract_text,
                       p.published_year, p.pdf_url, p.pdf_path, p.md_path,
                       COALESCE(qp.status, tp.status, 'discovered') AS link_status,
                       COALESCE(qp.relevance_note, tp.note) AS relevance_note,
                       COALESCE(qp.updated_at, tp.created_at) AS updated_at,
                       EXISTS(
                           SELECT 1 FROM paper_analyses pa2
                           JOIN research_questions rq2 ON rq2.id = pa2.question_id
                           WHERE pa2.paper_id = p.id AND rq2.topic_id = %s
                       ) AS has_analysis
                FROM papers p
                LEFT JOIN topic_papers tp
                  ON tp.paper_id = p.id AND tp.topic_id = %s
                LEFT JOIN question_papers qp
                  ON qp.paper_id = p.id
                  AND qp.question_id IN (SELECT id FROM research_questions WHERE topic_id = %s)
                WHERE tp.topic_id IS NOT NULL OR qp.question_id IS NOT NULL
                ORDER BY p.id, p.published_year DESC NULLS LAST, p.title ASC
                """,
                (question["topic_id"], question["topic_id"], question["topic_id"]),
            ).fetchall()
        else:
            papers = conn.execute(
                """
                SELECT p.id, p.doi, p.arxiv_id, p.title, p.authors, p.abstract_text,
                       p.published_year, p.pdf_url, p.pdf_path, p.md_path,
                       qp.status AS link_status, qp.relevance_note, qp.updated_at,
                       (pa.id IS NOT NULL) AS has_analysis
                FROM question_papers qp
                JOIN papers p ON p.id = qp.paper_id
                LEFT JOIN paper_analyses pa
                  ON pa.question_id = qp.question_id AND pa.paper_id = qp.paper_id
                WHERE qp.question_id = %s
                ORDER BY
                    CASE qp.status
                        WHEN 'analyzed' THEN 0
                        WHEN 'converted' THEN 1
                        WHEN 'selected' THEN 2
                        WHEN 'discovered' THEN 3
                        ELSE 4
                    END,
                    p.published_year DESC NULLS LAST,
                    p.title ASC
                """,
                (question_id,),
            ).fetchall()

        changes = conn.execute(
            """
            SELECT rc.id, rc.topic_id, rc.question_id, rc.change_type, rc.summary, rc.details, rc.created_at
            FROM research_changes rc
            WHERE rc.topic_id = %s
            ORDER BY rc.created_at DESC
            LIMIT 20
            """,
            (question["topic_id"],),
        ).fetchall()

    return {
        "question": question,
        "report": report,
        "versions": versions,
        "papers": papers,
        "changes": changes,
    }


@app.get("/api/papers/{paper_id}")
def get_paper_detail(
    paper_id: UUID,
    question_id: Optional[UUID] = Query(default=None),
) -> dict[str, Any]:
    with get_conn() as conn:
        paper = conn.execute(
            """
            SELECT id, doi, arxiv_id, title, authors, abstract_text, published_year,
                   pdf_url, pdf_path, md_path, content_sha256, created_at
            FROM papers
            WHERE id = %s
            """,
            (paper_id,),
        ).fetchone()
        if not paper:
            raise HTTPException(status_code=404, detail="Paper not found")

        if question_id is not None:
            analysis = conn.execute(
                """
                SELECT id, question_id, paper_id, summary, notes, citations, created_at
                FROM paper_analyses
                WHERE paper_id = %s AND question_id = %s
                """,
                (paper_id, question_id),
            ).fetchone()
        else:
            analysis = conn.execute(
                """
                SELECT id, question_id, paper_id, summary, notes, citations, created_at
                FROM paper_analyses
                WHERE paper_id = %s
                ORDER BY created_at DESC
                LIMIT 1
                """,
                (paper_id,),
            ).fetchone()

    md_file = resolve_data_file(paper.get("md_path"), f"papers/{paper_id}.md")
    pdf_file = resolve_data_file(paper.get("pdf_path"), f"papers/{paper_id}.pdf")

    md_content = None
    if md_file is not None:
        md_content = md_file.read_text(encoding="utf-8", errors="replace")

    return {
        "paper": paper,
        "analysis": analysis,
        "md_content": md_content,
        "has_pdf": pdf_file is not None,
    }


@app.get("/api/papers/{paper_id}/pdf")
def get_paper_pdf(paper_id: UUID) -> FileResponse:
    with get_conn() as conn:
        paper = conn.execute(
            "SELECT pdf_path, title FROM papers WHERE id = %s",
            (paper_id,),
        ).fetchone()
        if not paper:
            raise HTTPException(status_code=404, detail="Paper not found")

    pdf_file = resolve_data_file(paper.get("pdf_path"), f"papers/{paper_id}.pdf")
    if pdf_file is None:
        raise HTTPException(status_code=404, detail="PDF file not found on disk")

    return FileResponse(
        path=pdf_file,
        media_type="application/pdf",
        filename=f"{paper_id}.pdf",
    )


class RouteRequest(BaseModel):
    prompt: str
    active_question_id: Optional[UUID] = None
    provider: Optional[Literal["local", "cloud", "gemini"]] = None
    model: Optional[str] = None


def resolve_llm_config(
    provider_override: Optional[str] = None,
    model_override: Optional[str] = None,
) -> dict[str, str]:
    cfg = get_llm_config()
    if provider_override in ("cloud", "gemini"):
        return {
            "provider": "cloud",
            "base_url": (
                os.environ.get("THOTH_CLOUD_BASE_URL")
                or os.environ.get("THOTH_LLM_BASE_URL")
                or "https://generativelanguage.googleapis.com/v1beta/openai"
            ).strip().rstrip("/"),
            "model": (model_override or "").strip()
            or (os.environ.get("THOTH_CLOUD_MODEL") or "").strip()
            or "gemini-2.5-pro",
            "api_key": (
                os.environ.get("THOTH_CLOUD_API_KEY")
                or os.environ.get("THOTH_LLM_API_KEY")
                or os.environ.get("GEMINI_API_KEY")
                or ""
            ).strip(),
        }
    if provider_override == "local":
        return {
            "provider": "local",
            "base_url": (
                os.environ.get("THOTH_LLM_BASE_URL")
                or "http://host.docker.internal:9931/v1"
            ).strip().rstrip("/"),
            "model": (model_override or "").strip() or cfg["model"],
            "api_key": (os.environ.get("THOTH_LLM_API_KEY") or "not-needed").strip(),
        }
    if model_override:
        cfg["model"] = model_override.strip()
    return cfg


async def try_llm_route(
    text: str,
    questions: list[dict[str, Any]],
    topics: list[dict[str, Any]],
    provider: Optional[str],
    model: Optional[str],
) -> Optional[dict[str, Any]]:
    cfg = resolve_llm_config(provider, model)
    if cfg["provider"] == "cloud" and not cfg["api_key"]:
        return None

    q_by_id = {str(q["id"]): q for q in questions}
    t_by_slug = {t["slug"]: t for t in topics}

    topics_summary = "\n".join(
        f"- slug={t['slug']} | name={t['name']}" for t in topics[:20]
    ) or "(none)"
    questions_summary = "\n".join(
        f"- id={q['id']} | topic_slug={q['topic_slug']} | papers={q['paper_count']} | question={q['question']}"
        for q in questions[:25]
    ) or "(none)"

    sys_msg = (
        "You route academic research prompts for Thoth. Respond with ONLY valid JSON.\n"
        "Decide whether the prompt:\n"
        '1. "refresh_topic": asks to find more papers generally for an existing topic and update existing prompts\n'
        '2. "extend": extends or narrows one specific existing research prompt\n'
        '3. "new_question": is a distinct new research prompt under an existing topic\n'
        '4. "new_topic": requires a brand-new topic\n\n'
        "JSON schema:\n"
        '{"action": "refresh_topic"|"extend"|"new_question"|"new_topic", '
        '"question_id": "<uuid or null>", '
        '"topic_slug": "<existing slug or new kebab-case slug>", '
        '"topic_name": "<concise 2-3 word domain title>"}'
    )
    user_msg = (
        f"Existing topics:\n{topics_summary}\n\n"
        f"Existing questions:\n{questions_summary}\n\n"
        f"User prompt: {text}"
    )

    headers = {"Content-Type": "application/json"}
    if cfg["api_key"]:
        headers["Authorization"] = f"Bearer {cfg['api_key']}"

    try:
        async with httpx.AsyncClient(timeout=8.0) as client:
            resp = await client.post(
                f"{cfg['base_url']}/chat/completions",
                headers=headers,
                json={
                    "model": cfg["model"],
                    "temperature": 0.0,
                    "messages": [
                        {"role": "system", "content": sys_msg},
                        {"role": "user", "content": user_msg},
                    ],
                },
            )
            resp.raise_for_status()
            raw = resp.json()["choices"][0]["message"]["content"].strip()
    except Exception:
        return None

    match = re.search(r"\{[\s\S]*\}", raw)
    if not match:
        return None
    try:
        parsed = json.loads(match.group(0))
    except Exception:
        return None

    action = parsed.get("action")
    if action == "refresh_topic":
        slug = str(parsed.get("topic_slug") or "")
        t = t_by_slug.get(slug)
        if not t:
            return None
        return {
            "action": "refresh_topic",
            "topic_id": t["id"],
            "topic_slug": t["slug"],
            "topic_name": t["name"],
            "question_id": None,
            "question": text,
            "guidance": text,
        }
    if action == "extend":
        qid = str(parsed.get("question_id") or "")
        q = q_by_id.get(qid)
        if not q:
            return None
        return {
            "action": "extend",
            "score": 1.0,
            "topic_id": q["topic_id"],
            "topic_slug": q["topic_slug"],
            "topic_name": q["topic_name"],
            "question_id": q["id"],
            "question": q["question"],
            "paper_count": q["paper_count"],
            "guidance": text,
        }
    if action == "new_question":
        slug = str(parsed.get("topic_slug") or "")
        t = t_by_slug.get(slug)
        if not t:
            return None
        return {
            "action": "new_question",
            "topic_id": t["id"],
            "topic_slug": t["slug"],
            "topic_name": t["name"],
            "question_id": None,
            "question": text,
        }
    if action == "new_topic":
        t_name = str(parsed.get("topic_name") or "").strip()
        t_slug = str(parsed.get("topic_slug") or "").strip().lower()
        if not t_name:
            return None
        if not t_slug:
            t_slug = "-".join(re.findall(r"[a-z0-9]+", t_name.lower())) or "general-research"
        return {
            "action": "new_topic",
            "topic_id": None,
            "topic_slug": t_slug,
            "topic_name": t_name,
            "question_id": None,
            "question": text,
        }
    return None


@app.post("/api/research/route")
async def route_research_prompt(req: RouteRequest) -> dict[str, Any]:
    text = req.prompt.strip()
    if not text:
        raise HTTPException(status_code=400, detail="prompt is required")

    stop_words = {
        "the", "and", "for", "with", "that", "this", "from", "what", "which",
        "how", "are", "was", "were", "does", "between", "into", "about", "terms",
        "can", "you", "research", "find", "papers", "study", "studies", "more",
        "want", "need", "like", "looking", "some", "give", "tell", "help",
        "dealing", "best", "practices", "ways", "methods", "overview", "guide",
        "syndrome", "disease", "disorder", "condition", "treatment", "management",
        "care", "clinical", "evidence", "based", "long", "term",
    }
    query_tokens = {
        tok
        for tok in re.findall(r"[a-z0-9]{3,}", text.lower())
        if tok not in stop_words
    }

    with get_conn() as conn:
        questions = conn.execute(
            """
            SELECT rq.id, rq.topic_id, rq.question, rq.status,
                   t.slug AS topic_slug, t.name AS topic_name,
                   COUNT(qp.paper_id)::int AS paper_count
            FROM research_questions rq
            JOIN topics t ON t.id = rq.topic_id
            LEFT JOIN question_papers qp ON qp.question_id = rq.id
            GROUP BY rq.id, t.slug, t.name
            ORDER BY rq.created_at DESC
            """
        ).fetchall()
        topics = conn.execute(
            "SELECT id, slug, name, description FROM topics ORDER BY created_at DESC"
        ).fetchall()

    llm_decision = await try_llm_route(
        text, questions, topics, req.provider, req.model
    )
    if llm_decision is not None:
        return llm_decision

    best_q = None
    best_q_score = 0.0
    for row in questions:
        target_tokens = {
            tok
            for tok in re.findall(r"[a-z0-9]{3,}", row["question"].lower())
            if tok not in stop_words
        }
        topic_tokens = {
            tok
            for tok in re.findall(r"[a-z0-9]{3,}", row["topic_name"].lower())
            if tok not in stop_words
        }
        overlap = len(query_tokens & target_tokens)
        union = len(query_tokens | target_tokens)
        jaccard = overlap / union if union else 0.0
        containment = overlap / len(query_tokens) if query_tokens else 0.0
        score = max(jaccard, containment * 0.85)
        if score > best_q_score and overlap >= 2 and score >= 0.45:
            best_q_score = score
            best_q = row

    if best_q and best_q_score >= 0.45:
        return {
            "action": "extend",
            "score": round(best_q_score, 3),
            "topic_id": best_q["topic_id"],
            "topic_slug": best_q["topic_slug"],
            "topic_name": best_q["topic_name"],
            "question_id": best_q["id"],
            "question": best_q["question"],
            "paper_count": best_q["paper_count"],
            "guidance": text,
        }

    best_t = None
    best_t_hits = 0
    for t in topics:
        t_tokens = {
            tok
            for tok in re.findall(
                r"[a-z0-9]{3,}",
                f"{t['name']} {t['slug']} {t.get('description') or ''}".lower(),
            )
            if tok not in stop_words
        }
        hits = len(query_tokens & t_tokens)
        if hits > best_t_hits:
            best_t_hits = hits
            best_t = t

    if best_t and best_t_hits >= 1:
        lower = text.lower()
        wants_refresh = any(
            kw in lower
            for kw in ("more papers", "find papers", "refresh", "update existing", "new papers")
        )
        if wants_refresh:
            return {
                "action": "refresh_topic",
                "topic_id": best_t["id"],
                "topic_slug": best_t["slug"],
                "topic_name": best_t["name"],
                "question_id": None,
                "question": text,
                "guidance": text,
            }
        return {
            "action": "new_question",
            "topic_id": best_t["id"],
            "topic_slug": best_t["slug"],
            "topic_name": best_t["name"],
            "question_id": None,
            "question": text,
        }

    raw_words = [
        w
        for w in re.findall(r"[A-Za-z0-9-]+", text)
        if w.lower() not in stop_words and len(w) > 2
    ]
    # Prefer proper-noun/domain words (uppercase/hyphenated) if present
    domain_words = [w for w in raw_words if any(c.isupper() for c in w) or "-" in w]
    words = (domain_words or raw_words)[:3]
    topic_name = " ".join(w if any(c.isupper() for c in w[1:]) else w.title() for w in words) if words else "General Research"
    topic_slug = "-".join(w.lower() for w in words) if words else "general-research"

    return {
        "action": "new_topic",
        "topic_id": None,
        "topic_slug": topic_slug,
        "topic_name": topic_name,
        "question_id": None,
        "question": text,
    }


class DeepResearchRequest(BaseModel):
    topic_name: str
    topic_slug: Optional[str] = None
    question_id: Optional[UUID] = None
    question: str
    guidance: Optional[str] = None
    target_papers: int = 5
    profile: Literal["thoth-local", "thoth-cloud"] = "thoth-local"
    model: Optional[str] = None
    action: Optional[Literal["research", "refresh_topic"]] = "research"


@app.get("/api/research/models")
async def list_research_models() -> dict[str, Any]:
    local_models: list[str] = []
    local_base = (
        os.environ.get("THOTH_LLM_BASE_URL") or "http://host.docker.internal:9931/v1"
    ).strip().rstrip("/")
    try:
        async with httpx.AsyncClient(timeout=1.5) as client:
            resp = await client.get(f"{local_base}/models")
            if resp.status_code == 200:
                data = resp.json()
                local_models = [
                    m["id"]
                    for m in data.get("data", [])
                    if isinstance(m, dict) and m.get("id")
                ]
    except Exception:
        pass

    default_local = (
        os.environ.get("THOTH_LLM_MODEL") or "Qwen3.8-27B-UD-Q8_K_XL"
    ).strip()
    if default_local and default_local not in local_models:
        local_models.append(default_local)

    raw_cloud = (os.environ.get("THOTH_CLOUD_MODELS") or "").strip()
    cloud_models = (
        [m.strip() for m in raw_cloud.split(",") if m.strip()]
        if raw_cloud
        else ["gemini-2.5-pro", "gemini-2.5-flash"]
    )

    return {
        "thoth-local": local_models,
        "thoth-cloud": cloud_models,
    }


@app.post("/api/research/start")
async def start_deep_research(req: DeepResearchRequest) -> dict[str, Any]:
    try:
        async with httpx.AsyncClient(timeout=5.0) as client:
            resp = await client.post(
                f"{HERMES_BRIDGE_URL}/run",
                json=req.model_dump(mode="json"),
            )
            data = resp.json()
            if resp.status_code >= 400:
                raise HTTPException(
                    status_code=resp.status_code,
                    detail=data.get("detail", "Hermes bridge error"),
                )
            return data
    except httpx.ConnectError as exc:
        raise HTTPException(
            status_code=503,
            detail="Hermes bridge is not running. Start with ./scripts/start.sh on your Mac.",
        ) from exc


@app.get("/api/research/jobs")
async def list_research_jobs() -> list[dict[str, Any]]:
    try:
        async with httpx.AsyncClient(timeout=2.0) as client:
            resp = await client.get(f"{HERMES_BRIDGE_URL}/jobs")
            if resp.status_code == 200:
                return resp.json()
    except Exception:
        pass
    return []


@app.get("/api/research/jobs/{job_id}")
async def get_research_job(job_id: str) -> dict[str, Any]:
    try:
        async with httpx.AsyncClient(timeout=2.0) as client:
            resp = await client.get(f"{HERMES_BRIDGE_URL}/jobs/{job_id}")
            if resp.status_code == 404:
                raise HTTPException(status_code=404, detail="Job not found")
            resp.raise_for_status()
            return resp.json()
    except httpx.ConnectError as exc:
        raise HTTPException(
            status_code=503,
            detail="Hermes bridge is not running",
        ) from exc


@app.post("/api/research/jobs/{job_id}/stop")
async def stop_research_job(job_id: str) -> dict[str, Any]:
    try:
        async with httpx.AsyncClient(timeout=5.0) as client:
            resp = await client.post(f"{HERMES_BRIDGE_URL}/jobs/{job_id}/stop")
            if resp.status_code == 404:
                raise HTTPException(status_code=404, detail="Job not found")
            resp.raise_for_status()
            return resp.json()
    except httpx.ConnectError as exc:
        raise HTTPException(
            status_code=503,
            detail="Hermes bridge is not running",
        ) from exc


class ChatMessage(BaseModel):
    role: Literal["user", "assistant"]
    content: str


class ChatRequest(BaseModel):
    question_id: Optional[UUID] = None
    scope: Literal["auto", "question", "library"] = "auto"
    provider: Optional[Literal["local", "cloud", "gemini"]] = None
    model: Optional[str] = None
    messages: list[ChatMessage]


def build_shallow_context(
    conn: psycopg.Connection[Any],
    question_id: Optional[UUID],
    scope: str,
    user_query: str,
) -> tuple[str, list[dict[str, Any]]]:
    sources: list[dict[str, Any]] = []
    seen_pids: set[str] = set()
    chunks: list[str] = []

    if question_id is not None and scope in ("auto", "question"):
        q = conn.execute(
            """
            SELECT rq.id, rq.topic_id, rq.question, rq.is_overview, t.slug AS topic_slug, t.name AS topic_name
            FROM research_questions rq
            JOIN topics t ON t.id = rq.topic_id
            WHERE rq.id = %s
            """,
            (question_id,),
        ).fetchone()
        if q:
            chunks.append(
                f"## Active Question Context\nTopic: {q['topic_name']} ({q['topic_slug']})\nPrompt: {q['question']}"
            )

        report = conn.execute(
            """
            SELECT content_md
            FROM reports
            WHERE question_id = %s
            ORDER BY version DESC
            LIMIT 1
            """,
            (question_id,),
        ).fetchone()
        if report:
            chunks.append(f"### Saved Synthesis Report\n{report['content_md'][:10000]}")
        elif q:
            fallback = resolve_data_file(
                None,
                f"reports/{q['topic_slug']}-{question_id}.md",
            )
            if fallback:
                chunks.append(
                    f"### Saved Synthesis Report\n{fallback.read_text(encoding='utf-8')[:10000]}"
                )

        if q and q.get("is_overview"):
            analyses = conn.execute(
                """
                SELECT DISTINCT ON (pa.paper_id)
                       pa.paper_id, pa.summary, pa.notes, pa.citations,
                       p.title, p.published_year, p.doi, p.arxiv_id, p.abstract_text
                FROM paper_analyses pa
                JOIN papers p ON p.id = pa.paper_id
                JOIN research_questions rq ON rq.id = pa.question_id
                WHERE rq.topic_id = %s
                ORDER BY pa.paper_id, pa.created_at DESC
                """,
                (q["topic_id"],),
            ).fetchall()
        else:
            analyses = conn.execute(
                """
                SELECT pa.paper_id, pa.summary, pa.notes, pa.citations,
                       p.title, p.published_year, p.doi, p.arxiv_id, p.abstract_text
                FROM paper_analyses pa
                JOIN papers p ON p.id = pa.paper_id
                WHERE pa.question_id = %s
                ORDER BY pa.created_at ASC
                """,
                (question_id,),
            ).fetchall()
        for a in analyses:
            pid = str(a["paper_id"])
            if pid not in seen_pids:
                seen_pids.add(pid)
                sources.append(
                    {
                        "paper_id": pid,
                        "title": a["title"],
                        "published_year": a["published_year"],
                    }
                )
            chunks.append(
                f"### Paper [paper:{pid}] — {a['title']} ({a['published_year'] or 'n.d.'})\n"
                f"Summary: {a['summary']}\n"
                f"Notes: {a['notes']}\n"
                f"Citations: {a['citations']}"
            )

    if scope in ("auto", "library") or question_id is None:
        terms = [t for t in re.findall(r"[A-Za-z0-9_-]{3,}", user_query)][:5]
        if terms:
            patterns = [f"%{t}%" for t in terms]
            reports = conn.execute(
                """
                SELECT DISTINCT ON (r.question_id)
                       r.question_id, rq.question, t.name AS topic_name, LEFT(r.content_md, 3000) AS snippet
                FROM reports r
                JOIN research_questions rq ON rq.id = r.question_id
                JOIN topics t ON t.id = rq.topic_id
                WHERE (%s::uuid IS NULL OR r.question_id != %s::uuid)
                  AND (r.content_md ILIKE ANY(%s) OR rq.question ILIKE ANY(%s))
                ORDER BY r.question_id, r.version DESC
                LIMIT 3
                """,
                (question_id, question_id, patterns, patterns),
            ).fetchall()
            for r in reports:
                chunks.append(
                    f"## Related Library Report ({r['topic_name']} / {r['question']})\n{r['snippet']}"
                )

            analyses = conn.execute(
                """
                SELECT pa.paper_id, pa.summary, pa.notes, p.title, p.published_year
                FROM paper_analyses pa
                JOIN papers p ON p.id = pa.paper_id
                WHERE (%s::uuid IS NULL OR pa.question_id != %s::uuid)
                  AND (
                    pa.summary ILIKE ANY(%s)
                    OR pa.notes::text ILIKE ANY(%s)
                    OR p.title ILIKE ANY(%s)
                  )
                ORDER BY pa.created_at DESC
                LIMIT 5
                """,
                (question_id, question_id, patterns, patterns, patterns),
            ).fetchall()
            for a in analyses:
                pid = str(a["paper_id"])
                if pid not in seen_pids:
                    seen_pids.add(pid)
                    sources.append(
                        {
                            "paper_id": pid,
                            "title": a["title"],
                            "published_year": a["published_year"],
                        }
                    )
                chunks.append(
                    f"### Related Library Paper [paper:{pid}] — {a['title']} ({a['published_year'] or 'n.d.'})\n"
                    f"Summary: {a['summary']}\nNotes: {a['notes']}"
                )

    if not chunks:
        chunks.append("No matching research records were found in the Thoth database.")

    return "\n\n".join(chunks), sources


@app.post("/api/chat")
async def shallow_chat(req: ChatRequest) -> dict[str, Any]:
    if not req.messages:
        raise HTTPException(status_code=400, detail="messages must not be empty")

    latest_user = next(
        (m.content for m in reversed(req.messages) if m.role == "user"),
        req.messages[-1].content,
    )

    with get_conn() as conn:
        context_text, sources = build_shallow_context(
            conn,
            req.question_id,
            req.scope,
            latest_user,
        )

    cfg = resolve_llm_config(req.provider, req.model)

    if cfg["provider"] == "cloud" and not cfg["api_key"]:
        raise HTTPException(
            status_code=400,
            detail="Cloud API key is not set (THOTH_CLOUD_API_KEY, THOTH_LLM_API_KEY, or GEMINI_API_KEY)",
        )

    system_prompt = (
        "You are Thoth in shallow-research Q&A mode. "
        "Answer the user's question using ONLY the existing research context below from the Thoth database. "
        "Do not invent citations or facts outside the context. "
        "Cite supporting papers inline using [paper:<paper_id>] so the UI can link directly to the primary source. "
        "If the context does not contain the answer, say so clearly and suggest running deep research via Hermes.\n\n"
        f"=== EXISTING THOTH RESEARCH CONTEXT ===\n{context_text}"
    )

    payload = {
        "model": cfg["model"],
        "temperature": 0.2,
        "messages": [{"role": "system", "content": system_prompt}]
        + [{"role": m.role, "content": m.content} for m in req.messages[-12:]],
    }

    headers = {"Content-Type": "application/json"}
    if cfg["api_key"]:
        headers["Authorization"] = f"Bearer {cfg['api_key']}"

    url = f"{cfg['base_url']}/chat/completions"
    try:
        async with httpx.AsyncClient(timeout=120.0) as client:
            resp = await client.post(url, json=payload, headers=headers)
            resp.raise_for_status()
            data = resp.json()
    except httpx.ConnectError as exc:
        raise HTTPException(
            status_code=503,
            detail=f"Could not connect to {cfg['provider']} LLM at {cfg['base_url']}: {exc}",
        ) from exc
    except httpx.HTTPStatusError as exc:
        raise HTTPException(
            status_code=502,
            detail=f"LLM error ({exc.response.status_code}): {exc.response.text[:400]}",
        ) from exc

    reply = (
        data.get("choices", [{}])[0]
        .get("message", {})
        .get("content", "")
        .strip()
    )
    return {
        "reply": reply,
        "sources": sources,
        "provider": cfg["provider"],
        "model": cfg["model"],
    }


@app.get("/api/system")
def get_system_info() -> dict[str, Any]:
    with get_conn() as conn:
        cols = conn.execute(
            """
            SELECT table_name, column_name, data_type, is_nullable, column_default
            FROM information_schema.columns
            WHERE table_schema = 'public'
              AND table_name != '_sqlx_migrations'
            ORDER BY table_name ASC, ordinal_position ASC
            """
        ).fetchall()

        tables_map: dict[str, dict[str, Any]] = {}
        for c in cols:
            tname = c["table_name"]
            if tname not in tables_map:
                count_row = conn.execute(
                    f'SELECT COUNT(*)::int AS cnt FROM "{tname}"'
                ).fetchone()
                tables_map[tname] = {
                    "name": tname,
                    "row_count": count_row["cnt"] if count_row else 0,
                    "columns": [],
                }
            tables_map[tname]["columns"].append(
                {
                    "name": c["column_name"],
                    "type": c["data_type"],
                    "nullable": c["is_nullable"] == "YES",
                    "default": c["column_default"],
                }
            )

    def read_doc(path: Path) -> str:
        return path.read_text(encoding="utf-8") if path.is_file() else ""

    return {
        "tables": list(tables_map.values()),
        "playbooks": [
            {
                "title": "Research Workflow (Deep Research)",
                "path": "skills/research-workflow/SKILL.md",
                "content_md": read_doc(Path("/app/skills/research-workflow/SKILL.md")),
            },
            {
                "title": "Library Refresh (Topic Discovery & Cron)",
                "path": "skills/library-refresh/SKILL.md",
                "content_md": read_doc(Path("/app/skills/library-refresh/SKILL.md")),
            },
            {
                "title": "Shallow Research (DB-Only Q&A)",
                "path": "skills/shallow-research/SKILL.md",
                "content_md": read_doc(Path("/app/skills/shallow-research/SKILL.md")),
            },
            {
                "title": "Hermes Operating Contract (SOUL.md)",
                "path": "hermes/soul.md",
                "content_md": read_doc(Path("/app/hermes/soul.md")),
            },
        ],
    }
