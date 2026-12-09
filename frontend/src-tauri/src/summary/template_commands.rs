use crate::summary::templates;
use serde::{Deserialize, Serialize};
use std::io::{Read, Write};
use std::path::PathBuf;
use tauri::{Runtime, WebviewWindow};
use tauri_plugin_dialog::DialogExt;
use log::{info, warn};

/// Template metadata for UI display
#[derive(Debug, Serialize, Deserialize)]
pub struct TemplateInfo {
    /// Template identifier (e.g., "daily_standup", "standard_meeting")
    pub id: String,

    /// Display name for the template
    pub name: String,

    /// Brief description of the template's purpose
    pub description: String,
}

/// Detailed template structure for preview/debugging
#[derive(Debug, Serialize, Deserialize)]
pub struct TemplateDetails {
    /// Template identifier
    pub id: String,

    /// Display name
    pub name: String,

    /// Description
    pub description: String,

    /// List of section titles in order
    pub sections: Vec<String>,
}

/// Lists all available templates
///
/// Returns templates from both built-in (embedded) and custom (user data directory) sources.
/// Templates are automatically discovered - no code changes needed to add new templates.
///
/// # Returns
/// Vector of TemplateInfo with id, name, and description for each template
#[tauri::command]
pub async fn api_list_templates<R: Runtime>(
    _app: tauri::AppHandle<R>,
) -> Result<Vec<TemplateInfo>, String> {
    info!("api_list_templates called");

    let templates = templates::list_templates();

    let template_infos: Vec<TemplateInfo> = templates
        .into_iter()
        .map(|(id, name, description)| TemplateInfo {
            id,
            name,
            description,
        })
        .collect();

    info!("Found {} available templates", template_infos.len());

    Ok(template_infos)
}

/// Gets detailed information about a specific template
///
/// # Arguments
/// * `template_id` - Template identifier (e.g., "daily_standup")
///
/// # Returns
/// TemplateDetails with full template structure
#[tauri::command]
pub async fn api_get_template_details<R: Runtime>(
    _app: tauri::AppHandle<R>,
    template_id: String,
) -> Result<TemplateDetails, String> {
    info!("api_get_template_details called for template_id: {}", template_id);

    let template = templates::get_template(&template_id)?;

    let section_titles: Vec<String> = template
        .sections
        .iter()
        .map(|section| section.title.clone())
        .collect();

    let details = TemplateDetails {
        id: template_id,
        name: template.name,
        description: template.description,
        sections: section_titles,
    };

    info!("Retrieved template details for '{}'", details.name);

    Ok(details)
}

/// Validates a custom template JSON string
///
/// Useful for template editor UI or validation before saving custom templates
///
/// # Arguments
/// * `template_json` - Raw JSON string of the template
///
/// # Returns
/// Ok(template_name) if valid, Err(error_message) if invalid
#[tauri::command]
pub async fn api_validate_template<R: Runtime>(
    _app: tauri::AppHandle<R>,
    template_json: String,
) -> Result<String, String> {
    info!("api_validate_template called");

    match templates::validate_and_parse_template(&template_json) {
        Ok(template) => {
            info!("Template '{}' validated successfully", template.name);
            Ok(template.name)
        }
        Err(e) => {
            warn!("Template validation failed: {}", e);
            Err(e)
        }
    }
}

#[derive(Serialize)]
pub struct TemplateDefinition {
    template: templates::Template,
    editable: bool,
}

#[tauri::command]
pub async fn api_get_template_definition(template_id: String) -> Result<TemplateDefinition, String> {
    tauri::async_runtime::spawn_blocking(move || {
        Ok(TemplateDefinition {
            template: templates::get_template(&template_id)?,
            editable: templates::is_managed_template(&template_id),
        })
    })
    .await
    .map_err(|_| "Could not open the template.".to_string())?
}

#[tauri::command]
pub async fn api_save_template_definition(
    template_id: Option<String>,
    template: templates::Template,
) -> Result<TemplateInfo, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let id = templates::save_managed_template(template_id.as_deref(), &template)?;
        Ok(TemplateInfo { id, name: template.name, description: template.description })
    })
    .await
    .map_err(|_| "Could not save the template.".to_string())?
}

fn select_template_file<R: Runtime>(
    window: &WebviewWindow<R>,
    saving: bool,
) -> Result<Option<PathBuf>, String> {
    let dialog = window.dialog().file().add_filter("Summary template", &["json"]);
    #[cfg(desktop)]
    let dialog = dialog.set_parent(window);
    let selected = if saving {
        dialog.set_file_name("summary-template.json").blocking_save_file()
    } else {
        dialog.blocking_pick_file()
    };
    let Some(selected) = selected else { return Ok(None); };
    let path = selected.into_path().map_err(|_| "Choose a local JSON file.")?;
    if !path.is_absolute() || !path.extension().and_then(|value| value.to_str())
        .is_some_and(|extension| extension.eq_ignore_ascii_case("json"))
    {
        return Err("Choose a local filename ending in .json.".into());
    }
    Ok(Some(path))
}

#[tauri::command]
pub async fn api_import_template_definition<R: Runtime>(
    window: WebviewWindow<R>,
) -> Result<Option<templates::Template>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let Some(path) = select_template_file(&window, false)? else { return Ok(None); };
        let file = std::fs::File::open(path).map_err(|_| "Could not read the selected template.")?;
        let mut json = String::new();
        file.take((templates::MAX_TEMPLATE_BYTES + 1) as u64)
            .read_to_string(&mut json)
            .map_err(|_| "Could not read the template as UTF-8 JSON.")?;
        if json.len() > templates::MAX_TEMPLATE_BYTES {
            return Err("Templates must be smaller than 128 KiB.".into());
        }
        templates::validate_and_parse_template(&json).map(Some)
    })
    .await
    .map_err(|_| "Could not import the template.".to_string())?
}

#[tauri::command]
pub async fn api_export_template_definition<R: Runtime>(
    window: WebviewWindow<R>,
    template: templates::Template,
) -> Result<bool, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let json = templates::template_json(&template)?;
        let Some(path) = select_template_file(&window, true)? else { return Ok(false); };
        let directory = path.parent().ok_or("Choose a local folder for the template.")?;
        let write_error = |_| "Could not write the exported template.";
        let mut file = tempfile::NamedTempFile::new_in(directory).map_err(write_error)?;
        file.write_all(&json).map_err(write_error)?;
        file.persist(path).map_err(|error| write_error(error.error))?;
        Ok(true)
    })
    .await
    .map_err(|_| "Could not export the template.".to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn test_list_templates() {
        // This test requires the templates to be embedded/available
        // In a real test environment, you might want to mock the templates module

        // For now, just verify the function compiles and runs
        // You can expand this with more specific assertions
    }

    #[tokio::test]
    async fn test_validate_template_valid() {
        let valid_json = r#"
        {
            "name": "Test Template",
            "description": "A test template",
            "sections": [
                {
                    "title": "Summary",
                    "instruction": "Provide a summary",
                    "format": "paragraph"
                }
            ]
        }"#;

        // Mock app handle would be needed for actual testing
        // For now, test the validation logic directly
        let result = templates::validate_and_parse_template(valid_json);
        assert!(result.is_ok());
    }

    #[tokio::test]
    async fn test_validate_template_invalid() {
        let invalid_json = "invalid json";

        let result = templates::validate_and_parse_template(invalid_json);
        assert!(result.is_err());
    }
}
