use serde::{Deserialize, Serialize};

#[derive(Debug, Serialize, Deserialize)]
pub struct ApiResponse<T> {
    pub success: bool,
    pub message: String,
    pub data: Option<T>,
}

impl<T> ApiResponse<T> {
    // Create a successful response
    pub fn success(message: String, data: Option<T>) -> Self {
        Self {
            success: true,
            message,
            data,
        }
    }

    // Create an error response
    pub fn error(message: String) -> Self {
        Self {
            success: false,
            message,
            data: None,
        }
    }
}
