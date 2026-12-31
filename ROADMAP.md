# Thoth Roadmap

Future work planned for transitioning Thoth from a single-user local setup to a multi-user server deployment.

## 1. Server Deployment & Kubernetes (Helm)

- [ ] **Helm Chart (`deploy/helm/thoth/`)**:
  - `thoth-ui` Deployment, Service, and Ingress (with TLS).
  - PostgreSQL (`pgvector/pgvector:pg17`) StatefulSet or external managed Postgres connection via Secret.
  - Shared `ReadWriteMany` PVC (or S3-compatible object storage) for `./data` (PDFs, Docling Markdown, and report artifacts).
  - Dedicated background **Hermes Worker** Deployment consuming a PostgreSQL job queue (`research_jobs` table) so `scripts/hermes-bridge.py` is no longer needed in server mode.
- [ ] **Containerize `thoth` CLI + Docling worker**: Bundle `thoth`, `hermes`, and `uvx docling` into a reproducible worker image for Kubernetes jobs/deployments.

## 2. Authentication & Multi-User Isolation

- [ ] **User Accounts & Auth**: Add OIDC / OAuth2 (or session-based auth) in `thoth-ui` so all UI and API routes require authentication.
- [ ] **Tenant / User Scoping in PostgreSQL**:
  - Add `users` table and `owner_id` foreign keys on `topics`, `research_questions`, `research_changes`, and `research_jobs`.
  - Enforce row-level ownership checks in `ui/app.py` and `thoth` CLI queries.
- [ ] **Bridge / Worker Auth**: Protect internal job-dispatch endpoints with a shared token (`THOTH_BRIDGE_TOKEN`) or eliminate HTTP dispatch via DB-backed job queue.

## 3. Inference & Provider Flexibility

- [ ] **Provider-Agnostic Cloud Presets**: Support configuring multiple named cloud profiles (OpenAI, Anthropic, OpenRouter, Gemini) cleanly from `.env` / Helm values without assuming Gemini defaults.
- [ ] **Streaming Quick Q&A**: Stream token responses over SSE in `POST /api/chat` for immediate feedback on long answers.

## 4. Literature Connectors & Scheduling

- [ ] **Scheduled `library-refresh` CronJob**: Helm CronJob (or local cron) running `hermes --skills library-refresh` periodically per topic and logging updates to `research_changes`.
- [ ] **OpenAlex polite pool & arXiv backoff**: Add optional `OPENALEX_EMAIL` / `mailto` and `429` retry/backoff in `cli/src/search.rs`.
- [ ] **Zotero MCP & Sync**: Configure Zotero MCP in `hermes/config.*.yaml` and add optional `thoth zotero sync` using `papers.zotero_key`.
