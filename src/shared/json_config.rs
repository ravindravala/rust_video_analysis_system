use crate::AppError;
use actix_web::web;

/// Configure JSON parsing with custom error handling
pub fn json_config() -> web::JsonConfig {
    web::JsonConfig::default()
        .limit(4096)
        .error_handler(|err, _req| {
            use actix_web::error::JsonPayloadError;

            let error_message = match &err {
                JsonPayloadError::Deserialize(e) => {
                    let error_str = e.to_string();

                    if error_str.contains("missing field") {
                        // Extract just the field name from error message
                        error_str
                            .split('`')
                            .nth(1)
                            .map(|field| format!("{} is missing", field))
                            .unwrap_or_else(|| "Required field is missing".to_string())
                    } else if error_str.contains("invalid type") {
                        // Handle type errors
                        if let Some(field) = extract_field_from_error(&error_str) {
                            format!("{} has invalid type", field)
                        } else {
                            "Invalid data type in request".to_string()
                        }
                    } else if error_str.contains("invalid value") {
                        // Handle invalid values
                        if let Some(field) = extract_field_from_error(&error_str) {
                            format!("{} has invalid value", field)
                        } else {
                            "Invalid value in request".to_string()
                        }
                    } else {
                        // Generic error
                        "Invalid request format".to_string()
                    }
                }
                JsonPayloadError::ContentType => {
                    "Content-Type must be application/json".to_string()
                }
                JsonPayloadError::Payload(e) => {
                    log::error!("Payload error: {}", e);
                    "Error reading request body".to_string()
                }
                _ => "Invalid request".to_string(),
            };

            AppError::Validation(error_message).into()
        })
}

/// Helper function to extract field name from serde error messages
fn extract_field_from_error(error_str: &str) -> Option<String> {
    // Try to extract field name between backticks
    error_str
        .split('`')
        .nth(1)
        .map(|s| s.to_string())
        .or_else(|| {
            // If no backticks, try to find field name after "field"
            if error_str.contains("field") {
                error_str
                    .split_whitespace()
                    .skip_while(|&word| word != "field")
                    .nth(1)
                    .map(|s| s.trim_matches(|c: char| !c.is_alphanumeric()).to_string())
            } else {
                None
            }
        })
}
