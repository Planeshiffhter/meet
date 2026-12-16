/// Embedded default templates using compile-time inclusion
///
/// These templates are bundled into the binary and serve as fallbacks
/// when custom templates are not available.

/// Daily standup template for engineering/product teams
pub const DAILY_STANDUP: &str = include_str!("../../../templates/daily_standup.json");

/// Standard meeting notes template
pub const STANDARD_MEETING: &str = include_str!("../../../templates/standard_meeting.json");

/// Registry of all built-in templates
///
/// Maps template identifiers to their embedded JSON content
pub fn get_builtin_templates() -> Vec<(&'static str, &'static str)> {
    vec![
        ("daily_standup", DAILY_STANDUP),
        ("standard_meeting", STANDARD_MEETING),
        (
            "engineering_incident",
            include_str!("../../../templates/engineering_incident.json"),
        ),
        (
            "engineering_design",
            include_str!("../../../templates/engineering_design.json"),
        ),
        (
            "success_onboarding",
            include_str!("../../../templates/success_onboarding.json"),
        ),
        (
            "success_review",
            include_str!("../../../templates/success_review.json"),
        ),
        (
            "education_lesson",
            include_str!("../../../templates/education_lesson.json"),
        ),
        (
            "education_advising",
            include_str!("../../../templates/education_advising.json"),
        ),
    ]
}

pub fn get_builtin_template(id: &str) -> Option<&'static str> {
    get_builtin_templates()
        .into_iter()
        .find_map(|(key, json)| (id == key).then_some(json))
}

pub fn list_builtin_template_ids() -> Vec<&'static str> {
    get_builtin_templates()
        .into_iter()
        .map(|(id, _)| id)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_builtin_templates_valid_json() {
        for (id, content) in get_builtin_templates() {
            let result = serde_json::from_str::<serde_json::Value>(content);
            assert!(
                result.is_ok(),
                "Built-in template '{}' contains invalid JSON: {:?}",
                id,
                result.err()
            );
        }
    }

    #[test]
    fn packs_are_available_without_a_resource_directory() {
        for prefix in ["engineering_", "success_", "education_"] {
            let ids: Vec<_> = list_builtin_template_ids()
                .into_iter()
                .filter(|id| id.starts_with(prefix))
                .collect();
            assert_eq!(ids.len(), 2);
            for id in ids {
                let template: super::super::types::Template =
                    serde_json::from_str(get_builtin_template(id).unwrap()).unwrap();
                template.validate().unwrap();
                assert!(template
                    .to_section_instructions()
                    .contains(&template.sections[0].title));
            }
        }
    }

    #[test]
    fn test_get_builtin_template() {
        assert!(get_builtin_template("daily_standup").is_some());
        assert!(get_builtin_template("standard_meeting").is_some());
        assert!(get_builtin_template("nonexistent").is_none());
    }
}
