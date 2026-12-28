# Thoth

Local-first academic research pipeline, PostgreSQL knowledge store, and minimal research viewer.

## Architecture

```mermaid
flowchart LR
    User[User] --> UI[thoth-ui<br/>Docker :3000]
    User -.->|Optional CLI| Hermes[Hermes Agent<br/>thoth-local / thoth-cloud]

    UI -->|Start deep research| Bridge[hermes-bridge.py<br/>Host :9932]
    Bridge -->|hermes -p ... -z| Hermes

    subgraph Skills [Hermes Skills]
        Deep[research-workflow<br/>5-step deep research]
        Shallow[shallow-research<br/>DB-only Q&A]
    end

    Hermes --> Deep
    Hermes --> Shallow
    Deep --> CLI[thoth CLI<br/>Rust]
    Shallow --> CLI

    CLI -->|OpenAlex / arXiv| Ext[External Literature APIs]
    CLI -->|uvx docling| Data[./data<br/>PDFs, Markdown, Reports]
    CLI -->|SQLx| DB[(thoth-db<br/>PostgreSQL 17)]

    UI -->|Read reports, analyses, chat context| DB
    UI -->|Read primary-source Markdown & PDFs| Data

    Hermes -.->|thoth-local| Llama[llama-server<br/>127.0.0.1:9931/v1]
    Hermes -.->|thoth-cloud| Gemini[Gemini API]
    UI -.->|THOTH_LLM_PROVIDER=local default| Llama
    UI -.->|THOTH_LLM_PROVIDER=gemini| Gemini
```

## Quickstart

### 1. Start PostgreSQL, the UI, and the Hermes bridge

```bash
./scripts/start.sh
```

- PostgreSQL (`thoth-db`) runs on `127.0.0.1:5432`.
- Web UI (`thoth-ui`) runs on `http://127.0.0.1:3000`.
- Host bridge (`scripts/hermes-bridge.py`) runs on `127.0.0.1:9932` so **+ New Deep Research** in the UI can launch Hermes.
- To stop everything: `./scripts/stop.sh`.

### 2. Apply database migrations

```bash
thoth db migrate
```

### 3. Link Hermes profiles (if not already linked)

```bash
./scripts/link-profile.sh
```

This links `hermes/config.local.yaml`, `hermes/config.cloud.yaml`, `hermes/soul.md`, and `skills/` into `~/.hermes/profiles/thoth-local` and `~/.hermes/profiles/thoth-cloud`.

---

## Running Deep Research (Hermes)

- **Local (`llama-server` on `127.0.0.1:9931`)**:
  ```bash
  hermes -p thoth-local
  ```
  Override the model per session with `-m <model-name>`, or edit `hermes/config.local.yaml`.

- **Cloud (`gemini-2.5-pro`)**:
  ```bash
  hermes -p thoth-cloud
  ```

Hermes follows `skills/research-workflow/SKILL.md` for new research (discovery, PDF fetch/conversion via `uvx docling`, structured analysis, and synthesis report) and `skills/shallow-research/SKILL.md` for answering questions directly from existing database records.

---

## Running the UI and Swapping the Chat Backend

Open `http://127.0.0.1:3000` in your browser to:
- Click **+ New Deep Research** to launch a Hermes `research-workflow` run (`thoth-local` or `thoth-cloud`) and watch live progress from PostgreSQL.
- Select a **Topic** and **Research Question** to read the rendered synthesis report, with `[paper:<uuid>]` citations linked directly to the primary source (metadata, structured analysis, converted Markdown, and PDF).
- Ask questions in the **Quick Q&A (Existing DB)** chat panel scoped to the current question or the entire library without starting deep research.

The UI chat defaults to your local `llama-server` (`http://host.docker.internal:9931/v1`). To swap to Gemini with a single launch command:

```bash
THOTH_LLM_PROVIDER=gemini GEMINI_API_KEY="your-key" docker compose up -d ui
```

To switch back to `llama-server`:

```bash
THOTH_LLM_PROVIDER=local docker compose up -d ui
```

Optional overrides for either mode:
- `THOTH_LLM_MODEL` (defaults to `Qwen3.8-27B-UD-Q8_K_XL` for `local`, `gemini-2.5-pro` for `gemini`)
- `THOTH_LLM_BASE_URL` (defaults to `http://host.docker.internal:9931/v1` for `local`)

---

## Verification and Tests

Run the self-contained CLI unit and integration test suite (uses a temporary PostgreSQL 17 instance on port `55433`):

```bash
./scripts/test-integration.sh
```
