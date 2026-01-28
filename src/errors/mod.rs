use crate::shared::ApiResponse;
use actix_web::{HttpResponse, ResponseError};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum AppError {
    #[error("Validation error: {0}")]
    Validation(String),

    #[error("Resource not found")]
    NotFound,

    #[error("Internal server error: {0}")]
    Internal(String),

    #[error("S3 error: {0}")]
    S3(String),
}

impl ResponseError for AppError {
    fn error_response(&self) -> HttpResponse {
        let (status, error_message) = match self {
            AppError::Validation(msg) => (actix_web::http::StatusCode::BAD_REQUEST, msg.as_str()),
            AppError::NotFound => (actix_web::http::StatusCode::NOT_FOUND, "Resource not found"),
            AppError::Internal(msg) => {
                log::error!("Internal error: {}", msg);
                (
                    actix_web::http::StatusCode::INTERNAL_SERVER_ERROR,
                    "Internal server error",
                )
            }
            AppError::S3(msg) => {
                log::error!("S3 error: {}", msg);
                (
                    actix_web::http::StatusCode::INTERNAL_SERVER_ERROR,
                    "Storage error",
                )
            }
        };

        HttpResponse::build(status).json(ApiResponse::<()>::error(error_message.to_string()))
    }
}

pub type AppResult<T> = Result<T, AppError>;
