use std::path::PathBuf;

use anyhow::{anyhow, Context, Result};
use clap::Subcommand;
use serde::Serialize;
use sqlx::FromRow;
use uuid::Uuid;

use crate::commands::{data_dir, print_json};
use crate::db;
use crate::models::Topic;

#[derive(Debug, Subcommand)]
pub enum TopicCommand {
    /// Create or update a research topic by slug
    Create {
        #[arg(long)]
        slug: String,
        #[arg(long)]
        name: String,
        #[arg(long)]
        description: Option<String>,
    },
    /// Rename a topic's slug, name, or description
    Rename {
        #[arg(long)]
        slug: String,
        #[arg(long)]
        new_slug: Option<String>,
        #[arg(long)]
        name: Option<String>,
        #[arg(long)]
        description: Option<String>,
    },
    /// Delete a topic and its cascaded questions, analyses, and reports
    Delete {
        #[arg(long)]
        slug: String,
    },
    /// List all research topics
    List,
}

#[derive(Debug, Serialize)]
struct TopicDeleteOutput {
    id: Uuid,
    deleted_slug: String,
}

#[derive(Debug, FromRow)]
struct ReportFileRow {
    question_id: Uuid,
    report_path: String,
}

#[derive(Debug, FromRow)]
struct OrphanPaperPaths {
    pdf_path: Option<String>,
    md_path: Option<String>,
}

pub async fn run(cmd: TopicCommand) -> Result<()> {
    let pool = db::connect().await?;
    match cmd {
        TopicCommand::Create {
            slug,
            name,
            description,
        } => {
            let topic: Topic = sqlx::query_as(
                r#"
                INSERT INTO topics (slug, name, description)
                VALUES ($1, $2, $3)
                ON CONFLICT (slug) DO UPDATE
                SET name = EXCLUDED.name,
                    description = COALESCE(EXCLUDED.description, topics.description)
                RETURNING id, slug, name, description, created_at
                "#,
            )
            .bind(&slug)
            .bind(&name)
            .bind(&description)
            .fetch_one(&pool)
            .await
            .context("failed to create or update topic")?;

            print_json(&topic)
        }
        TopicCommand::Rename {
            slug,
            new_slug,
            name,
            description,
        } => {
            if new_slug.is_none() && name.is_none() && description.is_none() {
                return Err(anyhow!(
                    "provide at least one of --new-slug, --name, or --description"
                ));
            }

            let mut tx = pool.begin().await.context("failed to start transaction")?;

            let topic: Topic = sqlx::query_as(
                r#"
                UPDATE topics
                SET slug = COALESCE($2, slug),
                    name = COALESCE($3, name),
                    description = COALESCE($4, description)
                WHERE slug = $1
                RETURNING id, slug, name, description, created_at
                "#,
            )
            .bind(&slug)
            .bind(&new_slug)
            .bind(&name)
            .bind(&description)
            .fetch_optional(&mut *tx)
            .await
            .context("failed to rename topic")?
            .ok_or_else(|| anyhow!("topic not found for slug: {slug}"))?;

            if let Some(target_slug) = new_slug.as_deref() {
                if target_slug != slug {
                    let report_rows: Vec<ReportFileRow> = sqlx::query_as(
                        r#"
                        SELECT r.question_id, r.report_path
                        FROM reports r
                        JOIN research_questions rq ON rq.id = r.question_id
                        WHERE rq.topic_id = $1
                        "#,
                    )
                    .bind(topic.id)
                    .fetch_all(&mut *tx)
                    .await
                    .context("failed to query reports for renamed topic")?;

                    let reports_dir = data_dir().join("reports");
                    for row in report_rows {
                        let new_path = reports_dir.join(format!("{target_slug}-{}.md", row.question_id));
                        let new_path_str = new_path.to_string_lossy().into_owned();
                        let old_path = PathBuf::from(&row.report_path);
                        if old_path.exists() && old_path != new_path {
                            let _ = tokio::fs::rename(&old_path, &new_path).await;
                        }
                        sqlx::query(
                            r#"
                            UPDATE reports
                            SET report_path = $1
                            WHERE question_id = $2
                            "#,
                        )
                        .bind(&new_path_str)
                        .bind(row.question_id)
                        .execute(&mut *tx)
                        .await
                        .context("failed to update report_path after topic rename")?;
                    }
                }
            }

            tx.commit().await.context("failed to commit topic rename")?;
            print_json(&topic)
        }
        TopicCommand::Delete { slug } => {
            let mut tx = pool.begin().await.context("failed to start transaction")?;

            let topic_id: Option<Uuid> = sqlx::query_scalar(
                "SELECT id FROM topics WHERE slug = $1",
            )
            .bind(&slug)
            .fetch_optional(&mut *tx)
            .await
            .context("failed to look up topic")?;

            let topic_id = topic_id.ok_or_else(|| anyhow!("topic not found for slug: {slug}"))?;

            let report_paths: Vec<String> = sqlx::query_scalar(
                r#"
                SELECT DISTINCT r.report_path
                FROM reports r
                JOIN research_questions rq ON rq.id = r.question_id
                WHERE rq.topic_id = $1
                "#,
            )
            .bind(topic_id)
            .fetch_all(&mut *tx)
            .await
            .context("failed to collect report paths for topic")?;

            sqlx::query("DELETE FROM topics WHERE id = $1")
                .bind(topic_id)
                .execute(&mut *tx)
                .await
                .context("failed to delete topic")?;

            let orphan_papers: Vec<OrphanPaperPaths> = sqlx::query_as(
                r#"
                DELETE FROM papers p
                WHERE NOT EXISTS (
                    SELECT 1 FROM question_papers qp WHERE qp.paper_id = p.id
                )
                RETURNING p.pdf_path, p.md_path
                "#,
            )
            .fetch_all(&mut *tx)
            .await
            .context("failed to clean up orphaned papers")?;

            tx.commit().await.context("failed to commit topic delete")?;

            for path in report_paths {
                let _ = tokio::fs::remove_file(&path).await;
            }
            for orphan in orphan_papers {
                if let Some(pdf) = orphan.pdf_path {
                    let _ = tokio::fs::remove_file(&pdf).await;
                }
                if let Some(md) = orphan.md_path {
                    let _ = tokio::fs::remove_file(&md).await;
                }
            }

            print_json(&TopicDeleteOutput {
                id: topic_id,
                deleted_slug: slug,
            })
        }
        TopicCommand::List => {
            let topics: Vec<Topic> = sqlx::query_as(
                r#"
                SELECT id, slug, name, description, created_at
                FROM topics
                ORDER BY created_at ASC
                "#,
            )
            .fetch_all(&pool)
            .await
            .context("failed to list topics")?;

            print_json(&topics)
        }
    }
}
