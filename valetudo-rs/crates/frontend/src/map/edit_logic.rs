//! The rules of the map editors that do not need a browser: which buttons
//! the segment editor shows, what a tap on a segment does, and texts
//! (`EditMap.tsx` and `actions/edit_map_actions/*` of the original).

use super::client_structures::{
    count_areas, count_lines, count_ramps, AreaKind, ClientStructure, Group, LineKind,
};
use super::colors::segment_id;
use super::structures::Point;
use crate::api::types::{ValetudoMapAnnotationType, ValetudoRestrictedZoneType};
use crate::icons::Icon;
use valetudo_types::map::{material, LayerType, MapLayer};
use valetudo_types::state::StatusValue;
use valetudo_types::Json;

/// The three editors that share the edit map page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditMode {
    Segments,
    VirtualRestrictions,
    Annotations,
}

impl EditMode {
    /// What the "robot must be docked" hint calls the thing being edited.
    pub fn subject(self) -> &'static str {
        match self {
            Self::Segments => "segments",
            Self::VirtualRestrictions => "virtual restrictions",
            Self::Annotations => "map annotations",
        }
    }

    /// The hint shown instead of the editing buttons.
    pub fn docked_hint(self) -> String {
        format!("Editing {} requires the robot to be docked", self.subject())
    }

    /// Which map entities stay visible as plain map structures while
    /// editing: only the charger and carpets.
    pub fn shows_entity(type_: &str) -> bool {
        use valetudo_types::map::entity_type;
        matches!(type_, entity_type::CHARGER_LOCATION | entity_type::CARPET)
    }

    /// The structures this editor loads from the map and saves.
    pub fn group(self) -> Group {
        match self {
            Self::Segments => Group::CuttingLine,
            Self::VirtualRestrictions => Group::VirtualRestrictions,
            Self::Annotations => Group::Annotations,
        }
    }

    /// The restrictions editor hides the segment labels.
    pub fn shows_segment_labels(self) -> bool {
        self != Self::VirtualRestrictions
    }

    /// The restrictions editor shows where the robot went, dimmed.
    pub fn path_opacity(self) -> Option<f64> {
        (self == Self::VirtualRestrictions).then_some(0.5)
    }
}

/// The map can only be edited while the robot sits in its dock.
pub fn can_edit(status: Option<StatusValue>) -> bool {
    status == Some(StatusValue::Docked)
}

/// Whether a tap on a segment toggles its selection: at most two segments
/// can be selected, and not while a cutting line is being placed.
pub fn segment_tap_allowed(selected: &[String], id: &str, has_cutting_line: bool) -> bool {
    !has_cutting_line && (selected.len() < 2 || selected.iter().any(|s| s == id))
}

/// What the segment editor knows when deciding on its buttons.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SegmentEditState {
    pub supports_edit: bool,
    pub supports_rename: bool,
    pub supports_material: bool,
    pub selected: usize,
    pub has_cutting_line: bool,
    pub can_edit: bool,
}

/// A button of the segment editor: `None` hidden, `Some(enabled)` shown.
pub type Button = Option<bool>;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SegmentButtons {
    pub join: Button,
    pub split: Button,
    pub rename: Button,
    pub material: Button,
    pub cutting_line: Button,
    pub clear: bool,
    pub hint: Option<&'static str>,
}

impl SegmentEditState {
    /// The buttons to show. Pending requests disable buttons on top of
    /// this; the component adds that.
    pub fn buttons(&self) -> SegmentButtons {
        let one = self.selected == 1;
        let no_line = !self.has_cutting_line;
        let shown = |condition: bool, enabled: bool| condition.then_some(enabled);
        SegmentButtons {
            join: shown(
                self.supports_edit && (one || self.selected == 2) && no_line,
                self.can_edit && self.selected == 2,
            ),
            split: shown(
                self.supports_edit && one && self.has_cutting_line,
                self.can_edit,
            ),
            rename: shown(self.supports_rename && one && no_line, self.can_edit),
            material: shown(self.supports_material && one && no_line, self.can_edit),
            cutting_line: shown(self.supports_edit && one && no_line, self.can_edit),
            clear: self.selected > 0 || self.has_cutting_line,
            hint: if !self.can_edit {
                Some("Editing segments requires the robot to be docked")
            } else if self.selected == 0 {
                Some("Please select a segment to start editing")
            } else {
                None
            },
        }
    }
}

