//! The UI's icons: simple line drawings on a 24x24 grid, made for this
//! frontend. Each is one SVG path, stroked in the current text colour.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    Home,
    Menu,
    Back,
    Bell,
    Play,
    Pause,
    Stop,
    ExpandMore,
    ExpandLess,
    Refresh,
    Robot,
    Fan,
    Water,
    Mode,
    Attachment,
    Statistics,
    Consumables,
    ManualControl,
    Camera,
    Map,
    Connectivity,
    Settings,
    Valetudo,
    Timer,
    Log,
    Updater,
    Info,
    Ai,
    Help,
    DarkMode,
    Code,
    Docs,
    Link,
    Heart,
    Close,
    Plus,
    Trash,
    Wind,
    Layers,
    Zone,
    Pin,
    Fit,
    Dock,
    Repeat,
    // Shared components and settings pages.
    Edit,
    ChevronRight,
    Announcement,
    Lock,
    Key,
    Broadcast,
    Clock,
    Volume,
    Bed,
    Star,
    Save,
    Check,
    Eye,
    EyeOff,
    Person,
    Server,
    Tag,
    Signal,
    Warning,
    Restore,
    Carpet,
    Collision,
    Pet,
    Light,
    Tune,
    Sync,
    Search,
    // Robot pages, provisioning and home page leftovers.
    ArrowUp,
    ArrowDown,
    RotateLeft,
    RotateRight,
    History,
    Question,
    // Valetudo pages (timers, log, updater, assistant).
    Hourglass,
    Pending,
    Restart,
    Blocked,
    CheckCircle,
    Filter,
    Send,
    Minus,
    // Map pages (management, editors).
    Cut,
    Join,
    Wall,
    Download,
    Upload,
    Crop,
    LayersClear,
    Video,
    Note,
}

