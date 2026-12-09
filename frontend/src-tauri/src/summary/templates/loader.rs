use super::defaults;
use super::types::Template;
use std::collections::BTreeSet;
use std::io::Write;
use std::path::{Path, PathBuf};
use log::{debug, info, warn};
use once_cell::sync::Lazy;
use std::sync::{OnceLock, RwLock};

// Global storage for the bundled templates directory path
static BUNDLED_TEMPLATES_DIR: Lazy<RwLock<Option<PathBuf>>> = Lazy::new(|| RwLock::new(None));
static MANAGED_TEMPLATES_DIR: OnceLock<PathBuf> = OnceLock::new();

pub(crate) const MAX_TEMPLATE_BYTES: usize = 128 * 1024;

pub(crate) fn set_managed_templates_dir(path: PathBuf) {
    let _ = MANAGED_TEMPLATES_DIR.set(path);
}

/// Set the bundled templates directory path (called once at app startup)
pub fn set_bundled_templates_dir(path: PathBuf) {
    info!("Bundled templates directory set to: {:?}", path);
    if let Ok(mut dir) = BUNDLED_TEMPLATES_DIR.write() {
        *dir = Some(path);
    }
}

/// Get the user's custom templates directory path
///
/// Returns the platform-specific application data directory for custom templates:
/// - macOS: ~/Library/Application Support/Meetily/templates/
/// - Windows: %APPDATA%\Meetily\templates\
/// - Linux: ~/.config/Meetily/templates/
fn get_custom_templates_dir() -> Option<PathBuf> {
    let mut path = dirs::data_dir()?;
    path.push("Meetily");
    path.push("templates");
    Some(path)
}

fn valid_template_id(id: &str) -> bool {
    !id.is_empty()
        && id != "."
        && id != ".."
        && !id.chars().any(|ch| ch.is_control() || "/\\:".contains(ch))
}

fn managed_template_id(id: &str) -> bool {
    id.strip_prefix("custom_").is_some_and(|suffix| {
        suffix.len() == 32 && suffix.bytes().all(|byte| byte.is_ascii_hexdigit())
    })
}

pub(crate) fn is_managed_template(id: &str) -> bool {
    managed_template_id(id)
        && MANAGED_TEMPLATES_DIR
            .get()
            .is_some_and(|dir| dir.join(format!("{id}.json")).is_file())
}

pub(crate) fn template_json(template: &Template) -> Result<Vec<u8>, String> {
    template.validate()?;
    let mut json = serde_json::to_vec_pretty(template).map_err(|e| e.to_string())?;
    json.push(b'\n');
    if json.len() > MAX_TEMPLATE_BYTES {
        return Err("Templates must be smaller than 128 KiB.".into());
    }
    Ok(json)
}

pub(crate) fn save_managed_template(
    id: Option<&str>,
    template: &Template,
) -> Result<String, String> {
    let directory = MANAGED_TEMPLATES_DIR
        .get()
        .ok_or("The app's template storage is unavailable.")?;
    save_managed_template_in(directory, id, template)
}

fn save_managed_template_in(
    directory: &Path,
    id: Option<&str>,
    template: &Template,
) -> Result<String, String> {
    let json = template_json(template)?;
    let updating = id.is_some();
    let id = match id {
        Some(id) if managed_template_id(id) && directory.join(format!("{id}.json")).is_file() => {
            id.to_owned()
        }
        Some(_) => return Err("Open a custom template to edit it, or save a new copy.".into()),
        None => format!("custom_{}", uuid::Uuid::new_v4().simple()),
    };

    let write_error = |_| "Could not save the template to the app's storage.".to_string();
    std::fs::create_dir_all(directory).map_err(write_error)?;
    let mut file = tempfile::NamedTempFile::new_in(directory).map_err(write_error)?;
    file.write_all(&json).map_err(write_error)?;
    let path = directory.join(format!("{id}.json"));
    let result = if updating { file.persist(path) } else { file.persist_noclobber(path) };
    result.map_err(|error| write_error(error.error))?;
    Ok(id)
}

/// Load a template from the bundled resources directory
///
/// # Arguments
/// * `template_id` - Template identifier (without .json extension)
///
/// # Returns
/// The template JSON content if found, None otherwise
fn load_bundled_template(template_id: &str) -> Option<String> {
    let bundled_dir = BUNDLED_TEMPLATES_DIR.read().ok()?.clone()?;
    let template_path = bundled_dir.join(format!("{}.json", template_id));

    debug!("Checking for bundled template at: {:?}", template_path);

    match std::fs::read_to_string(&template_path) {
        Ok(content) => {
            info!("Loaded bundled template '{}' from {:?}", template_id, template_path);
            Some(content)
        }
        Err(e) => {
            debug!("No bundled template '{}' found: {}", template_id, e);
            None
        }
    }
}

/// Load a template from the user's custom templates directory
///
/// # Arguments
/// * `template_id` - Template identifier (without .json extension)
///
/// # Returns
/// The template JSON content if found, None otherwise
fn load_custom_template(template_id: &str) -> Option<String> {
    let custom_dir = get_custom_templates_dir()?;
    let template_path = custom_dir.join(format!("{}.json", template_id));

    debug!("Checking for custom template at: {:?}", template_path);

    match std::fs::read_to_string(&template_path) {
        Ok(content) => {
            info!("Loaded custom template '{}' from {:?}", template_id, template_path);
            Some(content)
        }
        Err(e) => {
            debug!("No custom template '{}' found: {}", template_id, e);
            None
        }
    }
}