fn segment_meta(layers: &[MapLayer], id: &str, key: &str) -> Option<String> {
    layers
        .iter()
        .filter(|l| l.type_ == LayerType::Segment)
        .find(|l| segment_id(l).as_deref() == Some(id))
        .and_then(|l| l.meta_data.get(key))
        .and_then(|v| v.as_str())
        .map(str::to_owned)
}

/// A segment's name as the editor shows it: the id if it has no name.
pub fn segment_name(layers: &[MapLayer], id: &str) -> String {
    segment_meta(layers, id, "name").unwrap_or_else(|| id.to_owned())
}

/// A segment's floor material; "generic" if the map does not say.
pub fn segment_material(layers: &[MapLayer], id: &str) -> String {
    segment_meta(layers, id, "material").unwrap_or_else(|| material::GENERIC.to_owned())
}

/// "Join Kitchen and ?" / "Join Kitchen and Hallway".
pub fn join_label(names: &[String]) -> String {
    format!(
        "Join {} and {}",
        names.first().map_or("?", String::as_str),
        names.get(1).map_or("?", String::as_str)
    )
}

/// The name of a floor material in the material dialog.
pub fn material_label(material_name: &str) -> &str {
    match material_name {
        material::GENERIC => "Generic",
        material::TILE => "Tile",
        material::WOOD => "Wood",
        material::WOOD_HORIZONTAL => "Wood (Horizontal)",
        material::WOOD_VERTICAL => "Wood (Vertical)",
        material::CARPET => "Carpet",
        material::CARPET_LOW => "Carpet (Low)",
        material::CARPET_HIGH => "Carpet (High)",
        other => other,
    }
}

/// The file name of a map export: the system id and the time in UTC with
/// the colons replaced (`iso` is `Date.toISOString()`).
pub fn map_export_file_name(system_id: &str, iso: &str) -> String {
    let timestamp = iso.replace(':', "-");
    let timestamp = timestamp.split('.').next().unwrap_or_default();
    format!("ValetudoMapExport-{system_id}-{timestamp}.json")
}

/// The map export: the map as the backend sent it, with the run-length
/// compressed pixels of each layer written out as plain `x, y` pairs (which
/// is what the original's export contains), indented by two spaces.
pub fn map_export_json(raw_map: &str) -> Result<String, serde_json::Error> {
    let mut map: Json = serde_json::from_str(raw_map)?;
    let is_version_2 = map.pointer("/metaData/version").and_then(Json::as_i64) == Some(2);
    if let (true, Some(layers)) = (
        is_version_2,
        map.get_mut("layers").and_then(Json::as_array_mut),
    ) {
        for layer in layers.iter_mut().filter_map(Json::as_object_mut) {
            let has_pixels = layer
                .get("pixels")
                .and_then(Json::as_array)
                .is_some_and(|p| !p.is_empty());
            let runs: Vec<i64> = layer
                .get("compressedPixels")
                .and_then(Json::as_array)
                .map(|runs| runs.iter().filter_map(Json::as_i64).collect())
                .unwrap_or_default();
            if has_pixels || runs.is_empty() {
                continue;
            }
            let mut pixels = Vec::new();
            for run in runs.as_chunks::<3>().0 {
                for i in 0..run[2].max(0) {
                    pixels.push(Json::from(run[0] + i));
                    pixels.push(Json::from(run[1]));
                }
            }
            layer.insert("pixels".to_owned(), Json::Array(pixels));
            layer.shift_remove("compressedPixels");
        }
    }
    serde_json::to_string_pretty(&map)
}

/// What the "Add" menu of the restrictions and annotations editors offers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AddKind {
    Wall,
    NoGo,
    NoMop,
    Threshold,
    Curtain,
    Ramp,
}

impl AddKind {
    /// Walls are always offered, areas as far as the robot supports them.
    pub fn for_restrictions(supported: &[ValetudoRestrictedZoneType]) -> Vec<Self> {
        let mut kinds = vec![Self::Wall];
        if supported.contains(&ValetudoRestrictedZoneType::Regular) {
            kinds.push(Self::NoGo);
        }
        if supported.contains(&ValetudoRestrictedZoneType::Mop) {
            kinds.push(Self::NoMop);
        }
        kinds
    }

