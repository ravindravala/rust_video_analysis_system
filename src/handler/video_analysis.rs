use actix_web::{HttpResponse, Result, web};
use uuid::Uuid;
use validator::Validate;

use crate::{
    errors::AppError, models::InitVideoAnalysesRequest, services::VideoAnalysisService,
    shared::ApiResponse,
};

/// Initialize uploads for multiple videos (direct-to-S3).
/// POST /api/video_analysis/videos
pub async fn init_video_uploads(
    video_analysis_service: web::Data<VideoAnalysisService>,
    payload: web::Json<InitVideoAnalysesRequest>,
) -> Result<HttpResponse, AppError> {
    payload
        .validate()
        .map_err(|e| AppError::Validation(e.to_string()))?;

    let items = video_analysis_service
        .init_video_uploads(payload.into_inner().videos)
        .await?;

    Ok(HttpResponse::Created().json(ApiResponse::success(
        format!("Initialized {} upload(s).", items.len()),
        Some(items),
    )))
}

/// List all videos (with fresh presigned URLs each call).
/// GET /api/video_analysis/videos
pub async fn get_all_videos(
    video_analysis_service: web::Data<VideoAnalysisService>,
) -> Result<HttpResponse, AppError> {
    let videos = video_analysis_service.get_all_videos().await?;

    Ok(HttpResponse::Ok().json(ApiResponse::success(
        format!("Found {} video(s).", videos.len()),
        Some(videos),
    )))
}

/// Delete a video by ID (DB + S3).
/// DELETE /api/video_analysis/videos/{video_id}
pub async fn delete_video_by_id(
    video_analysis_service: web::Data<VideoAnalysisService>,
    video_id: web::Path<Uuid>,
) -> Result<HttpResponse, AppError> {
    let deleted = video_analysis_service
        .delete_video(video_id.into_inner())
        .await?;

    Ok(HttpResponse::Ok().json(ApiResponse::success(
        "Video deleted successfully.".to_string(),
        Some(deleted),
    )))
}
