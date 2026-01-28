use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::FromRow;
use uuid::Uuid;
use validator::Validate;

pub const MAX_VIDEO_SIZE: usize = 500 * 1024 * 1024; // 500 MB
pub const ALLOWED_VIDEO_TYPES: &[&str] = &[
    "video/mp4",
    "video/mpeg",
    "video/quicktime",
    "video/x-msvideo",
    "video/webm",
    "video/x-matroska",
    "video/mov",
];

fn validate_content_type(content_type: &str) -> Result<(), validator::ValidationError> {
    let normalized = content_type.to_lowercase();
    if ALLOWED_VIDEO_TYPES.contains(&normalized.as_str()) {
        Ok(())
    } else {
        Err(validator::ValidationError::new("invalid_content_type"))
    }
}

fn validate_size_bytes(size_bytes: i64) -> Result<(), validator::ValidationError> {
    if size_bytes <= 0 {
        return Err(validator::ValidationError::new("invalid_size"));
    }
    if (size_bytes as usize) > MAX_VIDEO_SIZE {
        return Err(validator::ValidationError::new("file_too_large"));
    }
    Ok(())
}

#[derive(Debug, Serialize, Deserialize, FromRow, Clone)]
pub struct VideoAnalysis {
    pub id: Uuid,
    pub s3_key: String,
    pub original_file_name: String,
    pub content_type: String,
    pub size_bytes: i64,
    pub status: String,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Serialize, Deserialize, Validate)]
pub struct InitVideoAnalysesRequest {
    #[validate(length(min = 1, message = "At least one video is required"))]
    #[validate(nested)]
    pub videos: Vec<InitVideoAnalysisItem>,
}

#[derive(Debug, Serialize, Deserialize, Validate)]
pub struct InitVideoAnalysisItem {
    #[validate(length(min = 1, message = "file_name is required"))]
    pub file_name: String,

    #[validate(length(min = 1, message = "content_type is required"))]
    #[validate(custom(function = "validate_content_type"))]
    pub content_type: String,

    #[validate(custom(function = "validate_size_bytes"))]
    pub size_bytes: i64,
}

#[derive(Debug, Serialize, Clone)]
pub struct VideoAnalysisInitItemResponse {
    pub id: Uuid,
    pub original_file_name: String,
    pub content_type: String,
    pub size_bytes: i64,
    pub status: String,
    pub upload_url: String,
    pub upload_url_expires_in_secs: u64,
}

#[derive(Debug, Serialize, Clone)]
pub struct VideoAnalysisItemResponse {
    pub id: Uuid,
    pub original_file_name: String,
    pub content_type: String,
    pub size_bytes: i64,
    pub status: String,
    pub video_url: String,
    pub video_url_expires_in_secs: u64,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Serialize, Clone)]
pub struct VideoAnalysisDeletedResponse {
    pub id: Uuid,
    pub original_file_name: String,
    pub content_type: String,
    pub size_bytes: i64,
    pub status: String,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

impl From<VideoAnalysis> for VideoAnalysisDeletedResponse {
    fn from(value: VideoAnalysis) -> Self {
        Self {
            id: value.id,
            original_file_name: value.original_file_name,
            content_type: value.content_type,
            size_bytes: value.size_bytes,
            status: value.status,
            created_at: value.created_at,
            updated_at: value.updated_at,
        }
    }
}