    pub fn for_annotations(supported: &[ValetudoMapAnnotationType]) -> Vec<Self> {
        [
            (ValetudoMapAnnotationType::Threshold, Self::Threshold),
            (ValetudoMapAnnotationType::Curtain, Self::Curtain),
            (ValetudoMapAnnotationType::Ramp, Self::Ramp),
        ]
        .into_iter()
        .filter(|(type_, _)| supported.contains(type_))
        .map(|(_, kind)| kind)
        .collect()
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Wall => "Wall",
            Self::NoGo => "No-Go",
            Self::NoMop => "No-Mop",
            Self::Threshold => "Threshold",
            Self::Curtain => "Curtain",
            Self::Ramp => "Ramp",
        }
    }

    pub fn icon(self) -> Icon {
        match self {
            Self::Wall => Icon::Wall,
            Self::NoGo => Icon::Blocked,
            Self::NoMop => Icon::Water,
            Self::Threshold => Icon::Minus,
            Self::Curtain => Icon::Wind,
            Self::Ramp => Icon::ArrowUp,
        }
    }

    /// How many structures of this kind there are.
    pub fn count(self, structures: &[ClientStructure]) -> usize {
        match self {
            Self::Wall => count_lines(structures, LineKind::VirtualWall),
            Self::NoGo => count_areas(structures, AreaKind::NoGo),
            Self::NoMop => count_areas(structures, AreaKind::NoMop),
            Self::Threshold => count_lines(structures, LineKind::Threshold),
            Self::Curtain => count_lines(structures, LineKind::Curtain),
            Self::Ramp => count_ramps(structures),
        }
    }

    /// The button text: "Wall (2)".
    pub fn label(self, structures: &[ClientStructure]) -> String {
        format!("{} ({})", self.name(), self.count(structures))
    }

    /// A new, active structure of this kind in the middle of the view.
    pub fn create(self, center: Point) -> ClientStructure {
        match self {
            Self::Wall => ClientStructure::new_line(LineKind::VirtualWall, center),
            Self::NoGo => ClientStructure::new_area(AreaKind::NoGo, center),
            Self::NoMop => ClientStructure::new_area(AreaKind::NoMop, center),
            Self::Threshold => ClientStructure::new_line(LineKind::Threshold, center),
            Self::Curtain => ClientStructure::new_line(LineKind::Curtain, center),
            Self::Ramp => ClientStructure::new_ramp(center),
        }
    }
}

/// The sizes the camera picture of the spectator map cycles through.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CameraSize {
    Small,
    Medium,
    Large,
    XLarge,
    Fullscreen,
}

impl CameraSize {
    pub fn next(self) -> Self {
        match self {
            Self::Small => Self::Medium,
            Self::Medium => Self::Large,
            Self::Large => Self::XLarge,
            Self::XLarge => Self::Fullscreen,
            Self::Fullscreen => Self::Small,
        }
    }

    /// The CSS class suffix.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Small => "small",
            Self::Medium => "medium",
            Self::Large => "large",
            Self::XLarge => "xlarge",
            Self::Fullscreen => "fullscreen",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::colors::tests::rect_segment;
    use super::*;

    fn state(selected: usize, has_cutting_line: bool, can_edit: bool) -> SegmentEditState {
        SegmentEditState {
            supports_edit: true,
            supports_rename: true,
            supports_material: true,
            selected,
            has_cutting_line,
            can_edit,
        }
    }

    #[test]
    fn nothing_selected() {
        let b = state(0, false, true).buttons();
        assert_eq!(
            b,
            SegmentButtons {
                hint: Some("Please select a segment to start editing"),
                ..SegmentButtons::default()
            }
        );
        let b = state(0, false, false).buttons();
        assert_eq!(
            b.hint,
            Some("Editing segments requires the robot to be docked")
        );
    }

