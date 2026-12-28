use anyhow::{anyhow, Context, Result};
use clap::{Subcommand, ValueEnum};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::commands::{data_dir, print_json};
use crate::db;
use crate::models::{Paper, PaperLinkStatus, QuestionPaper};
use crate::pdf;
use crate::search::normalize_doi;

#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum PaperAddStatus {
    Discovered,
    Selected,
}

impl From<PaperAddStatus> for PaperLinkStatus {
    fn from(value: PaperAddStatus) -> Self {
        match value {
            PaperAddStatus::Discovered => Self::Discovered,
            PaperAddStatus::Selected => Self::Selected,
        }
    }
}

#[derive(Debug, Subcommand)]
pub enum PaperCommand {
    /// Add or upsert a paper and link it to a research question
    Add {
        #[arg(long)]
        question_id: Uuid,
        #[arg(long)]
        json: String,
        #[arg(long, value_enum)]
        status: Option<PaperAddStatus>,
    },
    /// Mark a paper as selected for a research question
    Select {
        #[arg(long)]
        question_id: Uuid,
        #[arg(long)]
        paper_id: Uuid,
        #[arg(long)]
        note: Option<String>,
    },
    /// Download a paper's PDF and convert it to Markdown via docling
    Fetch {
        #[arg(long)]
        paper_id: Uuid,
        #[arg(long, default_value_t = false)]
        force: bool,
    },
    /// Show paper metadata and optionally its converted Markdown content
    Show {
        #[arg(long)]
        id: Uuid,
        #[arg(long, default_value_t = false)]
        include_md: bool,
    },
}

#[derive(Debug, Serialize)]
struct PaperShowOutput {
    paper: Paper,
    md_content: Option<String>,
}

#[derive(Debug, Deserialize)]
struct PaperAddInput {
    title: String,
    #[serde(default)]
    authors: Vec<String>,
    published_year: Option<i32>,
    doi: Option<String>,
    arxiv_id: Option<String>,
    abstract_text: Option<String>,
    pdf_url: Option<String>,
    zotero_key: Option<String>,
}

#[derive(Debug, Serialize)]
struct PaperAddOutput {
    paper: Paper,
    link: QuestionPaper,
}