impl Icon {
    /// The SVG path data.
    pub fn path(self) -> &'static str {
        match self {
            Icon::Home => "M3 11l9-8 9 8M5 10v10h14V10M10 20v-6h4v6",
            Icon::Menu => "M4 6h16M4 12h16M4 18h16",
            Icon::Back => "M15 5l-7 7 7 7",
            Icon::Bell => "M6 17v-6a6 6 0 0 1 12 0v6l2 2H4zM10 21h4",
            Icon::Play => "M7 4l13 8-13 8z",
            Icon::Pause => "M8 5v14M16 5v14",
            Icon::Stop => "M6 6h12v12H6z",
            Icon::ExpandMore => "M6 9l6 6 6-6",
            Icon::ExpandLess => "M6 15l6-6 6 6",
            Icon::Refresh => "M20 12a8 8 0 1 1-2.3-5.7M20 4v5h-5",
            Icon::Robot => {
                "M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18zM3.5 10h17M12 12.5a1.5 1.5 0 1 0 0 3 1.5 1.5 0 0 0 0-3z"
            }
            Icon::Fan => {
                "M12 12c0-5 2-8 5-8 2 0 3 2 2 4s-4 3-7 4zM12 12c5 0 8 2 8 5 0 2-2 3-4 2s-3-4-4-7zM12 12c0 5-2 8-5 8-2 0-3-2-2-4s4-3 7-4zM12 12c-5 0-8-2-8-5 0-2 2-3 4-2s3 4 4 7z"
            }
            Icon::Water => "M12 3c4 5 6 8 6 11a6 6 0 0 1-12 0c0-3 2-6 6-11z",
            Icon::Mode => "M4 4h6v6H4zM14 4h6v6h-6zM4 14h6v6H4zM14 14h6v6h-6z",
            Icon::Attachment => "M9 3v5M15 3v5M6 8h12v4a6 6 0 0 1-12 0zM12 18v3",
            Icon::Statistics => "M5 20V10M12 20V4M19 20v-7",
            Icon::Consumables => "M8 4h8v3H8zM6 5H5v16h14V5h-1M12 11v4l3 2",
            Icon::ManualControl => "M9 3h6v6h6v6h-6v6H9v-6H3V9h6z",
            Icon::Camera => {
                "M4 7h3l2-3h6l2 3h3v12H4zM12 10a3.5 3.5 0 1 0 0 7 3.5 3.5 0 0 0 0-7z"
            }
            Icon::Map => "M3 6l6-2 6 2 6-2v14l-6 2-6-2-6 2zM9 4v14M15 6v14",
            Icon::Connectivity => {
                "M2 9a15 15 0 0 1 20 0M5 13a10 10 0 0 1 14 0M8.5 16.5a5 5 0 0 1 7 0M12 20v.01"
            }
            Icon::Settings => "M4 6h10M18 6h2M4 12h2M10 12h10M4 18h10M18 18h2M16 4v4M8 10v4M16 16v4",
            Icon::Valetudo => "M4 5l8 15 8-15",
            Icon::Timer => "M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18zM12 7v5l3 3",
            Icon::Log => "M6 3h9l4 4v14H6zM9 10h7M9 14h7M9 18h4",
            Icon::Updater => "M12 3v12M7 10l5 5 5-5M4 20h16",
            Icon::Info => "M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18zM12 11v6M12 7.5v.01",
            Icon::Ai => "M12 3l2 6 6 2-6 2-2 6-2-6-6-2 6-2z",
            Icon::Help => {
                "M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18zM9.5 9.5a2.5 2.5 0 1 1 3.5 2.3c-.7.4-1 1-1 1.7M12 17v.01"
            }
            Icon::DarkMode => "M20 14A8 8 0 0 1 10 4a8 8 0 1 0 10 10z",
            Icon::Code => "M8 7l-5 5 5 5M16 7l5 5-5 5M14 4l-4 16",
            Icon::Docs => "M5 4h13v16H5zM9 4v16M12 8h3M12 12h3",
            Icon::Link => {
                "M10 14a4 4 0 0 0 5.7 0l3-3a4 4 0 0 0-5.7-5.7l-1 1M14 10a4 4 0 0 0-5.7 0l-3 3a4 4 0 0 0 5.7 5.7l1-1"
            }
            Icon::Heart => {
                "M12 20s-7-4.5-7-10a4 4 0 0 1 7-2.5A4 4 0 0 1 19 10c0 5.5-7 10-7 10z"
            }
            Icon::Close => "M6 6l12 12M18 6L6 18",
            Icon::Plus => "M12 5v14M5 12h14",
            Icon::Trash => "M5 7h14M9 7V4h6v3M7 7l1 13h8l1-13M10 11v6M14 11v6",
            Icon::Wind => "M3 9h11a3 3 0 1 0-3-3M3 14h15a3 3 0 1 1-3 3M3 19h7",
            Icon::Layers => "M12 3l9 5-9 5-9-5zM3 13l9 5 9-5",
            Icon::Zone => "M5 5h14v14H5z",
            Icon::Pin => {
                "M12 21s-6-6.5-6-11a6 6 0 0 1 12 0c0 4.500-6 11-6 11zM12 8a2 2 0 1 0 0 4 2 2 0 0 0 0-4z"
            }
            Icon::Fit => "M4 9V4h5M15 4h5v5M20 15v5h-5M9 20H4v-5",
            Icon::Dock => "M3 11l9-8 9 8M5 10v10h14V10M9 20v-3a3 3 0 0 1 6 0v3",
            Icon::Repeat => "M4 11V9a3 3 0 0 1 3-3h12l-3-3M20 13v2a3 3 0 0 1-3 3H5l3 3",
            Icon::Edit => "M4 20h4L19 9l-4-4L4 16zM13 7l4 4",
            Icon::ChevronRight => "M9 5l7 7-7 7",
            Icon::Announcement => "M4 4h16v13H9l-5 4zM12 7v5M12 14.500v.01",
            Icon::Lock => "M6 11h12v9H6zM8 11V8a4 4 0 0 1 8 0v3",
            Icon::Key => "M7 8a4 4 0 1 0 0 8 4 4 0 0 0 0-8zM11 12h10M18 12v3M15 12v2",
            Icon::Broadcast => {
                "M12 10a2 2 0 1 0 0 4 2 2 0 0 0 0-4zM8 8a6 6 0 0 0 0 8M16 8a6 6 0 0 1 0 8M5 5a10 10 0 0 0 0 14M19 5a10 10 0 0 1 0 14"
            }
            Icon::Clock => "M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18zM12 7v5h4",
            Icon::Volume => "M4 9v6h4l5 4V5L8 9zM16 9a4 4 0 0 1 0 6M18.500 6a8 8 0 0 1 0 12",
            Icon::Bed => "M3 18V6M3 14h18v4M21 14v-2a3 3 0 0 0-3-3h-7v5M7 9.500a1.500 1.500 0 1 0 0 3 1.500 1.500 0 0 0 0-3z",
            Icon::Star => "M12 3l2.700 5.700 6.300.800-4.600 4.300 1.200 6.200L12 17l-5.600 3 1.200-6.200L3 9.500l6.300-.800z",
            Icon::Save => "M5 4h11l3 3v13H5zM8 4v5h7V4M8 20v-6h8v6",
            Icon::Check => "M5 12l5 5 9-10",
            Icon::Eye => "M2 12s4-7 10-7 10 7 10 7-4 7-10 7S2 12 2 12zM12 9a3 3 0 1 0 0 6 3 3 0 0 0 0-6z",
            Icon::EyeOff => {
                "M4 4l16 16M9.500 5.400A9 9 0 0 1 12 5c6 0 10 7 10 7a17 17 0 0 1-3 3.700M6.300 6.800C3.600 8.700 2 12 2 12s4 7 10 7a9 9 0 0 0 4-.900M10 10a3 3 0 0 0 4 4"
            }
            Icon::Person => "M12 4a4 4 0 1 0 0 8 4 4 0 0 0 0-8zM4 21a8 8 0 0 1 16 0",
            Icon::Server => "M4 4h16v6H4zM4 14h16v6H4zM7 7h.01M7 17h.01",
            Icon::Tag => "M3 12V4h8l10 10-8 8zM7.500 8.500v.01",
            Icon::Signal => "M4 20v-3M9 20v-7M14 20V9M19 20V4",
            Icon::Warning => "M12 3l10 18H2zM12 10v5M12 17.500v.01",
            Icon::Restore => "M4 12a8 8 0 1 0 2.300-5.700M4 4v5h5M12 8v4l3 2",
            Icon::Carpet => "M5 6h14v12H5zM5 3v3M9 3v3M13 3v3M17 3v3M5 18v3M9 18v3M13 18v3M17 18v3",
            Icon::Collision => "M12 2v4M12 18v4M2 12h4M18 12h4M5 5l3 3M16 16l3 3M19 5l-3 3M8 16l-3 3",
            Icon::Pet => {
                "M12 12c-3 0-5 2.500-5 5 0 2 2 3 5 3s5-1 5-3c0-2.500-2-5-5-5zM6 8v2M10 4v3M14 4v3M18 8v2"
            }
            Icon::Light => "M9 18h6M10 21h4M12 3a6 6 0 0 0-4 10.500V16h8v-2.500A6 6 0 0 0 12 3z",
            Icon::Tune => "M4 7h9M17 7h3M4 17h3M11 17h9M15 5v4M9 15v4",
            Icon::Sync => "M4 12a8 8 0 0 1 14-5.300L20 9M20 4v5h-5M20 12a8 8 0 0 1-14 5.300L4 15M4 20v-5h5",
            Icon::Search => "M11 4a7 7 0 1 0 0 14 7 7 0 0 0 0-14zM16 16l5 5",
            Icon::ArrowUp => "M12 20V4M5 11l7-7 7 7",
            Icon::ArrowDown => "M12 4v16M5 13l7 7 7-7",
            Icon::RotateLeft => "M4 5v5h5M4.600 10A8 8 0 1 1 6 17.300",
            Icon::RotateRight => "M20 5v5h-5M19.400 10A8 8 0 1 0 18 17.300",
            Icon::History => "M4 5v5h5M4.600 10A8 8 0 1 1 4 12M12 8v4l3 2",
            Icon::Question => "M8 9a4 4 0 1 1 6 3.500c-1.300.800-2 1.500-2 3M12 19.500v.010",
            Icon::Hourglass => "M6 3h12M6 21h12M7 3v4l5 5 5-5V3M7 21v-4l5-5 5 5v4",
            Icon::Pending => "M9 4h6v3H9zM9 5H6v16h12V5h-3M12 11v4l2.500 1.500",
            Icon::Restart => "M8 5H4v4M4.500 9A8 8 0 1 1 4 13M12 8v5",
            Icon::Blocked => "M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18zM5.600 5.600l12.800 12.800",
            Icon::CheckCircle => "M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18zM7.500 12.500l3 3 6-7",
            Icon::Filter => "M4 5h16l-6 8v6l-4-2v-4z",
            Icon::Send => "M4 20l17-8L4 4v6l10 2-10 2z",
            Icon::Minus => "M5 12h14",
            Icon::Cut => "M6 4a3 3 0 1 0 0 6 3 3 0 0 0 0-6zM6 14a3 3 0 1 0 0 6 3 3 0 0 0 0-6zM8.500 8.500L20 18M8.500 15.500L20 6",
            Icon::Join => "M9 5a7 7 0 1 0 0 14 7 7 0 0 0 0-14zM15 5a7 7 0 1 0 0 14 7 7 0 0 0 0-14z",
            Icon::Wall => "M3 5h18v14H3zM3 12h18M9 5v7M15 12v7",
            Icon::Download => "M12 4v11M7 10l5 5 5-5M5 20h14",
            Icon::Upload => "M12 20V9M7 14l5-5 5 5M5 4h14",
            Icon::Crop => "M7 2v15h15M2 7h15v15",
            Icon::LayersClear => "M12 3l9 5-9 5-9-5zM3 13l9 5 3-1.700M17 15l5 5M22 15l-5 5",
            Icon::Video => "M3 6h13v12H3zM16 10l5-3v10l-5-3",
            Icon::Note => "M4 6h10M4 11h10M4 16h6M14 20l1-4 5-5 3 3-5 5z",
        }
    }
}

