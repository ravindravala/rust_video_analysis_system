use aws_config::{BehaviorVersion, Region};
use aws_sdk_s3::{Client, presigning::PresigningConfig};
use chrono::Utc;
use sqlx::PgPool;
use std::path::Path;
use std::time::Duration;
use uuid::Uuid;

use crate::{
    config::VideoS3Config,
    errors::{AppError, AppResult},
    models::{
        ALLOWED_VIDEO_TYPES, InitVideoAnalysisItem, MAX_VIDEO_SIZE, VideoAnalysis,
        VideoAnalysisDeletedResponse, VideoAnalysisInitItemResponse, VideoAnalysisItemResponse,
    },
};

const PRESIGNED_UPLOAD_EXPIRATION_SECS: u64 = 15 * 60;
const PRESIGNED_GET_EXPIRATION_SECS: u64 = 15 * 60;

pub struct VideoAnalysisService {
    db: PgPool,
    s3_client: Client,
    config: VideoS3Config,
}

impl VideoAnalysisService {
    pub async fn new(db: PgPool, config: VideoS3Config) -> AppResult<Self> {
        let aws_config = aws_config::defaults(BehaviorVersion::latest())
            .region(Region::new(config.region.clone()))
            .load()
            .await;

        let s3_client = Client::new(&aws_config);

        Ok(Self {
            db,
            s3_client,
            config,
        })
    }

    pub async fn init_video_uploads(
        &self,
        videos: Vec<InitVideoAnalysisItem>,
    ) -> AppResult<Vec<VideoAnalysisInitItemResponse>> {
        if videos.is_empty() {
            return Err(AppError::Validation(
                "At least one video is required".to_string(),
            ));
        }

        for v in &videos {
            self.validate_init_item(v)?;
        }

        let mut prepared: Vec<(Uuid, String, InitVideoAnalysisItem)> =
            Vec::with_capacity(videos.len());
        for v in videos {
            let id = Uuid::new_v4();
            let s3_key = self.generate_s3_key(id, &v.file_name, &v.content_type);
            prepared.push((id, s3_key, v));
        }

        let mut responses: Vec<VideoAnalysisInitItemResponse> = Vec::with_capacity(prepared.len());
        for (id, s3_key, item) in &prepared {
            let upload_url = self
                .generate_presigned_put_url(s3_key, &item.content_type)
                .await?;
            responses.push(VideoAnalysisInitItemResponse {
                id: *id,
                original_file_name: item.file_name.clone(),
                content_type: item.content_type.clone(),
                size_bytes: item.size_bytes,
                status: "initiated".to_string(),
                upload_url,
                upload_url_expires_in_secs: PRESIGNED_UPLOAD_EXPIRATION_SECS,
            });
        }

        let mut tx = self.db.begin().await.map_err(AppError::from)?;
        for (id, s3_key, item) in prepared {
            sqlx::query(
                r#"
                INSERT INTO video_analysis (id, s3_key, original_file_name, content_type, size_bytes, status)
                VALUES ($1, $2, $3, $4, $5, 'initiated')
                "#,
            )
            .bind(id)
            .bind(s3_key)
            .bind(item.file_name)
            .bind(item.content_type)
            .bind(item.size_bytes)
            .execute(&mut *tx)
            .await
            .map_err(AppError::from)?;
        }
        tx.commit().await.map_err(AppError::from)?;

        Ok(responses)
    }

    pub async fn get_all_videos(&self) -> AppResult<Vec<VideoAnalysisItemResponse>> {
        let rows = sqlx::query_as::<_, VideoAnalysis>(
            r#"
            SELECT id, s3_key, original_file_name, content_type, size_bytes, status, created_at, updated_at
            FROM video_analysis
            ORDER BY created_at DESC
            "#,
        )
        .fetch_all(&self.db)
        .await
        .map_err(AppError::from)?;

        let mut out = Vec::with_capacity(rows.len());
        for v in rows {
            let url = self.generate_presigned_get_url(&v.s3_key).await?;
            out.push(VideoAnalysisItemResponse {
                id: v.id,
                original_file_name: v.original_file_name,
                content_type: v.content_type,
                size_bytes: v.size_bytes,
                status: v.status,
                video_url: url,
                video_url_expires_in_secs: PRESIGNED_GET_EXPIRATION_SECS,
                created_at: v.created_at,
                updated_at: v.updated_at,
            });
        }

        Ok(out)
    }

