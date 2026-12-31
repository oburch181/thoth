# Thoth

Local-first academic research pipeline, PostgreSQL knowledge store, and minimal research viewer.

## Architecture

```mermaid
flowchart LR
    User[User] --> UI[thoth-ui<br/>Docker :3000]
    User -.->|Optional CLI| Hermes[Hermes Agent<br/>thoth-local / thoth-cloud]

    UI -->|Start / stop deep research| Bridge[hermes-bridge.py<br/>Host :9932]
    Bridge -->|hermes -p ... -m ... -z| Hermes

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

    UI -->|Reports, analyses, chat, schema| DB
    UI -->|Primary-source Markdown & PDFs| Data
    UI -->|Playbooks & contract| Skills

    Hermes -.->|thoth-local| Llama[llama-server<br/>127.0.0.1:9931/v1]
    Hermes -.->|thoth-cloud| Cloud[Cloud LLM API]
    UI -.->|Topbar selector: local| Llama
    UI -.->|Topbar selector: cloud| Cloud
```

---

## Fresh Machine Setup

### Prerequisites

- **Docker** (Docker Desktop, OrbStack, or Colima)
- **Rust / Cargo** (or Nix) to build the `thoth` CLI
- **`uv` / `uvx`** for PDF-to-Markdown conversion (`uvx docling convert`)
- **Hermes Agent CLI** (`hermes` on `PATH`; the interactive TUI is not required because `hermes-bridge.py` runs `hermes -z` headlessly)
- **Inference backend**: local `llama-server` on `127.0.0.1:9931/v1` and/or a cloud LLM API key

### 1. Build and install the `thoth` CLI

```bash
cargo build --release --manifest-path cli/Cargo.toml
mkdir -p ~/.local/bin
ln -sfn "$(pwd)/cli/target/release/thoth" ~/.local/bin/thoth
```

Ensure `~/.local/bin` is on your `PATH`.

### 2. Configure `.env` and start the stack

```bash
cp -n .env.example .env
./scripts/start.sh
```

`./scripts/start.sh` verifies `hermes`, `thoth`, and `uvx` are on `PATH` (pass `--ui-only` to start only the database and viewer without Hermes), then starts:
- `thoth-db` (PostgreSQL 17) on `127.0.0.1:5432`
- `thoth-ui` on `http://127.0.0.1:3000`
- `scripts/hermes-bridge.py` on `127.0.0.1:9932` (persisting job state in `/tmp/thoth-hermes-jobs/jobs.json`)

To stop everything (preserving the PostgreSQL volume):

```bash
./scripts/stop.sh
```

### 3. Apply database migrations

```bash
thoth db migrate
```

### 4. Link Hermes profiles

```bash
./scripts/link-profile.sh
```

This symlinks `hermes/config.{local,cloud}.yaml`, `hermes/soul.md` (`SOUL.md`), and each skill folder (`skills/research-workflow`, `skills/shallow-research`) into `~/.hermes/profiles/thoth-local` and `~/.hermes/profiles/thoth-cloud`.

If using `thoth-cloud`, configure your cloud provider credentials in `~/.hermes/profiles/thoth-cloud/.env` (for Hermes) and in `.env` (`THOTH_CLOUD_API_KEY` or `GEMINI_API_KEY` for `thoth-ui`).

---

## Using Thoth

### Web UI (`http://127.0.0.1:3000`)

- **Topbar selectors**: Pick a **Topic**, **Prompt**, **Report Version** (when multiple versions exist), and the shared **Profile & Model** (`local` or `cloud`), which applies to both **+ Deep Research** and **Quick Q&A** and persists in `localStorage`.
- **+ Deep Research**: Enter any research prompt. The router checks existing topics/prompts (via the active LLM with keyword fallback) to decide whether to extend an existing prompt, add a prompt to an existing topic, or create a new topic (editable inline before launch). Active runs show a 5-step progress bar, recent paper updates, a live auto-scrolling log drawer, and a **Stop** button.
- **Report & Primary Sources tabs**: View the rendered Markdown report with clickable `[paper:<uuid>]` citations that open paper metadata, structured analyses, converted Markdown, and PDFs.
- **Schema & Playbook tab**: View the live `research-workflow` / `shallow-research` playbooks, `SOUL.md` contract, and PostgreSQL schema.
- **Quick Q&A (Existing DB)**: Ask questions answered strictly from stored reports, analyses, and papers without starting deep research.

### Swapping the UI default LLM via Docker Compose

The UI defaults to local `llama-server` (`http://host.docker.internal:9931/v1`). You can switch models live in the topbar, or change the container default:

```bash
THOTH_LLM_PROVIDER=cloud THOTH_CLOUD_API_KEY="your-key" docker compose up -d ui
```

Switch back to local:

```bash
THOTH_LLM_PROVIDER=local docker compose up -d ui
```

Optional overrides: `THOTH_LLM_MODEL`, `THOTH_LLM_BASE_URL`, `THOTH_CLOUD_MODELS`, and `THOTH_CLOUD_BASE_URL`.

---

## Roadmap

See [ROADMAP.md](ROADMAP.md) for planned server-deployment work (authentication, multi-user isolation, Helm chart, and literature connectors).

### Running Hermes directly in a terminal (optional)

```bash
hermes -p thoth-local
# or
hermes -p thoth-cloud
```

---

## Verification and Tests

1. **CLI unit + PostgreSQL 17 integration tests**:
   ```bash
   ./scripts/test-integration.sh
   ```
2. **UI & bridge unit tests**:
   ```bash
   docker run --rm -v "$(pwd)":/repo -w /repo thoth-ui python3 -m unittest discover -s ui/tests -v
   ```
