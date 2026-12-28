---
name: research-workflow
description: Execute the 5-step Thoth academic research pipeline from topic registration to cited Markdown report using the deterministic thoth CLI.
---

# Research workflow

Run every research task through this five-step pipeline. Always pass arguments explicitly, capture JSON stdout from `thoth`, and keep every state transition inside the CLI.

## Step 1: Assess, refine, and register the topic and question

Before creating anything new, inspect existing topics and questions in PostgreSQL:

```bash
thoth topic list
thoth question list
```

Decide whether the user's request belongs to an **existing research question** or needs a **new** one:
- **Extend existing**: If an existing question already covers the core topic and scope, reuse its `question_id` (skip `topic create` and `question create`), inspect `thoth question status --id <question_id>` and `thoth question context --id <question_id>`, and target new papers that address the specific gap or new angle.
- **New question (or topic)**: Refine conversational or broad user prompts into a sharp, well-scoped academic research question, then create the topic (if needed) and question and record the returned `question_id` and `target_paper_count`.

```bash
thoth topic create \
  --slug rag-eval \
  --name "RAG Evaluation" \
  --description "Methods and benchmarks for evaluating retrieval-augmented generation"

thoth question create \
  --topic rag-eval \
  --question "Which faithfulness metrics correlate best with human judgment in RAG?" \
  --target-papers 5
```

Check current progress, `target_paper_count`, and per-paper status at any point:

```bash
thoth question status --id <question_id>
```

## Step 2: Check existing library, then discover candidate papers

First search papers, analyses, and reports already stored in PostgreSQL so you reuse existing primary sources before searching externally:

```bash
thoth library search --query "<keywords>" --limit 15
```

If relevant papers already exist in the library, link them to the current `question_id` with `thoth paper add` (which deduplicates by DOI, arXiv ID, or title and preserves existing `md_path` files).

Only after checking the local library, search OpenAlex and arXiv through `thoth search` to fill any remaining gaps up to `target_paper_count`. You may supplement with web search when needed to locate DOIs, arXiv IDs, or direct PDF URLs.

```bash
thoth search \
  --query "faithfulness metrics retrieval augmented generation evaluation" \
  --limit 15 \
  --source all
```

Supported `--source` values are `openalex`, `arxiv`, and `all`.

Register each relevant candidate against the question with `thoth paper add`. Pass a JSON payload containing the paper metadata and record the returned `paper_id`.

```bash
thoth paper add \
  --question-id <question_id> \
  --json '{
    "title": "RAGAS: Automated Evaluation of Retrieval Augmented Generation",
    "authors": ["Shahul Es", "Jithin James", "Luis Espinosa-Anke", "Steven Schockaert"],
    "published_year": 2023,
    "arxiv_id": "2309.15217",
    "pdf_url": "https://arxiv.org/pdf/2309.15217",
    "abstract_text": "We introduce RAGAs, a framework for reference-free evaluation of RAG pipelines."
  }'
```

## Step 2a: Prefer fetchable PDFs before selecting

`thoth paper fetch` only succeeds on a real PDF; publisher landing pages, PMC viewer HTML, and 403/503 responses fail conversion ("not valid" / HTTP error) and there is no CLI command to update a paper's `pdf_url` afterwards. So verify candidate `pdf_url`s first with `curl -sIL <url>` and require `content-type: application/pdf` (HTTP 200). Prefer open-access hosts that serve PDFs directly (Frontiers, PLOS, university repositories) over Springer/ScienceDirect/PMC viewer links. If a duplicate `paper add` returns an existing `paper_id`, do not treat it as a new candidate — re-adding with a corrected URL will not fix the stored record. Treat a `curl` non-200 as uncertain, not decisive, for Frontiers `/pdf` URLs (they can return 204 to HEAD while `thoth paper fetch` still converts them); try the fetch once before discarding a Frontiers candidate. A 503 from Springer/BMC/PMC-viewer hosts is a reliable discard signal.

## Step 3: Select top papers

Review the discovered candidates and select the strongest papers up to `target_paper_count`. Record a brief selection rationale with `--note`. Select only fetchable papers; if a fetch fails after selection, add a replacement candidate and select it rather than retrying a bad URL indefinitely (one retry is enough to rule out a transient error). Add one spare candidate beyond the target and select/fetch it too, then keep the converted set — fetch failures are common enough that a spare is cheaper than a second discovery round. When the user asks for direct comparisons, search explicitly with `head-to-head`, `<drug A> vs <drug B>`, and `randomized` terms, and grade what you find in the analysis `limitations`: true head-to-head RCTs and single-dose crossover studies are direct; network/indirect comparisons, observational comparisons, combination-therapy comparators, and in-silico/modelled trials are not — never present the latter as direct head-to-head evidence.

