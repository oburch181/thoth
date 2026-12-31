use anyhow::{anyhow, Context, Result};
use chrono::{DateTime, Utc};
use clap::Subcommand;
use serde::Serialize;
use sqlx::FromRow;
use uuid::Uuid;

use crate::commands::print_json;
use crate::db;
use crate::models::{Paper, PaperAnalysis, PaperLinkStatus, ResearchQuestion, Topic};

#[derive(Debug, Subcommand)]
pub enum QuestionCommand {
    /// Create a research question under a topic
    Create {
        #[arg(long)]
        topic: String,
        #[arg(long)]
        question: String,
        #[arg(long, default_value_t = 5)]
        target_papers: i32,
    },
    /// List research questions, optionally filtered by topic slug
    List {
        #[arg(long)]
        topic: Option<String>,
    },
    /// Show question metadata, paper counts, and per-paper status
    Status {
        #[arg(long)]
        id: Uuid,
    },
    /// Return question, topic, and all paper analyses joined with paper metadata
    Context {
        #[arg(long)]
        id: Uuid,
    },
}

#[derive(Debug, Serialize)]
struct QuestionListItem {
    #[serde(flatten)]
    question: ResearchQuestion,
    topic_slug: String,
    topic_name: String,
}

#[derive(Debug, FromRow)]
struct QuestionListRow {
    id: Uuid,
    topic_id: Uuid,
    question: String,
    status: crate::models::QuestionStatus,
    target_paper_count: i32,
    is_overview: bool,
    created_at: DateTime<Utc>,
    topic_slug: String,
    topic_name: String,
}

#[derive(Debug, Serialize)]
struct QuestionStatusOutput {
    question: ResearchQuestion,
    counts: StatusCounts,
    papers: Vec<QuestionPaperSummary>,
}

#[derive(Debug, Serialize, FromRow)]
struct QuestionPaperSummary {
    paper_id: Uuid,
    title: String,
    status: PaperLinkStatus,
    relevance_note: Option<String>,
    published_year: Option<i32>,
    doi: Option<String>,
    arxiv_id: Option<String>,
}

#[derive(Debug, Default, Serialize)]
struct StatusCounts {
    discovered: i64,
    selected: i64,
    converted: i64,
    analyzed: i64,
    rejected: i64,
    total: i64,
}

#[derive(Debug, FromRow)]
struct StatusCountRow {
    status: PaperLinkStatus,
    count: i64,
}

#[derive(Debug, Serialize)]
struct QuestionContextOutput {
    topic: Topic,
    question: ResearchQuestion,
    analyses: Vec<AnalysisWithPaper>,
}

#[derive(Debug, Serialize)]
struct AnalysisWithPaper {
    analysis: PaperAnalysis,
    paper: Paper,
}

#[derive(Debug, FromRow)]
struct AnalysisJoinedRow {
    analysis_id: Uuid,
    question_id: Uuid,
    paper_id: Uuid,
    summary: String,
    notes: serde_json::Value,
    citations: serde_json::Value,
    analysis_created_at: DateTime<Utc>,
    doi: Option<String>,
    arxiv_id: Option<String>,
    title: String,
    authors: serde_json::Value,
    abstract_text: Option<String>,
    published_year: Option<i32>,
    pdf_url: Option<String>,
    pdf_path: Option<String>,
    md_path: Option<String>,
    content_sha256: Option<String>,
    zotero_key: Option<String>,
    paper_created_at: DateTime<Utc>,
}