    #[test]
    fn one_segment_selected() {
        let b = state(1, false, true).buttons();
        // Join is offered but needs a second segment.
        assert_eq!(b.join, Some(false));
        assert_eq!(b.split, None);
        assert_eq!(b.rename, Some(true));
        assert_eq!(b.material, Some(true));
        assert_eq!(b.cutting_line, Some(true));
        assert!(b.clear);
        assert_eq!(b.hint, None);
        // Not docked: everything visible but disabled, plus the hint.
        let b = state(1, false, false).buttons();
        assert_eq!(
            (b.join, b.rename, b.material, b.cutting_line),
            (Some(false), Some(false), Some(false), Some(false))
        );
        assert!(b.clear && b.hint.is_some());
    }

    #[test]
    fn cutting_line_placed() {
        let b = state(1, true, true).buttons();
        assert_eq!(b.split, Some(true));
        assert_eq!(
            (b.join, b.rename, b.material, b.cutting_line),
            (None, None, None, None)
        );
        assert!(b.clear);
        // A cutting line without selection (the segment vanished from the
        // map) can still be cleared.
        let b = state(0, true, true).buttons();
        assert_eq!(b.split, None);
        assert!(b.clear);
    }

    #[test]
    fn two_segments_selected() {
        let b = state(2, false, true).buttons();
        assert_eq!(b.join, Some(true));
        assert_eq!(
            (b.split, b.rename, b.material, b.cutting_line),
            (None, None, None, None)
        );
        assert_eq!(state(2, false, false).buttons().join, Some(false));
    }

    #[test]
    fn capabilities_gate_the_buttons() {
        let only_rename = SegmentEditState {
            supports_edit: false,
            supports_material: false,
            ..state(1, false, true)
        };
        let b = only_rename.buttons();
        assert_eq!(
            (b.join, b.split, b.material, b.cutting_line),
            (None, None, None, None)
        );
        assert_eq!(b.rename, Some(true));
    }

    #[test]
    fn segment_taps() {
        let selected = vec!["1".to_owned(), "2".to_owned()];
        assert!(segment_tap_allowed(&[], "1", false));
        assert!(segment_tap_allowed(&selected[..1], "2", false));
        // A third one is refused, unselecting is not.
        assert!(!segment_tap_allowed(&selected, "3", false));
        assert!(segment_tap_allowed(&selected, "2", false));
        assert!(!segment_tap_allowed(&[], "1", true));
    }

    #[test]
    fn names_and_materials() {
        let mut kitchen = rect_segment("16", 0, 0, 3, 3);
        kitchen.meta_data.insert("name".into(), "Kitchen".into());
        kitchen.meta_data.insert("material".into(), "tile".into());
        let structures = [kitchen, rect_segment("17", 5, 0, 8, 3)];
        assert_eq!(segment_name(&structures, "16"), "Kitchen");
        assert_eq!(segment_name(&structures, "17"), "17");
        assert_eq!(segment_name(&structures, "99"), "99");
        assert_eq!(segment_material(&structures, "16"), "tile");
        assert_eq!(segment_material(&structures, "17"), "generic");
        assert_eq!(join_label(&["Kitchen".into()]), "Join Kitchen and ?");
        assert_eq!(
            join_label(&["Kitchen".into(), "17".into()]),
            "Join Kitchen and 17"
        );
        assert_eq!(material_label("wood_horizontal"), "Wood (Horizontal)");
        assert_eq!(material_label("carpet_high"), "Carpet (High)");
        assert_eq!(material_label("lava"), "lava");
    }

    #[test]
    fn modes() {
        assert!(can_edit(Some(StatusValue::Docked)));
        assert!(!can_edit(Some(StatusValue::Idle)));
        assert!(!can_edit(None));
        assert!(EditMode::shows_entity("charger_location"));
        assert!(EditMode::shows_entity("carpet"));
        assert!(!EditMode::shows_entity("virtual_wall"));
        assert!(!EditMode::shows_entity("robot_position"));
        assert!(EditMode::Segments.shows_segment_labels());
        assert!(EditMode::Annotations.shows_segment_labels());
        assert!(!EditMode::VirtualRestrictions.shows_segment_labels());
        assert_eq!(EditMode::VirtualRestrictions.path_opacity(), Some(0.5));
        assert_eq!(EditMode::Segments.path_opacity(), None);
        assert_eq!(
            EditMode::Annotations.docked_hint(),
            "Editing map annotations requires the robot to be docked"
        );
    }

