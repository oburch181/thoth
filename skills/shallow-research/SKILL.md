---
name: shallow-research
description: Answer user questions directly from existing Thoth research stored in PostgreSQL without initiating external discovery, PDF downloads, or new pipeline runs.
---

# Shallow research

Use this skill when the user asks a question that should be answered from research already stored in Thoth's PostgreSQL database (reports, structured paper analyses, abstracts, and converted paper Markdown).

Do **not** run `thoth search`, `thoth paper add`, `thoth paper select`, `thoth paper fetch`, `thoth topic create`, or `thoth question create` during shallow research.

## Step 1: Locate relevant existing research

List topics or questions, or search the stored library directly:

```bash
thoth topic list
thoth question list [--topic <slug>]
thoth library search --query "<keywords>" [--topic <slug>] [--limit 10]
```

## Step 2: Load full context for matching questions

For any relevant `question_id` returned in Step 1, load the saved synthesis report and structured analyses:

```bash
thoth report show --question-id <question_id>
thoth question context --id <question_id>
```

If you need more detail from a specific primary source than is present in `paper_analyses`, inspect the paper record and its converted Markdown:

```bash
thoth paper show --id <paper_id> --include-md
```

## Step 3: Answer with strict citation grounding

- Answer directly and concisely using only evidence from the loaded reports, analyses, and primary-source Markdown.
- Cite every factual claim inline with `[paper:<paper_id>]`.
- If the stored database does not contain enough evidence to answer the question, state that gap clearly and offer to run the full `research-workflow` pipeline instead.
