//! What the updater page shows for a state (the decisions in
//! `valetudo/Updater.tsx`).

use crate::api::types::{updater_state, UpdaterCommand, UpdaterState};
use crate::icons::Icon;

/// The content of the page for an updater state.
#[derive(Clone, Debug, PartialEq)]
pub enum UpdaterView {
    /// Busy with anything but a download, whatever the state.
    Busy,
    Error {
        message: String,
    },
    Downloading {
        version: String,
        /// Percent; `None` shows an indeterminate bar.
        progress: Option<f64>,
    },
    ApprovalPending {
        version: String,
        changelog: String,
    },
    Idle {
        current_version: String,
    },
    ApplyPending {
        version: String,
    },
    Disabled,
    NoUpdateRequired {
        current_version: String,
        changelog: Option<String>,
    },
    /// A state class this frontend does not know.
    Unknown,
}

pub fn view(state: &UpdaterState) -> UpdaterView {
    let text = |value: &Option<String>| value.clone().unwrap_or_default();
    if state.busy && state.class != updater_state::DOWNLOADING {
        return UpdaterView::Busy;
    }
    match state.class.as_str() {
        updater_state::ERROR => UpdaterView::Error {
            message: text(&state.message),
        },
        updater_state::DOWNLOADING => UpdaterView::Downloading {
            version: text(&state.version),
            progress: state
                .progress()
                .filter(|p| p.is_finite())
                .map(|p| p.clamp(0.0, 100.0)),
        },
        updater_state::APPROVAL_PENDING => UpdaterView::ApprovalPending {
            version: text(&state.version),
            changelog: text(&state.changelog),
        },
        updater_state::IDLE => UpdaterView::Idle {
            current_version: text(&state.current_version),
        },
        updater_state::APPLY_PENDING => UpdaterView::ApplyPending {
            version: text(&state.version),
        },
        updater_state::DISABLED => UpdaterView::Disabled,
        updater_state::NO_UPDATE_REQUIRED => UpdaterView::NoUpdateRequired {
            current_version: text(&state.current_version),
            changelog: state.changelog.clone().filter(|c| !c.is_empty()),
        },
        _ => UpdaterView::Unknown,
    }
}

pub fn icon(view: &UpdaterView) -> Icon {
    match view {
        UpdaterView::Busy => Icon::Hourglass,
        UpdaterView::Error { .. } => Icon::Warning,
        UpdaterView::Downloading { .. } => Icon::Updater,
        UpdaterView::ApprovalPending { .. } => Icon::Pending,
        UpdaterView::Idle { .. } | UpdaterView::Unknown => Icon::Info,
        UpdaterView::ApplyPending { .. } => Icon::Restart,
        UpdaterView::Disabled => Icon::Blocked,
        UpdaterView::NoUpdateRequired { .. } => Icon::CheckCircle,
    }
}

