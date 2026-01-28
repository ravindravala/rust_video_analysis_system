use aws_config::{BehaviorVersion, Region};
use aws_sdk_s3::{Client, presigning::PresigningConfig};
use chrono::{TimeZone, Utc};
use std::path::Path;
use std::time::Duration;
use uuid::Uuid;

use crate::{
    config::VideoS3Config,
    errors::{AppError, AppResult},
    models::{
        ALLOWED_VIDEO_TYPES, InitVideoAnalysisItem, MAX_VIDEO_SIZE,
        VideoAnalysisDeletedResponse, VideoAnalysisInitItemResponse, VideoAnalysisItemResponse,
    },
};

const PRESIGNED_UPLOAD_EXPIRATION_SECS: u64 = 15 * 60;
const PRESIGNED_GET_EXPIRATION_SECS: u64 = 15 * 60;
const S3_PREFIX: &str = "video-analysis/raw/";

pub struct VideoAnalysisService {
    s3_client: Client,
    config: VideoS3Config,
}

impl VideoAnalysisService {
    pub async fn new(config: VideoS3Config) -> AppResult<Self> {
        let aws_config = aws_config::defaults(BehaviorVersion::latest())
            .region(Region::new(config.region.clone()))
            .load()
            .await;

        let s3_client = Client::new(&aws_config);

        Ok(Self { s3_client, config })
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

        let mut responses: Vec<VideoAnalysisInitItemResponse> = Vec::with_capacity(videos.len());

        for v in videos {
            let id = Uuid::new_v4();
            let s3_key = self.generate_s3_key(id, &v.file_name, &v.content_type);

            // Generate presigned PUT URL with metadata
            let upload_url = self
                .generate_presigned_put_url(&s3_key, &v.content_type, &v.file_name, v.size_bytes)
                .await?;

            responses.push(VideoAnalysisInitItemResponse {
                id,
                original_file_name: v.file_name.clone(),
                content_type: v.content_type.clone(),
                size_bytes: v.size_bytes,
                status: "upload_url_generated".to_string(),
                upload_url,
                upload_url_expires_in_secs: PRESIGNED_UPLOAD_EXPIRATION_SECS,
            });
        }

        Ok(responses)
    }

    pub async fn get_all_videos(&self) -> AppResult<Vec<VideoAnalysisItemResponse>> {
        let mut videos = Vec::new();
        let mut continuation_token: Option<String> = None;

        loop {
            let mut request = self
                .s3_client
                .list_objects_v2()
                .bucket(&self.config.bucket_name)
                .prefix(S3_PREFIX);

            if let Some(token) = continuation_token {
                request = request.continuation_token(token);
            }

            let response = request
                .send()
                .await
                .map_err(|e| AppError::S3(format!("Failed to list objects: {}", e)))?;

            if let Some(ref contents) = response.contents {
                for obj in contents {
                    let s3_key = match obj.key() {
                        Some(key) => key.to_string(),
                        None => continue,
                    };

                    // Get object metadata (head object)
                    let head_response = self
                        .s3_client
                        .head_object()
                        .bucket(&self.config.bucket_name)
                        .key(&s3_key)
                        .send()
                        .await
                        .map_err(|e| {
                            AppError::S3(format!("Failed to get object metadata: {}", e))
                        })?;

                    // Extract metadata
                    let original_file_name = head_response
                        .metadata()
                        .and_then(|m| m.get("original-file-name"))
                        .map(|s| s.to_string())
                        .unwrap_or_else(|| self.extract_filename_from_key(&s3_key));

                    let content_type = head_response
                        .content_type()
                        .map(|s| s.to_string())
                        .unwrap_or_else(|| "video/mp4".to_string());

                    let size_bytes = head_response.content_length().unwrap_or(0);

                    let last_modified = obj
                        .last_modified()
                        .and_then(|dt| {
                            Utc.timestamp_opt(dt.secs(), dt.subsec_nanos()).single()
                        })
                        .unwrap_or_else(Utc::now);

                    // Generate presigned GET URL
                    let video_url = self.generate_presigned_get_url(&s3_key).await?;

                    videos.push(VideoAnalysisItemResponse {
                        s3_key,
                        original_file_name,
                        content_type,
                        size_bytes,
                        video_url,
                        video_url_expires_in_secs: PRESIGNED_GET_EXPIRATION_SECS,
                        last_modified,
                    });
                }
            }

            // Check if there are more objects to fetch
            if response.is_truncated() == Some(true) {
                continuation_token = response.next_continuation_token;
            } else {
                break;
            }
        }

        // Sort by last_modified descending (newest first)
        videos.sort_by(|a, b| b.last_modified.cmp(&a.last_modified));

        Ok(videos)
    }

    pub async fn delete_video(&self, s3_key: &str) -> AppResult<VideoAnalysisDeletedResponse> {
        // Verify the key exists and is within our prefix
        if !s3_key.starts_with(S3_PREFIX) {
            return Err(AppError::Validation(
                "Invalid video key: must be within video-analysis/raw/ prefix".to_string(),
            ));
        }

        // Check if object exists
        self.s3_client
            .head_object()
            .bucket(&self.config.bucket_name)
            .key(s3_key)
            .send()
            .await
            .map_err(|_| AppError::NotFound)?;

        // Delete the object
        self.s3_client
            .delete_object()
            .bucket(&self.config.bucket_name)
            .key(s3_key)
            .send()
            .await
            .map_err(|e| AppError::S3(format!("Failed to delete from S3: {}", e)))?;

        Ok(VideoAnalysisDeletedResponse {
            s3_key: s3_key.to_string(),
            message: "Video deleted successfully".to_string(),
        })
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
        format!("{}{}-{}{}", S3_PREFIX, video_id, timestamp, ext)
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

    fn extract_filename_from_key(&self, s3_key: &str) -> String {
        s3_key
            .split('/')
            .last()
            .unwrap_or("unknown")
            .to_string()
    }

    async fn generate_presigned_put_url(
        &self,
        s3_key: &str,
        content_type: &str,
        original_file_name: &str,
        size_bytes: i64,
    ) -> AppResult<String> {
        let presigned_req = self
            .s3_client
            .put_object()
            .bucket(&self.config.bucket_name)
            .key(s3_key)
            .content_type(content_type)
            .metadata("original-file-name", original_file_name)
            .metadata("size-bytes", size_bytes.to_string())
            .presigned(
                PresigningConfig::expires_in(Duration::from_secs(PRESIGNED_UPLOAD_EXPIRATION_SECS))
                    .map_err(|e| AppError::Internal(e.to_string()))?,
            )
            .await
            .map_err(|e| AppError::S3(format!("Failed to presign upload URL: {}", e)))?;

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
            .map_err(|e| AppError::S3(format!("Failed to presign video URL: {}", e)))?;

        Ok(presigned_req.uri().to_string())
    }
}
