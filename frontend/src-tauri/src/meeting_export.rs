use serde::{Deserialize, Serialize};
use std::ffi::OsStr;
use std::io::Write;
use std::path::Path;
use tauri::WebviewWindow;
use tauri_plugin_dialog::DialogExt;
use tokio::sync::oneshot;
use url::Url;

#[derive(Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub(crate) enum ExportFormat {
    Html,
    Md,
    Srt,
    Vtt,
}

impl ExportFormat {
    fn filter(&self) -> (&'static str, &'static str) {
        match self {
            Self::Html => ("HTML report", "html"),
            Self::Md => ("Markdown report", "md"),
            Self::Srt => ("SubRip subtitles", "srt"),
            Self::Vtt => ("WebVTT subtitles", "vtt"),
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum ExportResult {
    Cancelled,
    Saved,
    Opened,
    OpenFailed,
}

fn has_extension(path: &Path, extension: &str) -> bool {
    path.extension()
        .and_then(OsStr::to_str)
        .is_some_and(|value| value.eq_ignore_ascii_case(extension))
}

fn suggested_filename(filename: &str, extension: &str) -> Result<(), String> {
    if filename.len() > 255
        || filename.trim() != filename
        || filename
            .chars()
            .any(|ch| ch.is_control() || r#"<>:"/\|?*"#.contains(ch))
        || !has_extension(Path::new(filename), extension)
    {
        return Err(format!("Choose a filename ending in .{extension}."));
    }
    Ok(())
}

fn open_default(target: impl AsRef<OsStr>) -> std::io::Result<()> {
    #[cfg(windows)]
    let result = open::that_detached(target);
    #[cfg(not(windows))]
    let result = open::that(target);
    result
}

#[tauri::command]
pub(crate) async fn save_meeting_export(
    window: WebviewWindow,
    format: ExportFormat,
    filename: String,
    content: String,
    open_after_save: bool,
) -> Result<ExportResult, String> {
    let (label, extension) = format.filter();
    suggested_filename(&filename, extension)?;
    if open_after_save && format != ExportFormat::Html {
        return Err("Only HTML reports can be opened for printing.".to_string());
    }

    let (sender, receiver) = oneshot::channel();
    let dialog = window.dialog().file();
    #[cfg(desktop)]
    let dialog = dialog.set_parent(&window);
    dialog
        .set_title("Save meeting export")
        .add_filter(label, &[extension])
        .set_file_name(filename)
        .save_file(move |selection| {
            let _ = sender.send(selection);
        });
    let Some(selection) = receiver
        .await
        .map_err(|_| "Could not open the save dialog.".to_string())?
    else {
        return Ok(ExportResult::Cancelled);
    };

    let path = selection
        .into_path()
        .map_err(|_| "Choose a local folder for the export.".to_string())?;
    // Preserve the exact path selected in the dialog, including overwrite confirmation.
    if !path.is_absolute() || !has_extension(&path, extension) {
        return Err(format!("Choose a local filename ending in .{extension}."));
    }

    tauri::async_runtime::spawn_blocking(move || {
        let parent = path
            .parent()
            .ok_or_else(|| "Choose a local folder for the export.".to_string())?;
        let write_error = |_| "Could not write the meeting export.".to_string();
        let mut temporary = tempfile::NamedTempFile::new_in(parent).map_err(write_error)?;
        temporary
            .write_all(content.as_bytes())
            .map_err(write_error)?;
        temporary
            .persist(&path)
            .map_err(|_| "Could not save the meeting export.".to_string())?;

        Ok(if !open_after_save {
            ExportResult::Saved
        } else if open_default(&path).is_ok() {
            ExportResult::Opened
        } else {
            ExportResult::OpenFailed
        })
    })
    .await
    .map_err(|_| "Could not save the meeting export.".to_string())?
}

const INVALID_EMAIL_DRAFT: &str = "Invalid follow-up email draft.";

fn parse_follow_up_url(value: &str) -> Result<Url, &'static str> {
    if value.len() > 2_000
        || !value.starts_with("mailto:?")
        || value.chars().any(char::is_control)
    {
        return Err(INVALID_EMAIL_DRAFT);
    }

    let url = Url::parse(value).map_err(|_| INVALID_EMAIL_DRAFT)?;
    if url.fragment().is_some() || !url.path().is_empty() {
        return Err(INVALID_EMAIL_DRAFT);
    }

    let mut subject = false;
    let mut body = false;
    for (name, value) in url.query_pairs() {
        match name.as_ref() {
            "subject" if !subject && !value.chars().any(char::is_control) => subject = true,
            "body" if !body && !value.contains('\0') => body = true,
            _ => return Err(INVALID_EMAIL_DRAFT),
        }
    }

    if subject && body {
        Ok(url)
    } else {
        Err(INVALID_EMAIL_DRAFT)
    }
}

#[tauri::command]
pub(crate) async fn open_meeting_follow_up(mailto_url: String) -> Result<(), String> {
    let url = parse_follow_up_url(&mailto_url).map_err(str::to_string)?;
    tauri::async_runtime::spawn_blocking(move || {
        open_default(url.as_str())
            .map_err(|_| "Could not open your mail app. You can copy the draft instead.".to_string())
    })
    .await
    .map_err(|_| "Could not open your mail app. You can copy the draft instead.".to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_matching_basename_is_offered_as_the_default() {
        assert!(suggested_filename("recap.HTML", "html").is_ok());
        for invalid in [
            "../recap.html",
            r"sub\recap.html",
            "C:recap.html",
            "recap.exe",
        ] {
            assert!(suggested_filename(invalid, "html").is_err(), "{invalid}");
        }
    }

    #[test]
    fn follow_up_accepts_encoded_subject_and_body_without_recipients() {
        let url = parse_follow_up_url("mailto:?subject=Follow-up%20%26%20notes&body=Hello%0D%0A")
            .unwrap();
        let pairs = url.query_pairs().collect::<Vec<_>>();
        assert_eq!(pairs.len(), 2);
        assert_eq!(pairs[0].0, "subject");
        assert_eq!(pairs[0].1, "Follow-up & notes");
        assert_eq!(pairs[1].0, "body");
        assert_eq!(pairs[1].1, "Hello\r\n");
    }

    #[test]
    fn follow_up_rejects_other_schemes_recipients_and_header_injection() {
        for invalid in [
            "https://example.com/",
            "mailto:recipient@example.com?subject=Recap&body=Notes",
            "mailto:?subject=Recap&subject=Other&body=Notes",
            "mailto:?subject=Recap&body=Notes&bcc=recipient@example.com",
            "mailto:?subject=Recap%0D%0ABcc%3Arecipient@example.com&body=Notes",
            "mailto:?subject=Recap&body=Notes%00",
            "mailto:?subject=Recap&body=Notes#fragment",
        ] {
            assert!(parse_follow_up_url(invalid).is_err(), "{invalid}");
        }
        let oversized = format!("mailto:?subject=Recap&body={}", "x".repeat(2_000));
        assert!(parse_follow_up_url(&oversized).is_err());
    }
}