pub async fn run(cmd: QuestionCommand) -> Result<()> {
    let pool = db::connect().await?;
    match cmd {
        QuestionCommand::Create {
            topic,
            question,
            target_papers,
        } => {
            let topic_row: Topic = sqlx::query_as(
                r#"
                SELECT id, slug, name, description, created_at
                FROM topics
                WHERE slug = $1
                "#,
            )
            .bind(&topic)
            .fetch_optional(&pool)
            .await
            .context("failed to look up topic")?
            .ok_or_else(|| anyhow!("topic not found for slug: {topic}"))?;

            let created: ResearchQuestion = sqlx::query_as(
                r#"
                INSERT INTO research_questions (topic_id, question, target_paper_count, is_overview)
                VALUES ($1, $2, $3, false)
                RETURNING id, topic_id, question, status, target_paper_count, is_overview, created_at
                "#,
            )
            .bind(topic_row.id)
            .bind(&question)
            .bind(target_papers)
            .fetch_one(&pool)
            .await
            .context("failed to create research question")?;

            print_json(&created)
        }
        QuestionCommand::List { topic } => {
            let rows: Vec<QuestionListRow> = if let Some(slug) = topic {
                sqlx::query_as(
                    r#"
                    SELECT rq.id, rq.topic_id, rq.question, rq.status, rq.target_paper_count, rq.is_overview, rq.created_at,
                           t.slug AS topic_slug, t.name AS topic_name
                    FROM research_questions rq
                    JOIN topics t ON t.id = rq.topic_id
                    WHERE t.slug = $1
                    ORDER BY rq.is_overview DESC, rq.created_at DESC
                    "#,
                )
                .bind(slug)
                .fetch_all(&pool)
                .await
                .context("failed to list research questions for topic")?
            } else {
                sqlx::query_as(
                    r#"
                    SELECT rq.id, rq.topic_id, rq.question, rq.status, rq.target_paper_count, rq.is_overview, rq.created_at,
                           t.slug AS topic_slug, t.name AS topic_name
                    FROM research_questions rq
                    JOIN topics t ON t.id = rq.topic_id
                    ORDER BY rq.is_overview DESC, rq.created_at DESC
                    "#,
                )
                .fetch_all(&pool)
                .await
                .context("failed to list research questions")?
            };

            let items: Vec<QuestionListItem> = rows
                .into_iter()
                .map(|r| QuestionListItem {
                    question: ResearchQuestion {
                        id: r.id,
                        topic_id: r.topic_id,
                        question: r.question,
                        status: r.status,
                        target_paper_count: r.target_paper_count,
                        is_overview: r.is_overview,
                        created_at: r.created_at,
                    },
                    topic_slug: r.topic_slug,
                    topic_name: r.topic_name,
                })
                .collect();

            print_json(&items)
        }
        QuestionCommand::Status { id } => {
            let question: ResearchQuestion = sqlx::query_as(
                r#"
                SELECT id, topic_id, question, status, target_paper_count, is_overview, created_at
                FROM research_questions
                WHERE id = $1
                "#,
            )
            .bind(id)
            .fetch_optional(&pool)
            .await
            .context("failed to query research question")?
            .ok_or_else(|| anyhow!("research question not found: {id}"))?;

            let rows: Vec<StatusCountRow> = sqlx::query_as(
                r#"
                SELECT status, COUNT(*)::bigint AS count
                FROM question_papers
                WHERE question_id = $1
                GROUP BY status
                "#,
            )
            .bind(id)
            .fetch_all(&pool)
            .await
            .context("failed to query question paper counts")?;

            let mut counts = StatusCounts::default();
            for row in rows {
                counts.total += row.count;
                match row.status {
                    PaperLinkStatus::Discovered => counts.discovered = row.count,
                    PaperLinkStatus::Selected => counts.selected = row.count,
                    PaperLinkStatus::Converted => counts.converted = row.count,
                    PaperLinkStatus::Analyzed => counts.analyzed = row.count,
                    PaperLinkStatus::Rejected => counts.rejected = row.count,
                }
            }

            let papers: Vec<QuestionPaperSummary> = sqlx::query_as(
                r#"
                SELECT qp.paper_id, p.title, qp.status, qp.relevance_note,
                       p.published_year, p.doi, p.arxiv_id
                FROM question_papers qp
                JOIN papers p ON p.id = qp.paper_id
                WHERE qp.question_id = $1
                ORDER BY qp.updated_at DESC, p.created_at ASC
                "#,
            )
            .bind(id)
            .fetch_all(&pool)
            .await
            .context("failed to query question papers")?;

            print_json(&QuestionStatusOutput {
                question,
                counts,
                papers,
            })
        }
        QuestionCommand::Context { id } => {
            let question: ResearchQuestion = sqlx::query_as(
                r#"
                SELECT id, topic_id, question, status, target_paper_count, is_overview, created_at
                FROM research_questions
                WHERE id = $1
                "#,
            )
            .bind(id)
            .fetch_optional(&pool)
            .await
            .context("failed to query research question")?
            .ok_or_else(|| anyhow!("research question not found: {id}"))?;

            let topic: Topic = sqlx::query_as(
                r#"
                SELECT id, slug, name, description, created_at
                FROM topics
                WHERE id = $1
                "#,
            )
            .bind(question.topic_id)
            .fetch_one(&pool)
            .await
            .context("failed to query topic for research question")?;

            let rows: Vec<AnalysisJoinedRow> = sqlx::query_as(
                r#"
                SELECT
                    pa.id AS analysis_id,
                    pa.question_id,
                    pa.paper_id,
                    pa.summary,
                    pa.notes,
                    pa.citations,
                    pa.created_at AS analysis_created_at,
                    p.doi,
                    p.arxiv_id,
                    p.title,
                    p.authors,
                    p.abstract_text,
                    p.published_year,
                    p.pdf_url,
                    p.pdf_path,
                    p.md_path,
                    p.content_sha256,
                    p.zotero_key,
                    p.created_at AS paper_created_at
                FROM paper_analyses pa
                JOIN papers p ON p.id = pa.paper_id
                WHERE pa.question_id = $1
                ORDER BY pa.created_at ASC
                "#,
            )
            .bind(id)
            .fetch_all(&pool)
            .await
            .context("failed to query paper analyses")?;

            let analyses = rows
                .into_iter()
                .map(|r| AnalysisWithPaper {
                    analysis: PaperAnalysis {
                        id: r.analysis_id,
                        question_id: r.question_id,
                        paper_id: r.paper_id,
                        summary: r.summary,
                        notes: r.notes,
                        citations: r.citations,
                        created_at: r.analysis_created_at,
                    },
                    paper: Paper {
                        id: r.paper_id,
                        doi: r.doi,
                        arxiv_id: r.arxiv_id,
                        title: r.title,
                        authors: r.authors,
                        abstract_text: r.abstract_text,
                        published_year: r.published_year,
                        pdf_url: r.pdf_url,
                        pdf_path: r.pdf_path,
                        md_path: r.md_path,
                        content_sha256: r.content_sha256,
                        zotero_key: r.zotero_key,
                        created_at: r.paper_created_at,
                    },
                })
                .collect();

            print_json(&QuestionContextOutput {
                topic,
                question,
                analyses,
            })
        }
    }
}
