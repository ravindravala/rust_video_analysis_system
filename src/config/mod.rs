use serde::Deserialize;
use std::env;

#[derive(Debug, Clone, Deserialize)]
pub struct Config {
    pub server_host: String,
    pub server_port: u16,
}

#[derive(Debug, Clone, Deserialize)]
pub struct VideoS3Config {
    pub region: String,
    pub bucket_name: String,
}

impl Config {
    pub fn from_env() -> Self {
        dotenvy::dotenv().ok();

        Self {
            server_host: env::var("SERVER_HOST").unwrap_or_else(|_| "127.0.0.1".to_string()),
            server_port: env::var("SERVER_PORT")
                .unwrap_or_else(|_| "8080".to_string())
                .parse()
                .expect("SERVER_PORT must be a valid number"),
        }
    }
}

impl VideoS3Config {
    pub fn from_env() -> Self {
        dotenvy::dotenv().ok();

        Self {
            region: env::var("AWS_REGION").unwrap_or_else(|_| "us-east-1".to_string()),
            bucket_name: env::var("VIDEO_S3_BUCKET_NAME")
                .expect("VIDEO_S3_BUCKET_NAME must be set"),
        }
    }
}