// --- preset level icons (home page) ---------------------------------------

/// Which preset a level icon is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PresetKind {
    FanSpeed,
    WaterGrade,
    OperationMode,
}

/// The drawing for one preset level, on the same 24x24 grid as [`Icon`]:
/// `strong` is stroked, `faint` is stroked at low opacity (the part of a
/// scale that is not reached) and `fill` is filled.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PresetIcon {
    pub strong: &'static str,
    pub faint: &'static str,
    pub fill: &'static str,
}

const fn preset_icon_parts(
    strong: &'static str,
    faint: &'static str,
    fill: &'static str,
) -> PresetIcon {
    PresetIcon {
        strong,
        faint,
        fill,
    }
}

const SLASH: &str = "M4 4l16 16";
const DROP: &str = "M12 3c4 5 6 8 6 11a6 6 0 0 1-12 0c0-3 2-6 6-11z";

/// The icon the preset slider shows for a level, where one was drawn; other
/// levels (e.g. "custom") are labelled with their name.
///
/// Fan speeds are five rising bars, water grades a drop filled to the level,
/// operation modes combine wind (vacuum) and drop (mop).
pub fn preset_icon(kind: PresetKind, preset: &str) -> Option<PresetIcon> {
    let icon = match kind {
        PresetKind::FanSpeed => match preset {
            "off" => preset_icon_parts(SLASH, "M4 20v-4M8 20v-7M12 20V10M16 20V7M20 20V4", ""),
            "min" => preset_icon_parts("M4 20v-4", "M8 20v-7M12 20V10M16 20V7M20 20V4", ""),
            "low" => preset_icon_parts("M4 20v-4M8 20v-7", "M12 20V10M16 20V7M20 20V4", ""),
            "medium" => preset_icon_parts("M4 20v-4M8 20v-7M12 20V10", "M16 20V7M20 20V4", ""),
            "high" => preset_icon_parts("M4 20v-4M8 20v-7M12 20V10M16 20V7", "M20 20V4", ""),
            "max" => preset_icon_parts("M4 20v-4M8 20v-7M12 20V10M16 20V7M20 20V4", "", ""),
            "turbo" => preset_icon_parts(
                "M4 20v-4M8 20v-7M12 20V10M16 20V7M20 20V4M3 7h5M5.500 4.500v5",
                "",
                "",
            ),
            _ => return None,
        },
        PresetKind::WaterGrade => match preset {
            "off" => preset_icon_parts(SLASH, DROP, ""),
            "min" => preset_icon_parts(DROP, "", "M7.100 17.500a6 6 0 0 0 9.800 0z"),
            "low" => preset_icon_parts(DROP, "", "M6.200 15.500a6 6 0 0 0 11.600 0z"),
            "medium" => preset_icon_parts(DROP, "", "M6.100 12.500h11.800l.100 1.500a6 6 0 0 1-12 0z"),
            "high" => preset_icon_parts(
                DROP,
                "",
                "M7.500 9.400h9c1 1.700 1.500 3.100 1.500 4.600a6 6 0 0 1-12 0c0-1.500.500-2.900 1.500-4.600z",
            ),
            "max" => preset_icon_parts(DROP, "", DROP),
            _ => return None,
        },
        PresetKind::OperationMode => match preset {
            "vacuum" => preset_icon_parts(Icon::Wind.path(), "", ""),
            "mop" => preset_icon_parts(DROP, "", ""),
            "vacuum_and_mop" => preset_icon_parts(
                "M1 9h5a2 2 0 1 0-2-2M1 13h7a2 2 0 1 1-2 2M12.500 10v4M10.500 12h4\
                 M19 7c2 2.600 3.200 4.300 3.200 6a3.200 3.200 0 0 1-6.400 0c0-1.700 1.200-3.400 3.200-6z",
                "",
                "",
            ),
            "vacuum_then_mop" => preset_icon_parts(
                "M1 9h5a2 2 0 1 0-2-2M1 13h7a2 2 0 1 1-2 2M11.500 9.500l2 2.500-2 2.500\
                 M19 7c2 2.600 3.200 4.300 3.200 6a3.200 3.200 0 0 1-6.400 0c0-1.700 1.200-3.400 3.200-6z",
                "",
                "",
            ),
            _ => return None,
        },
    };
    Some(icon)
}