    #[test]
    fn add_menu() {
        use ValetudoMapAnnotationType as A;
        use ValetudoRestrictedZoneType as Z;
        assert_eq!(AddKind::for_restrictions(&[]), [AddKind::Wall]);
        assert_eq!(
            AddKind::for_restrictions(&[Z::Mop, Z::Regular]),
            [AddKind::Wall, AddKind::NoGo, AddKind::NoMop]
        );
        assert_eq!(
            AddKind::for_annotations(&[A::Ramp, A::Threshold]),
            [AddKind::Threshold, AddKind::Ramp]
        );
        let mut structures = Vec::new();
        for kind in [AddKind::Wall, AddKind::Ramp, AddKind::Wall, AddKind::NoMop] {
            let structure = kind.create((50.0, 50.0));
            assert!(structure.is_active());
            structures.push(structure);
        }
        assert_eq!(AddKind::Wall.label(&structures), "Wall (2)");
        assert_eq!(AddKind::NoGo.label(&structures), "No-Go (0)");
        assert_eq!(AddKind::NoMop.label(&structures), "No-Mop (1)");
        assert_eq!(AddKind::Ramp.label(&structures), "Ramp (1)");
        assert_eq!(AddKind::Curtain.label(&structures), "Curtain (0)");
        assert_eq!(
            AddKind::Threshold.create((0.0, 0.0)).group(),
            Group::Annotations
        );
        assert_eq!(
            EditMode::VirtualRestrictions.group(),
            Group::VirtualRestrictions
        );
        assert_eq!(EditMode::Segments.group(), Group::CuttingLine);
    }

    #[test]
    fn map_export_writes_out_the_pixels() {
        let raw = r#"{"__class":"ValetudoMap","metaData":{"version":2,"nonce":"n"},"size":{"x":10,"y":10},"pixelSize":5,"layers":[{"__class":"MapLayer","metaData":{},"type":"floor","pixels":[],"dimensions":{},"compressedPixels":[3,7,2,1,8,1]},{"type":"wall","pixels":[1,2],"compressedPixels":[9,9,1]}],"entities":[]}"#;
        let exported = map_export_json(raw).unwrap();
        let value: Json = serde_json::from_str(&exported).unwrap();
        assert_eq!(
            value["layers"][0]["pixels"],
            serde_json::json!([3, 7, 4, 7, 1, 8])
        );
        assert!(value["layers"][0].get("compressedPixels").is_none());
        // A layer that already has pixels is left alone.
        assert_eq!(
            value["layers"][1]["compressedPixels"],
            serde_json::json!([9, 9, 1])
        );
        // Two spaces of indentation, keys in their original order.
        assert!(exported.starts_with(
            "{\n  \"__class\": \"ValetudoMap\",\n  \"metaData\": {\n    \"version\": 2,"
        ));
        let keys: Vec<&String> = value["layers"][0].as_object().unwrap().keys().collect();
        assert_eq!(
            keys,
            ["__class", "metaData", "type", "pixels", "dimensions"]
        );
        // Other versions pass through unchanged, garbage is an error.
        let v1 =
            r#"{"metaData":{"version":1},"layers":[{"pixels":[],"compressedPixels":[1,1,1]}]}"#;
        let value: Json = serde_json::from_str(&map_export_json(v1).unwrap()).unwrap();
        assert_eq!(value["layers"][0]["pixels"], serde_json::json!([]));
        assert!(map_export_json("not json").is_err());
    }

    #[test]
    fn export_file_name_and_camera_sizes() {
        assert_eq!(
            map_export_file_name("FluffyOrangeCat", "2026-12-10T08:15:30.123Z"),
            "ValetudoMapExport-FluffyOrangeCat-2026-12-10T08-15-30.json"
        );
        let mut size = CameraSize::Small;
        let mut seen = vec![size.as_str()];
        for _ in 0..5 {
            size = size.next();
            seen.push(size.as_str());
        }
        assert_eq!(
            seen,
            ["small", "medium", "large", "xlarge", "fullscreen", "small"]
        );
    }
}
