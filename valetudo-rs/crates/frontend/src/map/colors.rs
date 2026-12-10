//! Map colours: the palettes and the assignment of a colour to every segment
//! so that neighbouring segments differ (the original's `FourColorTheoremSolver`).

use std::collections::{BTreeSet, HashMap};
use valetudo_types::map::{LayerType, MapLayer};
use valetudo_types::Json;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rgb {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl Rgb {
    pub const fn new(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b }
    }

    /// Parses `#rrggbb` (the `#` is optional).
    pub fn from_hex(hex: &str) -> Option<Self> {
        let hex = hex.trim().trim_start_matches('#');
        if hex.len() != 6 || !hex.is_ascii() {
            return None;
        }
        let channel = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).ok();
        Some(Self::new(channel(0)?, channel(2)?, channel(4)?))
    }

    /// Makes the colour `percent` percent brighter (darker when negative).
    pub fn adjust_brightness(self, percent: f64) -> Self {
        let multiplier = (100.0 + percent) / 100.0;
        // JavaScript's Math.round: halves go up.
        let channel = |c: u8| (f64::from(c) * multiplier).clamp(0.0, 255.0) + 0.5;
        Self::new(
            channel(self.r).floor() as u8,
            channel(self.g).floor() as u8,
            channel(self.b).floor() as u8,
        )
    }

    pub fn to_css(self) -> String {
        format!("#{:02x}{:02x}{:02x}", self.r, self.g, self.b)
    }
}

/// The Valetudo accent colours, as hex strings.
pub struct NamedColors {
    pub red: &'static str,
    pub yellow: &'static str,
    pub green: &'static str,
    pub teal: &'static str,
    pub purple: &'static str,
    pub blue: &'static str,
    pub light_blue: &'static str,
}

pub const LIGHT_PALETTE: NamedColors = NamedColors {
    red: "#DF5618",
    yellow: "#F7C841",
    green: "#7AC037",
    teal: "#19A1A1",
    purple: "#9966CC",
    blue: "#0076FF",
    light_blue: "#52AEFF",
};

pub const DARK_PALETTE: NamedColors = NamedColors {
    red: "#B24513",
    yellow: "#C6A034",
    green: "#629A2C",
    teal: "#148181",
    purple: "#7A52A3",
    blue: "#005ECC",
    light_blue: "#3B86CC",
};

/// Number of segment colours; the last one is the fallback for maps that
/// need more than four.
pub const SEGMENT_COLORS: usize = 5;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LayerColors {
    pub floor: Rgb,
    pub wall: Rgb,
    pub segments: [Rgb; SEGMENT_COLORS],
}

impl LayerColors {
    fn base(p: &NamedColors) -> Self {
        // INFALLIBLE: the palette constants above are valid hex colours.
        let c = |hex: &str| Rgb::from_hex(hex).unwrap_or(Rgb::new(128, 128, 128));
        Self {
            floor: c(p.blue),
            wall: Rgb::new(0x33, 0x33, 0x33),
            segments: [c(p.teal), c(p.green), c(p.red), c(p.yellow), c(p.purple)],
        }
    }

    fn adjusted(self, floor: f64, wall: f64, segments: f64) -> Self {
        Self {
            floor: self.floor.adjust_brightness(floor),
            wall: self.wall.adjust_brightness(wall),
            segments: self.segments.map(|c| c.adjust_brightness(segments)),
        }
    }

    pub fn segment(&self, color_id: usize) -> Rgb {
        self.segments[color_id.min(SEGMENT_COLORS - 1)]
    }
}

/// The four colour sets a map is drawn with. "Background" is used for
/// everything that is not selected while a selection exists; "accent" is the
/// second colour of floor material patterns.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MapColors {
    pub colors: LayerColors,
    pub background: LayerColors,
    pub accent: LayerColors,
    pub background_accent: LayerColors,
}

impl MapColors {
    pub fn for_mode(dark: bool) -> Self {
        let light = LayerColors::base(&LIGHT_PALETTE);
        if !dark {
            let background = light.adjusted(-40.0, -15.0, -40.0);
            return Self {
                colors: light,
                background,
                accent: light.adjusted(-7.5, -5.0, -7.5),
                background_accent: background.adjusted(-7.5, -5.0, -7.5),
            };
        }
        // As in the original, the dark sets take their segment colours from
        // the light palette; only floor and wall of `colors`/`accent` are dark.
        let dark = LayerColors::base(&DARK_PALETTE);
        let background = light.adjusted(-50.0, -20.0, -50.0);
        Self {
            colors: dark,
            background,
            accent: LayerColors {
                segments: light.adjusted(0.0, 0.0, -25.0).segments,
                ..dark.adjusted(-25.0, -15.0, 0.0)
            },
            background_accent: background.adjusted(-10.0, -5.0, -10.0),
        }
    }
}