pub async fn run(cmd: PaperCommand) -> Result<()> {
    let pool = db::connect().await?;
    match cmd {
        PaperCommand::Add {
            question_id,
            json,
            status,
        } => {
            let input: PaperAddInput =
                serde_json::from_str(&json).context("failed to parse --json paper payload")?;

            let doi = normalize_doi(input.doi.as_deref());
            let arxiv_id = input
                .arxiv_id
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToString::to_string);
            let authors_json = serde_json::to_value(&input.authors)
                .context("failed to serialize authors array")?;

            let mut tx = pool.begin().await.context("failed to start transaction")?;

            let question_exists: bool = sqlx::query_scalar(
                "SELECT EXISTS(SELECT 1 FROM research_questions WHERE id = $1)",
            )
            .bind(question_id)
            .fetch_one(&mut *tx)
            .await
            .context("failed to check research question existence")?;

            if !question_exists {
                return Err(anyhow!("research question not found: {question_id}"));
            }

            let existing: Option<Paper> = if doi.is_some() || arxiv_id.is_some() {
                sqlx::query_as(
                    r#"
                    SELECT id, doi, arxiv_id, title, authors, abstract_text, published_year,
                           pdf_url, pdf_path, md_path, content_sha256, zotero_key, created_at
                    FROM papers
                    WHERE ($1::text IS NOT NULL AND doi = $1)
                       OR ($2::text IS NOT NULL AND arxiv_id = $2)
                    LIMIT 1
                    "#,
                )
                .bind(&doi)
                .bind(&arxiv_id)
                .fetch_optional(&mut *tx)
                .await
                .context("failed to check existing paper")?
            } else {
                sqlx::query_as(
                    r#"
                    SELECT id, doi, arxiv_id, title, authors, abstract_text, published_year,
                           pdf_url, pdf_path, md_path, content_sha256, zotero_key, created_at
                    FROM papers
                    WHERE LOWER(TRIM(title)) = LOWER(TRIM($1))
                    LIMIT 1
                    "#,
                )
                .bind(&input.title)
                .fetch_optional(&mut *tx)
                .await
                .context("failed to check existing paper by title")?
            };

            let paper: Paper = match existing {
                Some(existing_paper) => sqlx::query_as(
                    r#"
                    UPDATE papers
                    SET doi = COALESCE(papers.doi, $1),
                        arxiv_id = COALESCE(papers.arxiv_id, $2),
                        title = $3,
                        authors = CASE
                            WHEN jsonb_array_length($4) > 0 THEN $4
                            ELSE papers.authors
                        END,
                        abstract_text = COALESCE($5, papers.abstract_text),
                        published_year = COALESCE($6, papers.published_year),
                        pdf_url = COALESCE($7, papers.pdf_url),
                        zotero_key = COALESCE($8, papers.zotero_key)
                    WHERE id = $9
                    RETURNING id, doi, arxiv_id, title, authors, abstract_text, published_year,
                              pdf_url, pdf_path, md_path, content_sha256, zotero_key, created_at
                    "#,
                )
                .bind(&doi)
                .bind(&arxiv_id)
                .bind(&input.title)
                .bind(&authors_json)
                .bind(&input.abstract_text)
                .bind(input.published_year)
                .bind(&input.pdf_url)
                .bind(&input.zotero_key)
                .bind(existing_paper.id)
                .fetch_one(&mut *tx)
                .await
                .context("failed to update existing paper")?,
                None => sqlx::query_as(
                    r#"
                    INSERT INTO papers (
                        doi, arxiv_id, title, authors, abstract_text, published_year, pdf_url, zotero_key
                    )
                    VALUES ($1, $2, $3, $4, $5, $6, $7, $8)
                    RETURNING id, doi, arxiv_id, title, authors, abstract_text, published_year,
                              pdf_url, pdf_path, md_path, content_sha256, zotero_key, created_at
                    "#,
                )
                .bind(&doi)
                .bind(&arxiv_id)
                .bind(&input.title)
                .bind(&authors_json)
                .bind(&input.abstract_text)
                .bind(input.published_year)
                .bind(&input.pdf_url)
                .bind(&input.zotero_key)
                .fetch_one(&mut *tx)
                .await
                .context("failed to insert paper")?,
            };

            let explicit_status = status.is_some();
            let link_status: PaperLinkStatus =
                status.map(Into::into).unwrap_or(PaperLinkStatus::Discovered);

            let link: QuestionPaper = sqlx::query_as(
                r#"
                INSERT INTO question_papers (question_id, paper_id, status)
                VALUES ($1, $2, $3)
                ON CONFLICT (question_id, paper_id) DO UPDATE
                SET status = CASE
                        WHEN $4 THEN EXCLUDED.status
                        ELSE question_papers.status
                    END,
                    updated_at = now()
                RETURNING question_id, paper_id, status, relevance_note, updated_at
                "#,
            )
            .bind(question_id)
            .bind(paper.id)
            .bind(link_status)
            .bind(explicit_status)
            .fetch_one(&mut *tx)
            .await
            .context("failed to link paper to question")?;

            tx.commit().await.context("failed to commit transaction")?;

            print_json(&PaperAddOutput { paper, link })
        }
        PaperCommand::Select {
            question_id,
            paper_id,
            note,
        } => {
            let mut tx = pool.begin().await.context("failed to start transaction")?;

            let link: QuestionPaper = sqlx::query_as(
                r#"
                INSERT INTO question_papers (question_id, paper_id, status, relevance_note)
                VALUES ($1, $2, 'selected', $3)
                ON CONFLICT (question_id, paper_id) DO UPDATE
                SET status = 'selected',
                    relevance_note = COALESCE(EXCLUDED.relevance_note, question_papers.relevance_note),
                    updated_at = now()
                RETURNING question_id, paper_id, status, relevance_note, updated_at
                "#,
            )
            .bind(question_id)
            .bind(paper_id)
            .bind(&note)
            .fetch_one(&mut *tx)
            .await
            .context("failed to select paper for question")?;

            sqlx::query(
                r#"
                UPDATE research_questions
                SET status = 'analyzing'
                WHERE id = $1 AND status = 'open'
                "#,
            )
            .bind(question_id)
            .execute(&mut *tx)
            .await
            .context("failed to update question status to analyzing")?;

            tx.commit().await.context("failed to commit transaction")?;

            print_json(&link)
        }
        PaperCommand::Fetch { paper_id, force } => {
            let paper = pdf::fetch_and_convert(&pool, &data_dir(), paper_id, force).await?;
            print_json(&paper)
        }
        PaperCommand::Show { id, include_md } => {
            let paper: Paper = sqlx::query_as(
                r#"
                SELECT id, doi, arxiv_id, title, authors, abstract_text, published_year,
                       pdf_url, pdf_path, md_path, content_sha256, zotero_key, created_at
                FROM papers
                WHERE id = $1
                "#,
            )
            .bind(id)
            .fetch_optional(&pool)
            .await
            .context("failed to query paper")?
            .ok_or_else(|| anyhow!("paper not found: {id}"))?;

            let md_content = if include_md {
                match paper.md_path.as_deref() {
                    Some(path) => match tokio::fs::read_to_string(path).await {
                        Ok(text) => Some(text),
                        Err(_) => None,
                    },
                    None => None,
                }
            } else {
                None
            };

            print_json(&PaperShowOutput { paper, md_content })
        }
    }
}
