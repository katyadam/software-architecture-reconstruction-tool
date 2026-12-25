//! Classes whose field defaults are settings of the service.

use models::Entity;

/// The base class of pydantic for settings.
const SETTINGS_BASE: &str = "BaseSettings";

/// `Settings` of `Settings`, `Optional[Settings]` and `Annotated[Settings, Depends(..)]`.
pub(crate) fn annotated_class(annotation: &str) -> Option<&str> {
    let annotation = annotation.trim();
    let class = match annotation.split_once('[') {
        Some((wrapper, inner)) => {
            let wrapper = wrapper.rsplit('.').next()?;
            let inner = inner.split([',', ']']).next()?;
            matches!(wrapper, "Annotated" | "Optional").then_some(inner.trim())?
        }
        None => annotation,
    };
    let is_name = class.chars().all(|c| c.is_alphanumeric() || c == '_');
    (is_name && !class.is_empty()).then_some(class)
}

pub(crate) fn holds_settings(class: &Entity) -> bool {
    let mut bases = class.superclasses.iter();
    bases.any(|base| is_settings_base(base))
}

pub(super) fn is_settings_base(base: &str) -> bool {
    base.rsplit('.').next() == Some(SETTINGS_BASE)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn class_of_an_annotation() {
        for (annotation, class) in [
            ("Settings", Some("Settings")),
            ("Annotated[Settings, Depends(get)]", Some("Settings")),
            ("typing.Optional[Settings]", Some("Settings")),
            ("list[Settings]", None),
            ("Settings | None", None),
            ("", None),
        ] {
            assert_eq!(annotated_class(annotation), class, "{annotation}");
        }
    }
}