/// Load and parse a template by identifier
///
/// This function implements a fallback strategy:
/// 1. Check user's custom templates directory
/// 2. Check bundled resources directory (app templates)
/// 3. Fall back to built-in embedded templates
/// 4. Return error if not found in any location
///
/// # Arguments
/// * `template_id` - Template identifier (e.g., "daily_standup", "standard_meeting")
///
/// # Returns
/// Parsed and validated Template struct
pub fn get_template(template_id: &str) -> Result<Template, String> {
    if !valid_template_id(template_id) {
        return Err("Invalid template identifier.".into());
    }
    info!("Loading template: {}", template_id);

    // Studio-managed templates take priority over the legacy user directory.
    let managed = MANAGED_TEMPLATES_DIR.get().and_then(|dir| {
        std::fs::read_to_string(dir.join(format!("{template_id}.json"))).ok()
    });
    let json_content = if let Some(managed_content) = managed {
        managed_content
    } else if let Some(custom_content) = load_custom_template(template_id) {
        debug!("Using custom template for '{}'", template_id);
        custom_content
    } else if let Some(bundled_content) = load_bundled_template(template_id) {
        debug!("Using bundled template for '{}'", template_id);
        bundled_content
    } else if let Some(builtin_content) = defaults::get_builtin_template(template_id) {
        debug!("Using built-in template for '{}'", template_id);
        builtin_content.to_string()
    } else {
        return Err(format!(
            "Template '{}' not found. Available templates: {}",
            template_id,
            list_template_ids().join(", ")
        ));
    };

    // Parse and validate
    validate_and_parse_template(&json_content)
}

/// Validate and parse template JSON
///
/// # Arguments
/// * `json_content` - Raw JSON string
///
/// # Returns
/// Parsed and validated Template struct
pub fn validate_and_parse_template(json_content: &str) -> Result<Template, String> {
    let template: Template = serde_json::from_str(json_content)
        .map_err(|e| format!("Failed to parse template JSON: {}", e))?;

    template.validate()?;

    Ok(template)
}

/// List all available template identifiers
///
/// Returns a combined list of:
/// - Built-in template IDs
/// - Bundled template IDs (from app resources)
/// - Custom template IDs (from user's data directory)
pub fn list_template_ids() -> Vec<String> {
    let mut ids: BTreeSet<String> = defaults::list_builtin_template_ids()
        .into_iter()
        .map(|s| s.to_string())
        .collect();

    let bundled = BUNDLED_TEMPLATES_DIR.read().ok().and_then(|dir| dir.clone());
    let legacy = get_custom_templates_dir();
    for directory in [bundled.as_ref(), legacy.as_ref(), MANAGED_TEMPLATES_DIR.get()].into_iter().flatten() {
        match std::fs::read_dir(directory) {
            Ok(entries) => {
                for entry in entries.flatten() {
                    let filename = entry.file_name();
                    if let Some(id) = filename.to_str().and_then(|name| name.strip_suffix(".json")) {
                        if valid_template_id(id) {
                            ids.insert(id.to_owned());
                        }
                    }
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => warn!("Failed to list templates: {error}"),
        }
    }

    ids.into_iter().collect()
}

/// List all available templates with their metadata
///
/// Returns a list of (id, name, description) tuples
pub fn list_templates() -> Vec<(String, String, String)> {
    let mut templates = Vec::new();

    for id in list_template_ids() {
        match get_template(&id) {
            Ok(template) => {
                templates.push((id, template.name, template.description));
            }
            Err(e) => {
                warn!("Failed to load template '{}': {}", id, e);
            }
        }
    }

    templates
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_get_builtin_template() {
        let template = get_template("daily_standup");
        assert!(template.is_ok());

        let template = template.unwrap();
        assert_eq!(template.name, "Daily Standup");
        assert!(!template.sections.is_empty());
    }

    #[test]
    fn test_get_nonexistent_template() {
        let result = get_template("nonexistent_template");
        assert!(result.is_err());
    }

    #[test]
    fn test_list_template_ids() {
        let ids = list_template_ids();
        assert!(ids.contains(&"daily_standup".to_string()));
        assert!(ids.contains(&"standard_meeting".to_string()));
    }

    #[test]
    fn test_validate_invalid_json() {
        let result = validate_and_parse_template("invalid json");
        assert!(result.is_err());
    }

    #[test]
    fn studio_saves_and_updates_only_managed_templates() {
        let directory = tempfile::tempdir().unwrap();
        let mut template = get_template("standard_meeting").unwrap();
        let id = save_managed_template_in(directory.path(), None, &template).unwrap();
        assert!(managed_template_id(&id));
        let path = directory.path().join(format!("{id}.json"));
        assert!(path.is_file());
        template.name = "Planning notes".into();
        assert_eq!(
            save_managed_template_in(directory.path(), Some(&id), &template).unwrap(),
            id
        );
        let saved = validate_and_parse_template(&std::fs::read_to_string(path).unwrap()).unwrap();
        assert_eq!(saved.name, "Planning notes");
        assert!(save_managed_template_in(directory.path(), Some("standard_meeting"), &template).is_err());
        assert!(save_managed_template_in(directory.path(), Some("../other"), &template).is_err());
        assert!(get_template("../other").is_err());
    }
}