```bash
thoth paper select \
  --question-id <question_id> \
  --paper-id <paper_id> \
  --note "Introduces faithfulness and context precision metrics with human correlation study"
```

## Step 4: Fetch, convert, read, and save structured analysis

Download the PDF and convert it to Markdown for each selected paper:

```bash
thoth paper fetch --paper-id <paper_id>
```

Read the Markdown file at the `md_path` returned in JSON stdout. Converted files may start mid-document (pages out of order), so grep the file for the key terms (drug names, effect sizes, guideline/hierarchy terms) instead of trusting the first screenful. Extract structured findings into a JSON file with top-level keys `summary`, `notes`, and `citations`:

```json
{
  "summary": "Concise synthesis of the paper's methods, datasets, and conclusions relevant to the question.",
  "notes": {
    "methodology": "Experimental setup, datasets, and baselines.",
    "key_findings": [
      "Specific quantitative or qualitative finding grounded in the paper."
    ],
    "limitations": [
      "Stated limitations or scope constraints."
    ]
  },
  "citations": [
    {
      "claim": "Specific claim extracted from the paper.",
      "location": "Section 4.2, Table 2"
    }
  ]
}
```

Save the analysis into PostgreSQL via the CLI:

```bash
thoth analysis save \
  --question-id <question_id> \
  --paper-id <paper_id> \
  --file /tmp/analysis-<paper_id>.json
```

Repeat Step 4 for every selected paper until `thoth question status --id <question_id>` shows all selected papers in `analyzed` status. Run analysis saves as their own terminal call, separate from status/context verification reads — a combined write-then-verify command can be blocked as one unit and lose the writes. Batching many `thoth analysis save` calls through a small Python script that shells out to the CLI and parses JSON stdout is acceptable; never batch the saves with the verification reads.

## Extension rounds (adding papers to an existing question)

When the user asks to add more papers to a study that already has a saved report, do not recreate the topic or question. Reuse the existing `question_id`: run `thoth question status` first, then repeat Steps 2-4 for the new candidates (add, select with a round-specific `--note`, fetch, read, `analysis save`), and finally regenerate the report in Step 5 from a fresh `thoth question context` so it includes both rounds. In the regenerated report, explicitly state whether the new evidence changes the earlier conclusions, and cite only `paper_id`s present in `paper_analyses`. The original `target_paper_count` does not cap extension rounds.

## Step 5: Compile and save the final report

Load the full question context (question metadata, selected papers, and all `paper_analyses`) from PostgreSQL:

```bash
thoth question context --id <question_id>
```

Write a clear, readable Markdown report that answers the research question using only the evidence returned by `thoth question context`.

Requirements for the report:
- Write for an end-user reader as a cohesive, standalone synthesis in an authoritative academic voice.
- Never include meta-commentary about the research process, pipeline, paper counts (for example, "5 papers" or "these additional studies"), rounds, or revisions. Integrate all evidence into one unified narrative as if written from scratch.
- Cite every factual claim inline with `[paper:<paper_id>]`, matching a `paper_id` present in `paper_analyses`.
- Include a references section mapping each `[paper:<paper_id>]` to its title, authors, year, and DOI or arXiv ID. If the stored record lacks reliable authors, say so in the reference entry rather than inventing them.
- State any evidence gaps or conflicting results explicitly without speculating.

Save the compiled report:

```bash
thoth report save \
  --question-id <question_id> \
  --file /tmp/report-<question_id>.md
```

## CLI reference

```bash
thoth topic create --slug <slug> --name <name> [--description <desc>]
thoth question create --topic <slug> --question <text> [--target-papers <n>]
thoth question status --id <id>
thoth search --query <text> [--limit <n>] [--source openalex|arxiv|all]
thoth paper add --question-id <id> --json <payload>
thoth paper select --question-id <id> --paper-id <id> [--note <text>]
thoth paper fetch --paper-id <id>
thoth analysis save --question-id <id> --paper-id <id> --file <json_path>
thoth question context --id <id>
thoth report save --question-id <id> --file <md_path>
```
