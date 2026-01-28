pub mod config;
pub mod database;
pub mod errors;
pub mod handler;
pub mod models;
pub mod services;
pub mod shared;

// Re-export commonly used types
pub use config::Config;
pub use config::VideoS3Config;
pub use database::create_pool;
pub use errors::{AppError, AppResult};
pub use services::VideoAnalysisService;
pub use shared::api_response;
