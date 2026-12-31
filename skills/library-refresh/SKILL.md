---
name: library-refresh
description: Periodically or on-demand discover new papers for a topic, update existing research prompts (including the topic Overview), and log a concise change summary.
---

# Library refresh

Use this skill to discover new papers for a topic (without creating a new research prompt), update relevant existing prompts with new evidence, and record a change log entry. This workflow is safe to run on a schedule (cron) or on demand.

## Step 1: Inspect the topic and existing prompts

```bash
thoth topic list
thoth topic papers --slug <topic_slug>
thoth question list --topic <topic_slug>
```

## Step 2: Discover and add topic-level papers

Search OpenAlex and arXiv for recent or missing papers on the topic, and register new candidates directly against the topic:

```bash
thoth search --query "<topic keywords>" --limit 10 --source all

thoth paper add \
  --topic <topic_slug> \
  --json '<paper_payload>'
```

`thoth paper add --topic <slug>` deduplicates by DOI, arXiv ID, or title. Skip any paper already present in `thoth topic papers --slug <topic_slug>`.

## Step 3: Fetch and analyze for relevant existing prompts

For each newly added paper that strengthens an existing prompt (including the topic's `is_overview: true` prompt):

1. Link and select it for the prompt:
   ```bash
   thoth paper select \
     --question-id <question_id> \
     --paper-id <paper_id> \
     --note "<why it strengthens this prompt>"
   ```
2. Fetch/convert the PDF and save structured analysis:
   ```bash
   thoth paper fetch --paper-id <paper_id>
   thoth analysis save --question-id <question_id> --paper-id <paper_id> --file /tmp/analysis-<paper_id>.json
   ```
3. Re-synthesize the prompt's report as a cohesive, standalone document (never mentioning newly added papers or refresh rounds) and save it:
   ```bash
   thoth question context --id <question_id>
   thoth report save --question-id <question_id> --file /tmp/report-<question_id>.md
   ```

## Step 4: Log a change entry

Always record what changed (even if only topic-level papers were added without re-synthesizing a report):

```bash
thoth change log \
  --topic <topic_slug> \
  [--question-id <question_id>] \
  --change-type refresh \
  --summary "<concise 1-sentence summary of papers added and prompts updated>"
```
