//! Everything that is drawn on top of the pixel layers, derived from the map
//! data (the original's `StructureManager` and `structures/map_structures`).
//!
//! Coordinates here are map pixels; the renderer applies the view transform.

use super::colors::segment_id;
use valetudo_types::map::{entity_type, LayerType, MapEntity, MapLayer, ValetudoMap};
use valetudo_types::Json;

pub type Point = (f64, f64);

#[derive(Clone, Debug, PartialEq)]
pub struct SegmentLabel {
    pub x: f64,
    pub y: f64,
    pub id: String,
    pub selected: bool,
    /// The robot is currently cleaning this segment.
    pub active: bool,
    /// In cm².
    pub area: f64,
    pub name: Option<String>,
    pub material: Option<String>,
    /// Shown above the icon: the position in the cleaning order.
    pub top_label: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum MapStructure {
    Carpet(Vec<Point>),
    NoGoArea([Point; 4]),
    NoMopArea([Point; 4]),
    VirtualWall(Point, Point),
    Threshold(Point, Point),
    Curtain(Point, Point),
    Ramp([Point; 4]),
    Obstacle {
        at: Point,
        label: Option<String>,
        id: Option<String>,
    },
    SegmentLabel(SegmentLabel),
    ActiveZone([Point; 4]),
    GoToTarget(Point),
    Charger(Point),
    Robot {
        at: Point,
        /// Degrees, clockwise, 0 = up.
        angle: f64,
    },
}

impl MapStructure {
    /// Structures are drawn in ascending order of this value.
    fn draw_order(&self) -> u8 {
        match self {
            Self::Carpet(_) => 4,
            Self::NoGoArea(_) | Self::NoMopArea(_) | Self::VirtualWall(..) => 5,
            Self::Threshold(..) | Self::Curtain(..) | Self::Ramp(_) => 6,
            Self::Obstacle { .. } => 7,
            Self::SegmentLabel(_) => 9,
            Self::ActiveZone(_) | Self::GoToTarget(_) => 10,
            Self::Charger(_) => 14,
            Self::Robot { .. } => 16,
        }
    }
}

/// Centimetres (API coordinates) to map pixels.
pub fn cm_to_pixels(x: f64, y: f64, pixel_size: i64) -> Point {
    let size = pixel_size.max(1) as f64;
    ((x / size).floor(), (y / size).floor())
}

/// Map pixels to centimetres.
pub fn pixels_to_cm(x: f64, y: f64, pixel_size: i64) -> Point {
    let size = pixel_size.max(1) as f64;
    ((x * size).floor(), (y * size).floor())
}

/// The median; sorts its input.
pub fn median(numbers: &mut [i64]) -> f64 {
    if numbers.is_empty() {
        return 0.0;
    }
    numbers.sort_unstable();
    let middle = numbers.len() / 2;
    if numbers.len().is_multiple_of(2) {
        (numbers[middle - 1] + numbers[middle]) as f64 / 2.0
    } else {
        numbers[middle] as f64
    }
}

/// Roman numerals as the original writes them (it knows no symbol above XC).
pub fn to_roman(mut num: u32) -> String {
    const SYMBOLS: [(&str, u32); 8] = [
        ("XC", 90),
        ("L", 50),
        ("XL", 40),
        ("X", 10),
        ("IX", 9),
        ("V", 5),
        ("IV", 4),
        ("I", 1),
    ];
    let mut out = String::new();
    for (symbol, value) in SYMBOLS {
        out.push_str(&symbol.repeat((num / value) as usize));
        num %= value;
    }
    out
}

/// JavaScript's `Number.prototype.toPrecision(2)`.
pub fn to_precision_2(value: f64) -> String {
    if !value.is_finite() {
        return value.to_string();
    }
    if value == 0.0 {
        return "0.0".into();
    }
    // Rust's exponent format does the rounding: "1.2e2", "9.9e-1", ...
    let sci = format!("{value:.1e}");
    let exponent: i32 = sci
        .split_once('e')
        .and_then(|(_, e)| e.parse().ok())
        .unwrap_or(0);
    if !(-6..2).contains(&exponent) {
        let (mantissa, _) = sci.split_once('e').unwrap_or((&sci, ""));
        let sign = if exponent < 0 { '-' } else { '+' };
        return format!("{mantissa}e{sign}{}", exponent.abs());
    }
    format!("{value:.*}", (1 - exponent) as usize)
}

/// Where a segment's label goes: the pixel average, or, for oddly shaped
/// segments (average and bounding box centre far apart), the median.
fn label_position(layer: &MapLayer) -> Point {
    let d = &layer.dimensions;
    if (d.x.mid - d.x.avg).abs() < 8 && (d.y.mid - d.y.avg).abs() < 8 {
        return (d.x.avg as f64, d.y.avg as f64);
    }
    let (mut xs, mut ys) = (Vec::new(), Vec::new());
    for run in layer.compressed_pixels.as_chunks::<3>().0 {
        for i in 0..run[2].max(0) {
            xs.push(run[0] + i);
            ys.push(run[1]);
        }
    }
    (median(&mut xs), median(&mut ys))
}

fn point_at(entity: &MapEntity, index: usize, pixel_size: i64) -> Option<Point> {
    let x = *entity.points.get(index * 2)?;
    let y = *entity.points.get(index * 2 + 1)?;
    Some(cm_to_pixels(x as f64, y as f64, pixel_size))
}

fn quad(entity: &MapEntity, pixel_size: i64) -> Option<[Point; 4]> {
    Some([
        point_at(entity, 0, pixel_size)?,
        point_at(entity, 1, pixel_size)?,
        point_at(entity, 2, pixel_size)?,
        point_at(entity, 3, pixel_size)?,
    ])
}

fn meta_string(entity: &MapEntity, key: &str) -> Option<String> {
    match entity.meta_data.get(key)? {
        Json::String(s) => Some(s.clone()),
        Json::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

fn structure_from_entity(e: &MapEntity, pixel_size: i64) -> Option<MapStructure> {
    let p = |i| point_at(e, i, pixel_size);
    Some(match e.type_.as_str() {
        entity_type::ROBOT_POSITION => MapStructure::Robot {
            at: p(0)?,
            angle: e
                .meta_data
                .get("angle")
                .and_then(Json::as_f64)
                .unwrap_or(0.0),
        },
        entity_type::CHARGER_LOCATION => MapStructure::Charger(p(0)?),
        entity_type::GO_TO_TARGET => MapStructure::GoToTarget(p(0)?),
        entity_type::OBSTACLE => MapStructure::Obstacle {
            at: p(0)?,
            label: meta_string(e, "label"),
            id: meta_string(e, "id"),
        },
        entity_type::ACTIVE_ZONE => MapStructure::ActiveZone(quad(e, pixel_size)?),
        entity_type::NO_GO_AREA => MapStructure::NoGoArea(quad(e, pixel_size)?),
        entity_type::NO_MOP_AREA => MapStructure::NoMopArea(quad(e, pixel_size)?),
        entity_type::RAMP => MapStructure::Ramp(quad(e, pixel_size)?),
        entity_type::VIRTUAL_WALL => MapStructure::VirtualWall(p(0)?, p(1)?),
        entity_type::THRESHOLD => MapStructure::Threshold(p(0)?, p(1)?),
        entity_type::CURTAIN => MapStructure::Curtain(p(0)?, p(1)?),
        entity_type::CARPET => {
            MapStructure::Carpet((0..e.points.len() / 2).filter_map(p).collect())
        }
        // Paths are stroked separately; unknown types are ignored.
        _ => return None,
    })
}

/// Builds the structures for a map, in drawing order. `selected_segment_ids`
/// is the current selection in the order the segments were picked; with
/// `track_order`, selected labels are numbered accordingly.
pub fn build_structures(
    map: &ValetudoMap,
    selected_segment_ids: &[String],
    track_order: bool,
) -> Vec<MapStructure> {
    build_structures_filtered(map, selected_segment_ids, track_order, |_| true, true)
}

/// [`build_structures`] for the map views that show only part of the map:
/// `shows_entity` picks the entities by type, `segment_labels` says whether
/// segments get their labels.
pub fn build_structures_filtered(
    map: &ValetudoMap,
    selected_segment_ids: &[String],
    track_order: bool,
    shows_entity: impl Fn(&str) -> bool,
    segment_labels: bool,
) -> Vec<MapStructure> {
    let mut structures: Vec<MapStructure> = map
        .entities
        .iter()
        .filter(|e| shows_entity(&e.type_))
        .filter_map(|e| structure_from_entity(e, map.pixel_size))
        .collect();

    let segments = map
        .layers
        .iter()
        .filter(|l| segment_labels && l.type_ == LayerType::Segment);
    for layer in segments {
        let id = segment_id(layer).unwrap_or_default();
        let (x, y) = label_position(layer);
        let position = selected_segment_ids.iter().position(|s| *s == id);
        structures.push(MapStructure::SegmentLabel(SegmentLabel {
            x,
            y,
            selected: position.is_some(),
            active: layer
                .meta_data
                .get("active")
                .is_some_and(|v| v.as_bool().unwrap_or(!v.is_null())),
            area: layer
                .meta_data
                .get("area")
                .and_then(Json::as_f64)
                .unwrap_or(0.0),
            name: layer
                .meta_data
                .get("name")
                .and_then(Json::as_str)
                .map(str::to_owned),
            material: layer
                .meta_data
                .get("material")
                .and_then(Json::as_str)
                .map(str::to_owned),
            top_label: position
                .filter(|_| track_order)
                .map(|i| to_roman(i as u32 + 1)),
            id,
        }));
    }

    // Stable, so structures of equal rank keep the order of the map data.
    structures.sort_by_key(MapStructure::draw_order);
    structures
}

/// Drops selected segments that the map no longer has.
pub fn retain_existing_segments(selected: &mut Vec<String>, map: &ValetudoMap) {
    let existing: Vec<String> = map
        .layers
        .iter()
        .filter(|l| l.type_ == LayerType::Segment)
        .filter_map(segment_id)
        .collect();
    selected.retain(|id| existing.contains(id));
}

/// Selects the segment, or unselects it if it already is selected.
pub fn toggle_segment(selected: &mut Vec<String>, id: &str) {
    match selected.iter().position(|s| s == id) {
        Some(i) => {
            selected.remove(i);
        }
        None => selected.push(id.to_owned()),
    }
}

/// The lines of text below a segment icon at the given zoom: the (possibly
/// shortened) name and, when zoomed in far enough, area and id. Each line
/// comes with its font size in canvas pixels.
pub fn segment_label_lines(
    label: &SegmentLabel,
    scale: f64,
    detail_threshold: f64,
) -> Vec<(String, f64)> {
    let base_font_size = 2.75 * scale;
    let mut lines = Vec::new();
    if let Some(name) = label.name.as_deref().filter(|n| !n.is_empty()) {
        let max = (3.0 * scale).min(48.0);
        let length = name.chars().count();
        let text = if length as f64 > max {
            let keep = (max - 3.0).max(0.0) as usize;
            format!("{}...", name.chars().take(keep).collect::<String>())
        } else {
            name.to_owned()
        };
        lines.push((text, base_font_size));
    }
    if scale >= detail_threshold {
        lines.push((
            format!(
                "{} m² (id={})",
                to_precision_2(label.area / 10000.0),
                label.id
            ),
            base_font_size - 5.0,
        ));
    }
    lines
}

/// The points of all path entities of the given type, in map pixels,
/// simplified for drawing.
pub fn path_lines(map: &ValetudoMap, type_: &str) -> Vec<Vec<Point>> {
    let size = map.pixel_size.max(1) as f64;
    map.entities
        .iter()
        .filter(|e| e.type_ == type_)
        .map(|e| {
            super::path::simplify(&e.points, 0.8)
                .into_iter()
                .map(|(x, y)| (x / size, y / size))
                .collect()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::super::colors::tests::rect_segment;
    use super::*;
    use valetudo_types::map::{EntityClass, MapSize};
    use valetudo_types::MetaData;

    fn entity(class: EntityClass, type_: &str, points: &[i64]) -> MapEntity {
        MapEntity::new(class, type_, points.to_vec(), MetaData::new()).unwrap()
    }

    fn map(layers: Vec<MapLayer>, entities: Vec<MapEntity>) -> ValetudoMap {
        ValetudoMap::new(
            MetaData::new(),
            MapSize { x: 5000, y: 5000 },
            5,
            layers,
            entities,
            "nonce".into(),
        )
    }

    #[test]
    fn helpers() {
        assert_eq!(cm_to_pixels(1052.0, 999.0, 5), (210.0, 199.0));
        assert_eq!(pixels_to_cm(210.4, 199.9, 5), (1052.0, 999.0));
        assert_eq!(median(&mut [5, 1, 3]), 3.0);
        assert_eq!(median(&mut [4, 1, 3, 2]), 2.5);
        assert_eq!(median(&mut []), 0.0);
        assert_eq!(to_roman(1), "I");
        assert_eq!(to_roman(4), "IV");
        assert_eq!(to_roman(14), "XIV");
        assert_eq!(to_roman(49), "XLIX");
        assert_eq!(to_roman(190), "XCXCX");
    }

    #[test]
    fn to_precision_matches_javascript() {
        for (value, expected) in [
            (12.34, "12"),
            (1.234, "1.2"),
            (0.0567, "0.057"),
            (123.4, "1.2e+2"),
            (99.6, "1.0e+2"),
            (9.96, "10"),
            (0.5, "0.50"),
            (0.0, "0.0"),
            (0.00000012, "1.2e-7"),
            (0.0000012, "0.0000012"),
        ] {
            assert_eq!(to_precision_2(value), expected, "{value}");
        }
    }

    #[test]
    fn entities_become_structures_in_drawing_order() {
        let mut robot = entity(EntityClass::Point, "robot_position", &[1050, 1052]);
        robot.meta_data.insert("angle".into(), 180.into());
        let m = map(
            vec![rect_segment("3", 10, 10, 19, 19)],
            vec![
                robot,
                entity(EntityClass::Point, "charger_location", &[1050, 1000]),
                entity(EntityClass::Path, "path", &[0, 0, 10, 10]),
                entity(EntityClass::Line, "virtual_wall", &[0, 0, 100, 50]),
                entity(
                    EntityClass::Polygon,
                    "no_go_area",
                    &[0, 0, 10, 0, 10, 10, 0, 10],
                ),
                // Too few points for an area: skipped rather than crashing.
                entity(EntityClass::Polygon, "active_zone", &[0, 0, 10, 0]),
                entity(EntityClass::Point, "something_new", &[1, 1]),
            ],
        );
        let s = build_structures(&m, &[], false);
        assert_eq!(s.len(), 5);
        assert_eq!(
            s[0],
            MapStructure::VirtualWall((0.0, 0.0), (20.0, 10.0)),
            "walls and areas keep their relative order"
        );
        assert!(matches!(s[1], MapStructure::NoGoArea(_)));
        assert!(matches!(&s[2], MapStructure::SegmentLabel(l) if l.id == "3" && !l.selected));
        assert_eq!(s[3], MapStructure::Charger((210.0, 200.0)));
        assert_eq!(
            s[4],
            MapStructure::Robot {
                at: (210.0, 210.0),
                angle: 180.0
            }
        );
    }

    #[test]
    fn filtered_structures_leave_out_entities_and_labels() {
        let m = map(
            vec![rect_segment("3", 10, 10, 19, 19)],
            vec![
                entity(EntityClass::Point, "robot_position", &[1050, 1052]),
                entity(EntityClass::Point, "charger_location", &[1050, 1000]),
                entity(EntityClass::Line, "virtual_wall", &[0, 0, 100, 50]),
            ],
        );
        let only_charger = |t: &str| t == "charger_location";
        let s = build_structures_filtered(&m, &[], false, only_charger, true);
        assert_eq!(s.len(), 2);
        assert!(matches!(s[0], MapStructure::SegmentLabel(_)));
        assert!(matches!(s[1], MapStructure::Charger(_)));
        let s = build_structures_filtered(&m, &[], false, only_charger, false);
        assert_eq!(s, vec![MapStructure::Charger((210.0, 200.0))]);
    }

    #[test]
    fn segment_labels_carry_selection_and_metadata() {
        let mut a = rect_segment("a", 0, 0, 9, 9);
        a.meta_data.insert("name".into(), "Kitchen".into());
        a.meta_data.insert("active".into(), true.into());
        let m = map(vec![a, rect_segment("b", 20, 0, 29, 9)], vec![]);
        let selected = vec!["b".to_owned(), "a".to_owned()];
        let labels: Vec<SegmentLabel> = build_structures(&m, &selected, true)
            .into_iter()
            .filter_map(|s| match s {
                MapStructure::SegmentLabel(l) => Some(l),
                _ => None,
            })
            .collect();
        assert_eq!(labels[0].name.as_deref(), Some("Kitchen"));
        assert!(labels[0].active && labels[0].selected);
        assert_eq!(labels[0].top_label.as_deref(), Some("II"));
        assert_eq!(labels[1].top_label.as_deref(), Some("I"));
        // 100 pixels of 5cm x 5cm.
        assert_eq!(labels[0].area, 2500.0);
        assert_eq!((labels[0].x, labels[0].y), (5.0, 5.0));
        // Without order tracking there are no numerals.
        let s = build_structures(&m, &selected, false);
        assert!(s
            .iter()
            .all(|s| !matches!(s, MapStructure::SegmentLabel(l) if l.top_label.is_some())));
    }

    #[test]
    fn odd_shapes_use_the_median_for_the_label() {
        // An L: a long thin arm plus a big block. The average lies between
        // the two, the median inside the block.
        let mut pixels = Vec::new();
        for x in 0..100 {
            pixels.extend([x, 0]);
        }
        for y in 1..40 {
            for x in 0..10 {
                pixels.extend([x, y]);
            }
        }
        let mut meta = MetaData::new();
        meta.insert("segmentId".into(), "1".into());
        let layer = MapLayer::new(LayerType::Segment, &pixels, meta).unwrap();
        assert!((layer.dimensions.x.mid - layer.dimensions.x.avg).abs() >= 8);
        let (x, y) = label_position(&layer);
        assert!(x < 10.0, "{x}");
        assert!(y > 0.0 && y < 40.0, "{y}");
    }

    #[test]
    fn selection_helpers() {
        let m = map(
            vec![rect_segment("a", 0, 0, 3, 3), rect_segment("b", 5, 0, 8, 3)],
            vec![],
        );
        let mut selected = vec!["a".to_owned(), "gone".to_owned()];
        retain_existing_segments(&mut selected, &m);
        assert_eq!(selected, ["a"]);
        toggle_segment(&mut selected, "b");
        assert_eq!(selected, ["a", "b"]);
        toggle_segment(&mut selected, "a");
        assert_eq!(selected, ["b"]);
    }

    #[test]
    fn label_text_depends_on_zoom() {
        let label = SegmentLabel {
            x: 0.0,
            y: 0.0,
            id: "17".into(),
            selected: false,
            active: false,
            area: 123_456.0,
            name: Some("Living room with a very long name".into()),
            material: None,
            top_label: None,
        };
        // Zoomed out: name cut to 3 * scale characters, no details.
        let lines = segment_label_lines(&label, 4.0, 11.0);
        assert_eq!(lines, vec![("Living ro...".to_owned(), 11.0)]);
        // Zoomed in: full name plus area and id in a smaller font.
        let lines = segment_label_lines(&label, 12.0, 11.0);
        assert_eq!(
            lines[0],
            ("Living room with a very long name".to_owned(), 33.0)
        );
        assert_eq!(lines[1], ("12 m² (id=17)".to_owned(), 28.0));
        let unnamed = SegmentLabel {
            name: None,
            ..label
        };
        assert!(segment_label_lines(&unnamed, 4.0, 11.0).is_empty());
    }

    #[test]
    fn paths_are_scaled_to_map_pixels() {
        let m = map(
            vec![],
            vec![
                entity(EntityClass::Path, "path", &[0, 0, 50, 0, 100, 0, 100, 100]),
                entity(EntityClass::Path, "predicted_path", &[0, 0, 5, 5]),
            ],
        );
        assert_eq!(
            path_lines(&m, "path"),
            vec![vec![(0.0, 0.0), (20.0, 0.0), (20.0, 20.0)]]
        );
        assert_eq!(path_lines(&m, "predicted_path").len(), 1);
    }
}