    pub async fn delete_video(&self, video_id: Uuid) -> AppResult<VideoAnalysisDeletedResponse> {
        let video = sqlx::query_as::<_, VideoAnalysis>(
            r#"
            SELECT id, s3_key, original_file_name, content_type, size_bytes, status, created_at, updated_at
            FROM video_analysis
            WHERE id = $1
            "#,
        )
        .bind(video_id)
        .fetch_optional(&self.db)
        .await
        .map_err(AppError::from)?
        .ok_or(AppError::NotFound)?;

        if let Err(e) = self.delete_from_s3(&video.s3_key).await {
            log::warn!(
                "Failed to delete video from S3 (bucket={} key={}): {}. Continuing with DB deletion.",
                self.config.bucket_name,
                video.s3_key,
                e
            );
        }

        sqlx::query(
            r#"
            DELETE FROM video_analysis
            WHERE id = $1
            "#,
        )
        .bind(video_id)
        .execute(&self.db)
        .await
        .map_err(AppError::from)?;

        Ok(VideoAnalysisDeletedResponse::from(video))
    }

    fn validate_init_item(&self, item: &InitVideoAnalysisItem) -> AppResult<()> {
        if item.file_name.trim().is_empty() {
            return Err(AppError::Validation("file_name is required".to_string()));
        }

        if item.size_bytes <= 0 {
            return Err(AppError::Validation("size_bytes must be > 0".to_string()));
        }

        if (item.size_bytes as usize) > MAX_VIDEO_SIZE {
            let max_mb = MAX_VIDEO_SIZE as f64 / (1024.0 * 1024.0);
            return Err(AppError::Validation(format!(
                "Video file too large. Maximum allowed size is {:.0} MB.",
                max_mb
            )));
        }

        let normalized = item.content_type.to_lowercase();
        if !ALLOWED_VIDEO_TYPES.contains(&normalized.as_str()) {
            return Err(AppError::Validation(format!(
                "Invalid video file type: '{}'. Allowed types: MP4, MPEG, QuickTime, AVI, WebM, MKV, MOV.",
                item.content_type
            )));
        }

        Ok(())
    }

    fn generate_s3_key(
        &self,
        video_id: Uuid,
        original_filename: &str,
        content_type: &str,
    ) -> String {
        let ext = self.get_file_extension(original_filename, content_type);
        let timestamp = Utc::now().timestamp();
        format!("video-analysis/raw/{}-{}{}", video_id, timestamp, ext)
    }

    fn get_file_extension(&self, filename: &str, content_type: &str) -> String {
        if let Some(ext) = Path::new(filename).extension().and_then(|e| e.to_str()) {
            if !ext.trim().is_empty() {
                return format!(".{}", ext);
            }
        }

        match content_type.to_lowercase().as_str() {
            "video/mp4" => ".mp4",
            "video/mpeg" => ".mpeg",
            "video/quicktime" => ".mov",
            "video/x-msvideo" => ".avi",
            "video/webm" => ".webm",
            "video/x-matroska" => ".mkv",
            "video/mov" => ".mov",
            _ => ".mp4",
        }
        .to_string()
    }

    async fn generate_presigned_put_url(
        &self,
        s3_key: &str,
        content_type: &str,
    ) -> AppResult<String> {
        let presigned_req = self
            .s3_client
            .put_object()
            .bucket(&self.config.bucket_name)
            .key(s3_key)
            .content_type(content_type)
            .presigned(
                PresigningConfig::expires_in(Duration::from_secs(PRESIGNED_UPLOAD_EXPIRATION_SECS))
                    .map_err(|e| AppError::Internal(e.to_string()))?,
            )
            .await
            .map_err(|e| AppError::Internal(format!("Failed to presign upload URL: {}", e)))?;

        Ok(presigned_req.uri().to_string())
    }

    async fn generate_presigned_get_url(&self, s3_key: &str) -> AppResult<String> {
        let presigned_req = self
            .s3_client
            .get_object()
            .bucket(&self.config.bucket_name)
            .key(s3_key)
            .presigned(
                PresigningConfig::expires_in(Duration::from_secs(PRESIGNED_GET_EXPIRATION_SECS))
                    .map_err(|e| AppError::Internal(e.to_string()))?,
            )
            .await
            .map_err(|e| AppError::Internal(format!("Failed to presign video URL: {}", e)))?;

        Ok(presigned_req.uri().to_string())
    }

    async fn delete_from_s3(&self, s3_key: &str) -> AppResult<()> {
        self.s3_client
            .delete_object()
            .bucket(&self.config.bucket_name)
            .key(s3_key)
            .send()
            .await
            .map_err(|e| AppError::Internal(format!("Failed to delete from S3: {}", e)))?;

        Ok(())
    }
}