/// The button below the state, which depends on the state class alone (a
/// busy updater disables it).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UpdaterControl {
    pub command: UpdaterCommand,
    pub label: &'static str,
    /// Title and text of the confirmation; `None` runs the command directly.
    pub confirmation: Option<(&'static str, &'static [&'static str])>,
}

pub fn control(state: &UpdaterState) -> Option<UpdaterControl> {
    match state.class.as_str() {
        updater_state::IDLE | updater_state::ERROR | updater_state::NO_UPDATE_REQUIRED => {
            Some(UpdaterControl {
                command: UpdaterCommand::Check,
                label: "Check for Updates",
                confirmation: None,
            })
        }
        updater_state::APPROVAL_PENDING => Some(UpdaterControl {
            command: UpdaterCommand::Download,
            label: "Download Update",
            confirmation: Some((
                "Download Update?",
                &[
                    "Do you want to download the displayed Valetudo update?",
                    "Please make sure to fully read the provided changelog as it may contain breaking changes as well as other relevant information.",
                ],
            )),
        }),
        updater_state::APPLY_PENDING => Some(UpdaterControl {
            command: UpdaterCommand::Apply,
            label: "Apply Update",
            confirmation: Some((
                "Apply Update?",
                &["Do you want to apply the downloaded update? The robot may reboot during this procedure."],
            )),
        }),
        _ => None,
    }
}

/// The reminder to read the changelog, shown before applying.
pub fn shows_apply_warning(state: &UpdaterState) -> bool {
    state.class == updater_state::APPLY_PENDING && !state.busy
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state(json: &str) -> UpdaterState {
        serde_json::from_str(json).unwrap()
    }

    const TS: &str = r#""timestamp":"2024-01-31T09:05:00.123Z","metaData":{}"#;

    #[test]
    fn views_per_state() {
        let idle = state(&format!(
            r#"{{"__class":"ValetudoUpdaterIdleState",{TS},"busy":false,"currentVersion":"2024.01.0"}}"#
        ));
        assert_eq!(
            view(&idle),
            UpdaterView::Idle {
                current_version: "2024.01.0".to_owned()
            }
        );
        assert_eq!(control(&idle).unwrap().command, UpdaterCommand::Check);
        assert!(control(&idle).unwrap().confirmation.is_none());
        assert!(!shows_apply_warning(&idle));

        let error = state(&format!(
            r#"{{"__class":"ValetudoUpdaterErrorState",{TS},"busy":false,"type":"download_failed","message":"<b>nope</b>"}}"#
        ));
        assert_eq!(
            view(&error),
            UpdaterView::Error {
                message: "<b>nope</b>".to_owned()
            }
        );
        assert_eq!(icon(&view(&error)), Icon::Warning);
        assert_eq!(control(&error).unwrap().label, "Check for Updates");

        let approval = state(&format!(
            r##"{{"__class":"ValetudoUpdaterApprovalPendingState",{TS},"busy":false,"version":"2024.02.0","releaseTimestamp":"2024-02-01T00:00:00.000Z","changelog":"# Changes","downloadUrl":"https://x","expectedHash":"abc","downloadPath":"/tmp/x"}}"##
        ));
        assert_eq!(
            view(&approval),
            UpdaterView::ApprovalPending {
                version: "2024.02.0".to_owned(),
                changelog: "# Changes".to_owned()
            }
        );
        let c = control(&approval).unwrap();
        assert_eq!(c.command, UpdaterCommand::Download);
        assert_eq!(c.confirmation.unwrap().0, "Download Update?");

        let apply = state(&format!(
            r#"{{"__class":"ValetudoUpdaterApplyPendingState",{TS},"busy":false,"version":"2024.02.0","releaseTimestamp":"x","downloadPath":"/tmp/x"}}"#
        ));
        assert_eq!(
            view(&apply),
            UpdaterView::ApplyPending {
                version: "2024.02.0".to_owned()
            }
        );
        assert_eq!(control(&apply).unwrap().command, UpdaterCommand::Apply);
        assert!(shows_apply_warning(&apply));

        let disabled = state(&format!(
            r#"{{"__class":"ValetudoUpdaterDisabledState",{TS},"busy":false}}"#
        ));
        assert_eq!(view(&disabled), UpdaterView::Disabled);
        assert_eq!(control(&disabled), None);

        let latest = state(&format!(
            r#"{{"__class":"ValetudoUpdaterNoUpdateRequiredState",{TS},"busy":false,"currentVersion":"2024.02.0","changelog":""}}"#
        ));
        assert_eq!(
            view(&latest),
            UpdaterView::NoUpdateRequired {
                current_version: "2024.02.0".to_owned(),
                changelog: None
            }
        );
        assert_eq!(control(&latest).unwrap().command, UpdaterCommand::Check);

        let unknown = state(&format!(r#"{{"__class":"SomethingNew",{TS}}}"#));
        assert_eq!(view(&unknown), UpdaterView::Unknown);
        assert_eq!(control(&unknown), None);
    }

    #[test]
    fn busy_hides_the_state_except_while_downloading() {
        let busy_idle = state(&format!(
            r#"{{"__class":"ValetudoUpdaterIdleState",{TS},"busy":true,"currentVersion":"1"}}"#
        ));
        assert_eq!(view(&busy_idle), UpdaterView::Busy);
        assert_eq!(icon(&view(&busy_idle)), Icon::Hourglass);
        // The button stays, the page disables it.
        assert!(control(&busy_idle).is_some());

        let busy_apply = state(&format!(
            r#"{{"__class":"ValetudoUpdaterApplyPendingState",{TS},"busy":true,"version":"2"}}"#
        ));
        assert_eq!(view(&busy_apply), UpdaterView::Busy);
        assert!(!shows_apply_warning(&busy_apply));

        let downloading = state(
            r#"{"__class":"ValetudoUpdaterDownloadingState","timestamp":"x","metaData":{"progress":42.5},"busy":true,"version":"2024.02.0"}"#,
        );
        assert_eq!(
            view(&downloading),
            UpdaterView::Downloading {
                version: "2024.02.0".to_owned(),
                progress: Some(42.5)
            }
        );
        assert_eq!(control(&downloading), None);
        let no_progress = state(&format!(
            r#"{{"__class":"ValetudoUpdaterDownloadingState",{TS},"busy":true,"version":"2"}}"#
        ));
        assert_eq!(
            view(&no_progress),
            UpdaterView::Downloading {
                version: "2".to_owned(),
                progress: None
            }
        );
        let too_much = state(
            r#"{"__class":"ValetudoUpdaterDownloadingState","timestamp":"x","metaData":{"progress":250},"busy":true,"version":"2"}"#,
        );
        assert!(matches!(
            view(&too_much),
            UpdaterView::Downloading {
                progress: Some(p),
                ..
            } if p == 100.0
        ));
    }
}