#[cfg(test)]
mod preset_icon_tests {
    use super::{preset_icon, PresetKind};

    fn is_path_data(d: &str) -> bool {
        d.is_empty()
            || (d.starts_with('M')
                && d.chars()
                    .all(|c| c.is_ascii_digit() || " .-MmLlHhVvAaCcSsZz".contains(c)))
    }

    #[test]
    fn every_level_of_the_original_has_an_icon() {
        let levels: [(PresetKind, &[&str]); 3] = [
            (
                PresetKind::FanSpeed,
                &["off", "min", "low", "medium", "high", "max", "turbo"],
            ),
            (
                PresetKind::WaterGrade,
                &["off", "min", "low", "medium", "high", "max"],
            ),
            (
                PresetKind::OperationMode,
                &["vacuum", "mop", "vacuum_and_mop", "vacuum_then_mop"],
            ),
        ];
        for (kind, presets) in levels {
            let mut seen = Vec::new();
            for preset in presets {
                let icon = preset_icon(kind, preset).expect(preset);
                assert!(!icon.strong.is_empty(), "{preset}");
                for d in [icon.strong, icon.faint, icon.fill] {
                    assert!(is_path_data(d), "{kind:?} {preset}: {d}");
                }
                assert!(
                    !seen.contains(&icon),
                    "{kind:?} {preset} looks like another level"
                );
                seen.push(icon);
            }
        }
    }

    #[test]
    fn other_levels_are_labelled_with_text() {
        assert_eq!(preset_icon(PresetKind::FanSpeed, "custom"), None);
        assert_eq!(preset_icon(PresetKind::WaterGrade, "turbo"), None);
        assert_eq!(preset_icon(PresetKind::OperationMode, "max"), None);
    }
}

#[cfg(test)]
mod tests {
    use super::Icon;

    #[test]
    fn paths_are_plain_path_data() {
        for icon in [Icon::Home, Icon::Fan, Icon::Pin, Icon::Repeat, Icon::Help] {
            let d = icon.path();
            assert!(d.starts_with('M'));
            assert!(d
                .chars()
                .all(|c| c.is_ascii_digit() || " .-MmLlHhVvAaCcSsZz".contains(c)));
        }
    }
}
