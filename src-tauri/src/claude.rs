use std::sync::LazyLock;
use std::time::Duration;

use base64::Engine;
use reqwest::{Client, StatusCode};
use serde_json::{Value, json};
use sniptranslate_core::model::{ModelError, ModelRequest};
use sniptranslate_core::settings::AppSettings;

const OFFICIAL_URL: &str = "https://api.anthropic.com";
const VERSION: &str = "2023-06-01";
const FALLBACK_BETA: &str = "server-side-fallback-2026-07-01";
// Model families that accept server-side refusal fallbacks. They are requested from the official endpoint only, since
// a custom base URL may lead to a service that rejects the beta.
const FALLBACK_MODEL_PREFIXES: [&str; 4] = [
    "claude-fable-5",
    "claude-mythos-5",
    "claude-opus-5",
    "claude-sonnet-5-5",
];

static CLIENT: LazyLock<Client> = LazyLock::new(|| {
    Client::builder()
        .connect_timeout(Duration::from_secs(30))
        .build()
        .expect("the HTTP client has a valid configuration")
});

/// Streams the text of Claude's answer to the request into the sink as it arrives.
pub async fn stream(
    settings: &AppSettings,
    api_key: &str,
    request: &ModelRequest,
    mut sink: impl FnMut(&str),
) -> Result<(), ModelError> {
    if api_key.trim().is_empty() {
        return Err(ModelError::MissingApiKey);
    }
    let base_url = settings.base_url.trim().trim_end_matches('/');
    let mut content = Vec::new();
    if let Some(image) = &request.image {
        content.push(json!({
            "type": "image",
            "source": {
                "type": "base64",
                "media_type": image.media_type,
                "data": base64::engine::general_purpose::STANDARD.encode(&image.data),
            },
        }));
    }
    content.push(json!({ "type": "text", "text": request.user_text }));
    let mut body = json!({
        "model": settings.model,
        "max_tokens": request.max_tokens,
        "system": request.system,
        "stream": true,
        "output_config": { "effort": request.effort.unwrap_or(settings.effort) },
        "messages": [{ "role": "user", "content": content }],
    });
    let mut post = CLIENT
        .post(format!(
            "{}/v1/messages",
            if base_url.is_empty() {
                OFFICIAL_URL
            } else {
                base_url
            }
        ))
        .header("x-api-key", api_key.trim())
        .header("anthropic-version", VERSION);
    if base_url.is_empty()
        && FALLBACK_MODEL_PREFIXES
            .iter()
            .any(|prefix| settings.model.starts_with(prefix))
    {
        body["fallbacks"] = json!("default");
        post = post.header("anthropic-beta", FALLBACK_BETA);
    }

    let mut response = post
        .json(&body)
        .send()
        .await
        .map_err(|_| ModelError::Network)?;
    let status = response.status();
    if !status.is_success() {
        let message = response
            .json::<Value>()
            .await
            .ok()
            .and_then(|v| v["error"]["message"].as_str().map(str::to_owned))
            .unwrap_or_else(|| status.to_string());
        return Err(match status {
            StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => ModelError::Unauthorized,
            StatusCode::TOO_MANY_REQUESTS => ModelError::RateLimited,
            s if s.is_server_error() || s.as_u16() == 529 => ModelError::Overloaded,
            _ => ModelError::Other(message),
        });
    }

    let mut pending: Vec<u8> = Vec::new();
    let mut stop = None;
    while let Some(chunk) = response.chunk().await.map_err(|_| ModelError::Network)? {
        pending.extend_from_slice(&chunk);
        while let Some(end) = pending.iter().position(|&b| b == b'\n') {
            let line: Vec<u8> = pending.drain(..=end).collect();
            let Some(data) = std::str::from_utf8(&line)
                .ok()
                .and_then(|l| l.trim_end().strip_prefix("data:"))
            else {
                continue;
            };
            let Ok(event) = serde_json::from_str::<Value>(data.trim_start()) else {
                continue;
            };
            match event["type"].as_str() {
                Some("content_block_delta") if event["delta"]["type"] == "text_delta" => {
                    sink(event["delta"]["text"].as_str().unwrap_or_default());
                }
                Some("message_delta") => {
                    if let Some(reason) = event["delta"]["stop_reason"].as_str() {
                        stop = Some(reason.to_owned());
                    }
                }
                Some("error") => {
                    let error = &event["error"];
                    return Err(match error["type"].as_str() {
                        Some("overloaded_error") | Some("api_error") => ModelError::Overloaded,
                        Some("rate_limit_error") => ModelError::RateLimited,
                        _ => ModelError::Other(
                            error["message"].as_str().unwrap_or_default().to_owned(),
                        ),
                    });
                }
                _ => {}
            }
        }
    }
    match stop.as_deref() {
        Some("refusal") => Err(ModelError::Refused),
        Some("max_tokens") => Err(ModelError::Truncated),
        _ => Ok(()),
    }
}
