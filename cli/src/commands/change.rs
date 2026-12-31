use anyhow::{anyhow, Context, Result};
use chrono::{DateTime, Utc};
use clap::Subcommand;
use serde::Serialize;
use sqlx::FromRow;
use uuid::Uuid;

use crate::commands::print_json;
use crate::db;

#[derive(Debug, Subcommand)]
pub enum ChangeCommand {
    /// Record a change entry for a topic and/or research prompt
    Log {
        #[arg(long)]
        topic: String,
        #[arg(long)]
        question_id: Option<Uuid>,
        #[arg(long, default_value = "refresh")]
        change_type: String,
        #[arg(long)]
        summary: String,
        #[arg(long)]
        details_json: Option<String>,
    },
    /// List recorded research changes, optionally filtered by topic slug
    List {
        #[arg(long)]
        topic: Option<String>,
        #[arg(long, default_value_t = 30)]
        limit: i64,
    },
}

#[derive(Debug, Serialize, FromRow)]
struct ResearchChange {
    id: Uuid,
    topic_id: Uuid,
    topic_slug: String,
    topic_name: String,
    question_id: Option<Uuid>,
    change_type: String,
    summary: String,
    details: serde_json::Value,
    created_at: DateTime<Utc>,
}

pub async fn run(cmd: ChangeCommand) -> Result<()> {
    let pool = db::connect().await?;
    match cmd {
        ChangeCommand::Log {
            topic,
            question_id,
            change_type,
            summary,
            details_json,
        } => {
            let topic_row: Option<(Uuid, String)> = sqlx::query_as(
                "SELECT id, name FROM topics WHERE slug = $1",
            )
            .bind(&topic)
            .fetch_optional(&pool)
            .await
            .context("failed to look up topic")?;

            let (topic_id, topic_name) =
                topic_row.ok_or_else(|| anyhow!("topic not found for slug: {topic}"))?;

            let details: serde_json::Value = match details_json.as_deref() {
                Some(raw) => serde_json::from_str(raw)
                    .context("failed to parse --details-json as JSON")?,
                None => serde_json::json!({}),
            };

            let inserted: (Uuid, DateTime<Utc>) = sqlx::query_as(
                r#"
                INSERT INTO research_changes (topic_id, question_id, change_type, summary, details)
                VALUES ($1, $2, $3, $4, $5)
                RETURNING id, created_at
                "#,
            )
            .bind(topic_id)
            .bind(question_id)
            .bind(&change_type)
            .bind(&summary)
            .bind(&details)
            .fetch_one(&pool)
            .await
            .context("failed to insert research change")?;

            print_json(&ResearchChange {
                id: inserted.0,
                topic_id,
                topic_slug: topic,
                topic_name,
                question_id,
                change_type,
                summary,
                details,
                created_at: inserted.1,
            })
        }
        ChangeCommand::List { topic, limit } => {
            let limit = limit.clamp(1, 100);
            let rows: Vec<ResearchChange> = sqlx::query_as(
                r#"
                SELECT rc.id,
                       rc.topic_id,
                       t.slug AS topic_slug,
                       t.name AS topic_name,
                       rc.question_id,
                       rc.change_type,
                       rc.summary,
                       rc.details,
                       rc.created_at
                FROM research_changes rc
                JOIN topics t ON t.id = rc.topic_id
                WHERE ($1::text IS NULL OR t.slug = $1)
                ORDER BY rc.created_at DESC
                LIMIT $2
                "#,
            )
            .bind(&topic)
            .bind(limit)
            .fetch_all(&pool)
            .await
            .context("failed to list research changes")?;

            print_json(&rows)
        }
    }
}
