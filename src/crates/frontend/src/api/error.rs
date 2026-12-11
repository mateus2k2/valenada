//! The error every API call returns.

/// Why a request failed. `status` is set when the server answered.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ApiError {
    pub status: Option<u16>,
    pub message: String,
}

impl ApiError {
    pub fn network(message: impl Into<String>) -> Self {
        Self {
            status: None,
            message: message.into(),
        }
    }

    pub fn decode(message: impl Into<String>) -> Self {
        Self {
            status: None,
            message: format!("Unexpected response: {}", message.into()),
        }
    }

    /// An error answer. The backend sends its reason as plain text or as a
    /// JSON string, so quotes are stripped and long bodies cut.
    pub fn status(status: u16, status_text: &str, body: &str) -> Self {
        let body = body.trim().trim_matches('"');
        let mut message = format!("{status} {status_text}").trim().to_owned();
        if !body.is_empty() && !body.starts_with('<') {
            message.push_str(": ");
            message.extend(body.chars().take(300));
        }
        Self {
            status: Some(status),
            message,
        }
    }
}

impl std::fmt::Display for ApiError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for ApiError {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_errors_carry_the_reason() {
        let e = ApiError::status(400, "Bad Request", "\"Missing action in request body\"");
        assert_eq!(e.status, Some(400));
        assert_eq!(e.message, "400 Bad Request: Missing action in request body");
        // HTML error pages are not shown.
        let e = ApiError::status(404, "Not Found", "<!DOCTYPE html><html>");
        assert_eq!(e.message, "404 Not Found");
    }
}