/// The id of a segment layer. The API sends strings; numbers are accepted too.
pub fn segment_id(layer: &MapLayer) -> Option<String> {
    match layer.meta_data.get("segmentId") {
        Some(Json::String(s)) => Some(s.clone()),
        Some(Json::Number(n)) => Some(n.to_string()),
        _ => None,
    }
}

/// Assigns colour indexes to segments.
///
/// The map is scanned along rows and columns (skipping `30cm / pixelSize`
/// pixels at a time, since no room is smaller than the robot). Whenever a scan
/// line passes from one segment into another, the two are neighbours. The
/// resulting graph is coloured greedily, starting with the best connected
/// segment, which in practice needs no more than four colours.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SegmentColoring {
    colors: HashMap<String, usize>,
}

impl SegmentColoring {
    pub fn new(layers: &[MapLayer], pixel_size: i64) -> Self {
        let step = (30 / pixel_size.max(1)).max(1) as usize;

        let segments: Vec<&MapLayer> = layers
            .iter()
            .filter(|l| l.type_ == LayerType::Segment)
            .collect();
        let Some(grid) = SegmentGrid::build(&segments) else {
            return Self::default();
        };

        let mut adjacency: Vec<BTreeSet<usize>> = vec![BTreeSet::new(); grid.ids.len()];
        let mut connect = |a: usize, b: usize| {
            if a != b {
                adjacency[a].insert(b);
                adjacency[b].insert(a);
            }
        };
        for y in (0..grid.height).step_by(step) {
            let mut current = None;
            for x in (0..grid.width).step_by(step) {
                current = grid.visit(x, y, current, &mut connect);
            }
        }
        for x in (0..grid.width).step_by(step) {
            let mut current = None;
            for y in (0..grid.height).step_by(step) {
                current = grid.visit(x, y, current, &mut connect);
            }
        }

        // Best connected first; the sort is stable like the original's.
        let mut order: Vec<usize> = (0..grid.ids.len()).collect();
        order.sort_by_key(|&v| std::cmp::Reverse(adjacency[v].len()));
        let mut assigned: Vec<Option<usize>> = vec![None; grid.ids.len()];
        for v in order {
            let taken: BTreeSet<usize> = adjacency[v].iter().filter_map(|&n| assigned[n]).collect();
            // INFALLIBLE: among 0..=len there is always a free colour.
            assigned[v] = (0..=taken.len()).find(|c| !taken.contains(c));
        }

        Self {
            colors: grid
                .ids
                .into_iter()
                .zip(assigned)
                .map(|(id, color)| (id, color.unwrap_or(0)))
                .collect(),
        }
    }

    /// The colour index of a segment; 0 for segments we know nothing about.
    pub fn color(&self, segment_id: &str) -> usize {
        self.colors.get(segment_id).copied().unwrap_or(0)
    }
}

/// Which segment (as an index into `ids`, plus one) covers each pixel.
struct SegmentGrid {
    ids: Vec<String>,
    width: usize,
    height: usize,
    cells: Vec<u16>,
}

impl SegmentGrid {
    fn build(segments: &[&MapLayer]) -> Option<Self> {
        let (mut min_x, mut max_x, mut min_y, mut max_y) = (i64::MAX, i64::MIN, i64::MAX, i64::MIN);
        for layer in segments {
            for run in layer.compressed_pixels.as_chunks::<3>().0 {
                if run[2] <= 0 {
                    continue;
                }
                min_x = min_x.min(run[0]);
                max_x = max_x.max(run[0] + run[2] - 1);
                min_y = min_y.min(run[1]);
                max_y = max_y.max(run[1]);
            }
        }
        if min_x > max_x || min_y > max_y {
            return None;
        }
        let width = (max_x - min_x + 1) as usize;
        let height = (max_y - min_y + 1) as usize;
        let mut ids: Vec<String> = Vec::new();
        let mut cells = vec![0u16; width.checked_mul(height)?];
        for layer in segments {
            let Some(id) = segment_id(layer) else {
                continue;
            };
            let index = match ids.iter().position(|known| *known == id) {
                Some(i) => i,
                None => {
                    ids.push(id);
                    ids.len() - 1
                }
            };
            let marker = u16::try_from(index + 1).ok()?;
            for run in layer.compressed_pixels.as_chunks::<3>().0 {
                if run[2] <= 0 {
                    continue;
                }
                let start = (run[1] - min_y) as usize * width + (run[0] - min_x) as usize;
                cells[start..start + run[2] as usize].fill(marker);
            }
        }
        Some(Self {
            ids,
            width,
            height,
            cells,
        })
    }

