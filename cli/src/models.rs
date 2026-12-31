use std::error::Error as StdError;
use std::fmt;
use std::str::FromStr;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::encode::IsNull;
use sqlx::postgres::{PgArgumentBuffer, PgTypeInfo, PgValueRef};
use sqlx::{Decode, Encode, FromRow, Postgres, Type};
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum QuestionStatus {
    Open,
    Analyzing,
    Synthesized,
}

impl QuestionStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::Analyzing => "analyzing",
            Self::Synthesized => "synthesized",
        }
    }
}

impl fmt::Display for QuestionStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for QuestionStatus {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "open" => Ok(Self::Open),
            "analyzing" => Ok(Self::Analyzing),
            "synthesized" => Ok(Self::Synthesized),
            other => Err(format!("invalid question status: {other}")),
        }
    }
}

impl Type<Postgres> for QuestionStatus {
    fn type_info() -> PgTypeInfo {
        <str as Type<Postgres>>::type_info()
    }

    fn compatible(ty: &PgTypeInfo) -> bool {
        <str as Type<Postgres>>::compatible(ty)
    }
}

impl Encode<'_, Postgres> for QuestionStatus {
    fn encode_by_ref(
        &self,
        buf: &mut PgArgumentBuffer,
    ) -> Result<IsNull, Box<dyn StdError + Send + Sync>> {
        <&str as Encode<Postgres>>::encode_by_ref(&self.as_str(), buf)
    }
}

impl<'r> Decode<'r, Postgres> for QuestionStatus {
    fn decode(value: PgValueRef<'r>) -> Result<Self, Box<dyn StdError + Send + Sync>> {
        let s = <&str as Decode<Postgres>>::decode(value)?;
        Self::from_str(s).map_err(Into::into)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, clap::ValueEnum)]
#[serde(rename_all = "lowercase")]
pub enum PaperLinkStatus {
    Discovered,
    Selected,
    Converted,
    Analyzed,
    Rejected,
}

impl PaperLinkStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Discovered => "discovered",
            Self::Selected => "selected",
            Self::Converted => "converted",
            Self::Analyzed => "analyzed",
            Self::Rejected => "rejected",
        }
    }
}

impl fmt::Display for PaperLinkStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for PaperLinkStatus {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "discovered" => Ok(Self::Discovered),
            "selected" => Ok(Self::Selected),
            "converted" => Ok(Self::Converted),
            "analyzed" => Ok(Self::Analyzed),
            "rejected" => Ok(Self::Rejected),
            other => Err(format!("invalid paper link status: {other}")),
        }
    }
}

impl Type<Postgres> for PaperLinkStatus {
    fn type_info() -> PgTypeInfo {
        <str as Type<Postgres>>::type_info()
    }

    fn compatible(ty: &PgTypeInfo) -> bool {
        <str as Type<Postgres>>::compatible(ty)
    }
}

impl Encode<'_, Postgres> for PaperLinkStatus {
    fn encode_by_ref(
        &self,
        buf: &mut PgArgumentBuffer,
    ) -> Result<IsNull, Box<dyn StdError + Send + Sync>> {
        <&str as Encode<Postgres>>::encode_by_ref(&self.as_str(), buf)
    }
}

impl<'r> Decode<'r, Postgres> for PaperLinkStatus {
    fn decode(value: PgValueRef<'r>) -> Result<Self, Box<dyn StdError + Send + Sync>> {
        let s = <&str as Decode<Postgres>>::decode(value)?;
        Self::from_str(s).map_err(Into::into)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, FromRow)]
pub struct Topic {
    pub id: Uuid,
    pub slug: String,
    pub name: String,
    pub description: Option<String>,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize, FromRow)]
pub struct ResearchQuestion {
    pub id: Uuid,
    pub topic_id: Uuid,
    pub question: String,
    pub status: QuestionStatus,
    pub target_paper_count: i32,
    pub is_overview: bool,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize, FromRow)]
pub struct Paper {
    pub id: Uuid,
    pub doi: Option<String>,
    pub arxiv_id: Option<String>,
    pub title: String,
    pub authors: serde_json::Value,
    pub abstract_text: Option<String>,
    pub published_year: Option<i32>,
    pub pdf_url: Option<String>,
    pub pdf_path: Option<String>,
    pub md_path: Option<String>,
    pub content_sha256: Option<String>,
    pub zotero_key: Option<String>,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize, FromRow)]
pub struct QuestionPaper {
    pub question_id: Uuid,
    pub paper_id: Uuid,
    pub status: PaperLinkStatus,
    pub relevance_note: Option<String>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize, FromRow)]
pub struct PaperAnalysis {
    pub id: Uuid,
    pub question_id: Uuid,
    pub paper_id: Uuid,
    pub summary: String,
    pub notes: serde_json::Value,
    pub citations: serde_json::Value,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SearchResult {
    pub title: String,
    pub authors: Vec<String>,
    pub published_year: Option<i32>,
    pub doi: Option<String>,
    pub arxiv_id: Option<String>,
    pub abstract_text: Option<String>,
    pub pdf_url: Option<String>,
    pub source: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PaperAnalysisInput {
    pub summary: String,
    #[serde(default = "default_empty_object")]
    pub notes: serde_json::Value,
    #[serde(default = "default_empty_array")]
    pub citations: serde_json::Value,
}

fn default_empty_object() -> serde_json::Value {
    serde_json::json!({})
}

fn default_empty_array() -> serde_json::Value {
    serde_json::json!([])
}
