//! What the events list shows for each kind of event
//! (the original's `ValetudoEventControls.tsx`).

use super::format::consumable_name;
use crate::api::types::{event_class, event_interaction, ValetudoEvent};
use crate::i18n::tr;

/// How an event is presented: its text, whether it is an error, and the
/// buttons it offers as (label, interaction, css class).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Presentation {
    pub text: String,
    pub is_error: bool,
    pub buttons: Vec<(&'static str, &'static str, &'static str)>,
}

pub fn present(event: &ValetudoEvent) -> Presentation {
    let dismiss = |class| vec![("Dismiss", event_interaction::OK, class)];
    let plain = |text: &str, class| Presentation {
        text: text.to_owned(),
        is_error: false,
        buttons: dismiss(class),
    };
    match event.class.as_str() {
        event_class::CONSUMABLE_DEPLETED => match (&event.type_, &event.sub_type) {
            (Some(type_), Some(sub_type)) => Presentation {
                text: format!(
                    "The consumable {} is depleted",
                    consumable_name(type_, Some(sub_type))
                ),
                is_error: false,
                buttons: vec![("Reset", event_interaction::RESET, "warning")],
            },
            _ => Presentation {
                text: tr("Consumable without type/subType depleted"),
                is_error: true,
                buttons: vec![],
            },
        },
        event_class::ERROR_STATE => Presentation {
            text: format!(
                "An error occurred: {}",
                event.message.as_deref().unwrap_or("Unknown error")
            ),
            is_error: true,
            buttons: dismiss("danger"),
        },
        event_class::PENDING_MAP_CHANGE => Presentation {
            text: tr("A map change is pending. Do you want to accept the new map?"),
            is_error: false,
            buttons: vec![
                ("Yes", event_interaction::YES, "success"),
                ("No", event_interaction::NO, "danger"),
            ],
        },
        event_class::DUST_BIN_FULL => plain(&tr("The dust bin is full. Please empty it."), "info"),
        event_class::MOP_ATTACHMENT_REMINDER => {
            plain(&tr("The mop is still attached to the robot."), "info")
        }
        event_class::MISSING_RESOURCE => {
            plain(event.message.as_deref().unwrap_or_default(), "warning")
        }
        event_class::VALETUDO_UPDATED => plain(
            &format!(
                "Valenada was successfully updated from '{}' to '{}'.",
                event.previous_version.as_deref().unwrap_or("unknown"),
                event.new_version.as_deref().unwrap_or("unknown")
            ),
            "info",
        ),
        event_class::VALETUDO_RUNTIME_ERROR => Presentation {
            text: format!(
                "Valenada ran into a problem and reincarnated itself. This should never happen.\n\n{}",
                match &event.description {
                    Some(description) if !description.is_empty() => description.clone(),
                    _ => format!("Reason: {}", event.reason.as_deref().unwrap_or("undefined")),
                }
            ),
            is_error: true,
            buttons: dismiss("danger"),
        },
        other => Presentation {
            text: format!("Unknown event type: {other}"),
            is_error: true,
            buttons: vec![],
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn event(class: &str) -> ValetudoEvent {
        serde_json::from_value(serde_json::json!({
            "__class": class,
            "metaData": {},
            "id": "abc",
            "timestamp": "2024-01-01T00:00:00.000Z",
            "processed": false
        }))
        .unwrap()
    }

    #[test]
    fn consumables_offer_a_reset() {
        let mut e = event(event_class::CONSUMABLE_DEPLETED);
        assert!(present(&e).is_error && present(&e).buttons.is_empty());
        e.type_ = Some("brush".into());
        e.sub_type = Some("main".into());
        let p = present(&e);
        assert_eq!(p.text, "The consumable Main Brush is depleted");
        assert_eq!(p.buttons, vec![("Reset", "reset", "warning")]);
    }

    #[test]
    fn errors_and_map_changes() {
        let mut e = event(event_class::ERROR_STATE);
        assert_eq!(present(&e).text, "An error occurred: Unknown error");
        e.message = Some("Wheel stuck".into());
        let p = present(&e);
        assert_eq!(p.text, "An error occurred: Wheel stuck");
        assert!(p.is_error);
        assert_eq!(p.buttons, vec![("Dismiss", "ok", "danger")]);

        let p = present(&event(event_class::PENDING_MAP_CHANGE));
        assert_eq!(
            p.buttons.iter().map(|b| (b.0, b.1)).collect::<Vec<_>>(),
            [("Yes", "yes"), ("No", "no")]
        );
    }

    #[test]
    fn remaining_kinds() {
        assert_eq!(
            present(&event(event_class::DUST_BIN_FULL)).text,
            "The dust bin is full. Please empty it."
        );
        let mut e = event(event_class::VALETUDO_UPDATED);
        e.new_version = Some("2026.10.0".into());
        assert_eq!(
            present(&e).text,
            "Valenada was successfully updated from 'unknown' to '2026.10.0'."
        );
        let mut e = event(event_class::VALETUDO_RUNTIME_ERROR);
        e.reason = Some("oom".into());
        assert!(present(&e).text.ends_with("Reason: oom"));
        e.description = Some("Out of memory".into());
        assert!(present(&e).text.ends_with("Out of memory"));
        let p = present(&event("SomethingNewValetudoEvent"));
        assert_eq!(p.text, "Unknown event type: SomethingNewValetudoEvent");
        assert!(p.buttons.is_empty());
    }
}