    /// One step of a scan line: reports a border crossing and returns the
    /// segment the scan is in afterwards (gaps keep the previous one).
    fn visit(
        &self,
        x: usize,
        y: usize,
        current: Option<usize>,
        connect: &mut impl FnMut(usize, usize),
    ) -> Option<usize> {
        let here = match self.cells[y * self.width + x] {
            0 => return current,
            marker => marker as usize - 1,
        };
        if let Some(previous) = current {
            connect(previous, here);
        }
        Some(here)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use valetudo_types::{Json, MetaData};

    /// A segment layer covering the rectangle `x0..=x1` by `y0..=y1`.
    pub(crate) fn rect_segment(id: &str, x0: i64, y0: i64, x1: i64, y1: i64) -> MapLayer {
        let mut pixels = Vec::new();
        for y in y0..=y1 {
            for x in x0..=x1 {
                pixels.extend([x, y]);
            }
        }
        let mut meta = MetaData::new();
        meta.insert("segmentId".into(), Json::String(id.into()));
        MapLayer::new(LayerType::Segment, &pixels, meta).unwrap()
    }

    #[test]
    fn hex_and_brightness() {
        assert_eq!(Rgb::from_hex("#0076FF"), Some(Rgb::new(0, 0x76, 0xff)));
        assert_eq!(Rgb::from_hex("nope"), None);
        // 0x76 = 118; 118 * 0.925 = 109.15 -> 109, 255 * 0.925 = 235.875 -> 236
        assert_eq!(
            Rgb::new(0, 118, 255).adjust_brightness(-7.5),
            Rgb::new(0, 109, 236)
        );
        assert_eq!(
            Rgb::new(200, 10, 0).adjust_brightness(50.0),
            Rgb::new(255, 15, 0)
        );
        assert_eq!(Rgb::new(1, 2, 255).to_css(), "#0102ff");
    }

    #[test]
    fn palettes_follow_the_original() {
        let light = MapColors::for_mode(false);
        assert_eq!(light.colors.floor, Rgb::new(0, 0x76, 0xff));
        assert_eq!(light.colors.wall, Rgb::new(0x33, 0x33, 0x33));
        assert_eq!(light.colors.segments[0], Rgb::new(0x19, 0xa1, 0xa1));
        assert_eq!(light.background.floor, Rgb::new(0, 71, 153));
        let dark = MapColors::for_mode(true);
        assert_eq!(dark.colors.floor, Rgb::new(0, 0x5e, 0xcc));
        // Dark background/accent segments derive from the light palette.
        assert_eq!(
            dark.background.segments[1],
            Rgb::new(0x7a, 0xc0, 0x37).adjust_brightness(-50.0)
        );
        assert_eq!(
            dark.accent.segments[1],
            Rgb::new(0x7a, 0xc0, 0x37).adjust_brightness(-25.0)
        );
        assert_eq!(dark.colors.segment(99), dark.colors.segments[4]);
    }

    #[test]
    fn neighbours_get_different_colours() {
        // Four rooms in a 2x2 grid plus one detached room.
        let layers = vec![
            rect_segment("1", 0, 0, 19, 19),
            rect_segment("2", 20, 0, 39, 19),
            rect_segment("3", 0, 20, 19, 39),
            rect_segment("4", 20, 20, 39, 39),
            rect_segment("5", 100, 100, 110, 110),
        ];
        let coloring = SegmentColoring::new(&layers, 5);
        let c = |id: &str| coloring.color(id);
        assert_ne!(c("1"), c("2"));
        assert_ne!(c("1"), c("3"));
        assert_ne!(c("2"), c("4"));
        assert_ne!(c("3"), c("4"));
        // Diagonal rooms are not in line of sight, so two colours are enough.
        assert_eq!(c("1"), c("4"));
        assert_eq!(c("2"), c("3"));
        assert!(layers.iter().all(|l| c(&segment_id(l).unwrap()) < 2));
        assert_eq!(c("unknown"), 0);
    }

    #[test]
    fn a_ring_of_rooms_around_a_hub_needs_more_colours() {
        // Hub "h" touches a, b, c; a-b and b-c touch each other as well.
        let layers = vec![
            rect_segment("h", 0, 20, 59, 39),
            rect_segment("a", 0, 0, 19, 19),
            rect_segment("b", 20, 0, 39, 19),
            rect_segment("c", 40, 0, 59, 19),
        ];
        let coloring = SegmentColoring::new(&layers, 5);
        let c = |id: &str| coloring.color(id);
        // The hub has the most neighbours and is coloured first.
        assert_eq!(c("h"), 0);
        for (x, y) in [("h", "a"), ("h", "b"), ("h", "c"), ("a", "b"), ("b", "c")] {
            assert_ne!(c(x), c(y), "{x} vs {y}");
        }
        assert!(["a", "b", "c"].iter().all(|id| c(id) <= 2));
    }

    #[test]
    fn no_segments_or_odd_pixel_sizes_do_not_break() {
        assert_eq!(SegmentColoring::new(&[], 5), SegmentColoring::default());
        let layers = vec![rect_segment("1", 0, 0, 3, 3)];
        // A pixel size above 30cm would make the original's step zero.
        assert_eq!(SegmentColoring::new(&layers, 50).color("1"), 0);
        assert_eq!(SegmentColoring::new(&layers, 0).color("1"), 0);
    }
}
