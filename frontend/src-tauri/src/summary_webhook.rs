//! User-initiated delivery of a reviewed summary to a single HTTPS endpoint.
use reqwest::{redirect::Policy, Client, Url};
use serde::{Deserialize, Serialize};
use std::time::Duration;

const MAX_MARKDOWN_BYTES: usize = 256 * 1024;

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SummaryWebhookPayload {
    meeting_title: String,
    summary_markdown: String,
}

fn endpoint_url(endpoint: &str) -> Result<Url, String> {
    let endpoint = endpoint.trim();
    let invalid = || {
        "Enter a valid HTTPS webhook URL without embedded credentials or a fragment.".to_string()
    };
    if endpoint.len() > 4096
        || !endpoint.starts_with("https://")
        || endpoint.chars().any(char::is_whitespace)
        || endpoint.contains('\\')
        || endpoint
            .strip_prefix("https://")
            .and_then(|rest| rest.split(['/', '?', '#']).next())
            .map_or(true, |authority| authority.is_empty() || authority.contains('@'))
    {
        return Err(invalid());
    }
    let url = Url::parse(endpoint).map_err(|_| invalid())?;
    if url.scheme() != "https"
        || !url.has_host()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.fragment().is_some()
    {
        return Err(invalid());
    }
    Ok(url)
}

fn validate_payload(payload: &SummaryWebhookPayload) -> Result<(), String> {
    if payload.meeting_title.trim().is_empty() || payload.meeting_title.len() > 4096 {
        return Err("Enter a meeting title of no more than 4 KiB.".into());
    }
    if payload.summary_markdown.trim().is_empty()
        || payload.summary_markdown.len() > MAX_MARKDOWN_BYTES
    {
        return Err("Enter a summary of no more than 256 KiB.".into());
    }
    Ok(())
}

#[tauri::command]
pub async fn send_summary_webhook(
    endpoint: String,
    payload: SummaryWebhookPayload,
) -> Result<u16, String> {
    let url = endpoint_url(&endpoint)?;
    validate_payload(&payload)?;

    let client = Client::builder()
        .https_only(true)
        .redirect(Policy::none())
        .connect_timeout(Duration::from_secs(5))
        .timeout(Duration::from_secs(15))
        .build()
        .map_err(|_| "Could not initialize webhook delivery.".to_string())?;

    // Do not log the endpoint, request, response body, or transport error.
    let response = client.post(url).json(&payload).send().await.map_err(|_| {
        "Delivery could not be confirmed. Check your workflow before retrying.".to_string()
    })?;
    let status = response.status();
    if !status.is_success() {
        return Err(format!(
            "The webhook returned HTTP {}. Check your workflow before retrying.",
            status.as_u16()
        ));
    }
    Ok(status.as_u16())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn permits_https_path_and_query_but_no_credentials_or_fragment() {
        let url = endpoint_url(" https://example.test/meet?key=demo ").unwrap();
        assert_eq!(url.as_str(), "https://example.test/meet?key=demo");
        for value in [
            "http://example.test/meet",
            "https:example.test/meet",
            "https:///example.test/meet",
            "https://name:password@example.test/meet",
            "https://@example.test/meet",
            "https://example.test/meet#ignored",
            "https://example.test/white space",
        ] {
            assert!(endpoint_url(value).is_err(), "accepted {value}");
        }
    }

    #[test]
    fn payload_has_only_previewed_fields_and_enforces_utf8_byte_limits() {
        let mut payload = SummaryWebhookPayload {
            meeting_title: "Planning".into(),
            summary_markdown: "# Decision\nProceed.".into(),
        };
        assert!(validate_payload(&payload).is_ok());
        assert_eq!(serde_json::to_value(&payload).unwrap(), serde_json::json!({
            "meetingTitle": "Planning",
            "summaryMarkdown": "# Decision\nProceed."
        }));
        payload.summary_markdown = "🙂".repeat(MAX_MARKDOWN_BYTES / 4 + 1);
        assert!(validate_payload(&payload).is_err());
        payload.summary_markdown = "  ".into();
        assert!(validate_payload(&payload).is_err());
    }
}
