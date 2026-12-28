# Thoth TODOs

## Host Setup
- [x] **Install Docker** (via Colima) and verify `docker compose up -d` starts `thoth-db` (`pgvector/pgvector:pg17`) cleanly.
- [x] **Install & configure Hermes Agent**, then run `./scripts/link-profile.sh` to symlink `hermes/config.{local,cloud}.yaml`, `hermes/soul.md`, and `skills/` into `~/.hermes/profiles/thoth-local` and `~/.hermes/profiles/thoth-cloud`.
- [ ] **Install Zotero** (for future optional sync using the nullable `papers.zotero_key` column; out of scope for v1).

## Future Enhancements
- [ ] Add authentication / shared token between `thoth-ui` and `scripts/hermes-bridge.py` before exposing beyond `127.0.0.1`.
- [ ] Stream token output in **Quick Q&A** (`POST /api/chat`) instead of waiting for full completion.
- [ ] Add optional `OPENALEX_EMAIL` / `mailto` query parameter in `cli/src/search.rs` to use OpenAlex's polite pool for higher rate limits.
- [ ] Add retry/backoff for arXiv `429 Too Many Requests` responses in `cli/src/search.rs`.
- [ ] Add optional `zotero` sync subcommand once Zotero is installed and local/API credentials are configured.
