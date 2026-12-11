//! Turns the map's pixel layers into one RGBA image plus a lookup table that
//! tells which segment a pixel belongs to (the original's `PROCESS_LAYERS`).

use super::colors::{segment_id, MapColors, Rgb, SegmentColoring};
use valetudo_types::map::{material, LayerType, MapLayer};
use valetudo_types::Json;

/// The rendered layers. `left`/`top` say where the image sits in the map's
/// pixel grid.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Rasterised {
    /// RGBA, `width * height * 4` bytes; untouched pixels are transparent.
    pub pixels: Vec<u8>,
    pub width: usize,
    pub height: usize,
    pub left: i64,
    pub top: i64,
    /// Per pixel: 0, or the 1-based index into `segment_ids`.
    pub segment_lookup: Vec<u8>,
    pub segment_ids: Vec<String>,
}

impl Rasterised {
    /// The segment at a point given in map pixels.
    pub fn intersecting_segment(&self, x: f64, y: f64) -> Option<&str> {
        let (left, top) = (self.left as f64, self.top as f64);
        if x < left || y < top || x > left + self.width as f64 || y > top + self.height as f64 {
            return None;
        }
        let col = (x + 0.5).floor() as i64 - self.left;
        let row = (y + 0.5).floor() as i64 - self.top;
        if col < 0 || row < 0 || col as usize >= self.width {
            return None;
        }
        let id = *self
            .segment_lookup
            .get(row as usize * self.width + col as usize)?;
        self.segment_ids
            .get((id as usize).checked_sub(1)?)
            .map(String::as_str)
    }
}

/// The pixel bounding box of all layers, from their `dimensions`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Bounds {
    pub min_x: i64,
    pub min_y: i64,
    pub max_x: i64,
    pub max_y: i64,
}

impl Bounds {
    pub fn of(layers: &[MapLayer]) -> Option<Self> {
        let mut layers = layers.iter().map(|l| l.dimensions);
        let first = layers.next()?;
        let mut b = Self {
            min_x: first.x.min,
            min_y: first.y.min,
            max_x: first.x.max,
            max_y: first.y.max,
        };
        for d in layers {
            b.min_x = b.min_x.min(d.x.min);
            b.min_y = b.min_y.min(d.y.min);
            b.max_x = b.max_x.max(d.x.max);
            b.max_y = b.max_y.max(d.y.max);
        }
        (b.min_x <= b.max_x && b.min_y <= b.max_y).then_some(b)
    }

    pub fn width(&self) -> usize {
        (self.max_x - self.min_x + 1) as usize
    }

    pub fn height(&self) -> usize {
        (self.max_y - self.min_y + 1) as usize
    }
}

/// Floor material patterns: `true` means "paint this pixel in the accent colour".
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pattern {
    Solid,
    Tile,
    Chevron,
    PlankHorizontal,
    PlankVertical,
    Carpet,
    CarpetLowPile,
    CarpetHighPile,
    /// A question mark, for materials this frontend does not know.
    Unknown,
}

const HIGH_PILE: [[u8; 8]; 8] = [
    [1, 0, 0, 0, 0, 0, 1, 0],
    [0, 1, 0, 0, 0, 0, 0, 1],
    [0, 0, 0, 1, 1, 0, 0, 0],
    [0, 0, 0, 0, 0, 0, 0, 0],
    [0, 0, 1, 0, 0, 0, 1, 0],
    [0, 1, 0, 0, 0, 1, 0, 0],
    [0, 0, 0, 0, 0, 0, 0, 0],
    [0, 0, 0, 1, 1, 0, 0, 0],
];

const QUESTION_MARK: [[u8; 9]; 11] = [
    [0, 0, 0, 0, 0, 0, 0, 0, 0],
    [0, 0, 0, 0, 0, 0, 0, 0, 0],
    [0, 0, 0, 1, 1, 1, 0, 0, 0],
    [0, 0, 1, 0, 0, 0, 1, 0, 0],
    [0, 0, 0, 0, 0, 0, 1, 0, 0],
    [0, 0, 0, 0, 1, 1, 0, 0, 0],
    [0, 0, 0, 0, 1, 0, 0, 0, 0],
    [0, 0, 0, 0, 0, 0, 0, 0, 0],
    [0, 0, 0, 0, 1, 0, 0, 0, 0],
    [0, 0, 0, 0, 0, 0, 0, 0, 0],
    [0, 0, 0, 0, 0, 0, 0, 0, 0],
];

impl Pattern {
    pub fn for_material(name: Option<&str>) -> Self {
        match name {
            None | Some("") | Some(material::GENERIC) => Self::Solid,
            Some(material::TILE) => Self::Tile,
            Some(material::WOOD) => Self::Chevron,
            Some(material::WOOD_HORIZONTAL) => Self::PlankHorizontal,
            Some(material::WOOD_VERTICAL) => Self::PlankVertical,
            Some(material::CARPET) => Self::Carpet,
            Some(material::CARPET_LOW) => Self::CarpetLowPile,
            Some(material::CARPET_HIGH) => Self::CarpetHighPile,
            Some(_) => Self::Unknown,
        }
    }

    /// Whether the pixel at map position `x`/`y` takes the accent colour.
    pub fn is_accent(self, x: i64, y: i64) -> bool {
        // Table lookups mirror JS indexing: a negative index finds nothing.
        fn lookup<const W: usize, const H: usize>(table: &[[u8; W]; H], x: i64, y: i64) -> bool {
            let (lx, ly) = (x % W as i64, y % H as i64);
            lx >= 0 && ly >= 0 && table[ly as usize][lx as usize] == 1
        }
        fn plank(main: i64, cross: i64) -> bool {
            const WIDTH: i64 = 5;
            const LENGTH: i64 = 24;
            if main % WIDTH == 0 {
                return true;
            }
            let joint = if main.div_euclid(WIDTH) % 2 == 0 {
                0
            } else {
                LENGTH / 2
            };
            cross % LENGTH == joint
        }
        match self {
            Self::Solid => false,
            Self::Tile => x % 6 == 0 || y % 6 == 0,
            Self::Chevron => {
                let zig = x.div_euclid(8) % 2 == 0;
                (if zig { x + y } else { x - y }) % 4 == 0
            }
            Self::PlankHorizontal => plank(y, x),
            Self::PlankVertical => plank(x, y),
            Self::Carpet => (x.div_euclid(2) + y) % 2 == 0,
            Self::CarpetLowPile => (x % 4 == 0 && y % 4 == 0) || (x % 4 == 2 && y % 4 == 2),
            Self::CarpetHighPile => lookup(&HIGH_PILE, x, y),
            Self::Unknown => lookup(&QUESTION_MARK, x, y),
        }
    }
}

/// Layers are painted floor first, then segments, then walls.
fn draw_order(type_: LayerType) -> u8 {
    match type_ {
        LayerType::Floor => 14,
        LayerType::Segment => 15,
        LayerType::Wall => 16,
    }
}

/// Renders all layers. While `selected_segment_ids` is not empty, everything
/// but the selected segments is dimmed.
pub fn process_layers(
    layers: &[MapLayer],
    pixel_size: i64,
    dark: bool,
    selected_segment_ids: &[String],
) -> Rasterised {
    let Some(bounds) = Bounds::of(layers) else {
        return Rasterised::default();
    };
    let (width, height) = (bounds.width(), bounds.height());
    let mut out = Rasterised {
        pixels: vec![0; width * height * 4],
        width,
        height,
        left: bounds.min_x,
        top: bounds.min_y,
        segment_lookup: vec![0; width * height],
        segment_ids: Vec::new(),
    };

    let palette = MapColors::for_mode(dark);
    let coloring = SegmentColoring::new(layers, pixel_size);
    let nothing_selected = selected_segment_ids.is_empty();

    let mut sorted: Vec<&MapLayer> = layers.iter().collect();
    sorted.sort_by_key(|l| draw_order(l.type_));

    for layer in sorted {
        let id = segment_id(layer);
        let highlighted = match layer.type_ {
            LayerType::Segment => {
                nothing_selected
                    || selected_segment_ids
                        .iter()
                        .any(|s| Some(s) == id.as_ref() || (id.is_none() && s.is_empty()))
            }
            _ => nothing_selected,
        };
        let (base, accent) = if highlighted {
            (&palette.colors, &palette.accent)
        } else {
            (&palette.background, &palette.background_accent)
        };
        let (color, accent_color) = match layer.type_ {
            LayerType::Floor => (base.floor, accent.floor),
            LayerType::Wall => (base.wall, accent.wall),
            LayerType::Segment => {
                let color_id = coloring.color(id.as_deref().unwrap_or(""));
                (base.segment(color_id), accent.segment(color_id))
            }
        };

        let lookup_id = match id {
            Some(id) if !id.is_empty() => {
                out.segment_ids.push(id);
                out.segment_ids.len().min(255) as u8
            }
            _ => 0,
        };
        let pattern = Pattern::for_material(layer.meta_data.get("material").and_then(Json::as_str));

        for run in layer.compressed_pixels.as_chunks::<3>().0 {
            let (x_start, y, count) = (run[0], run[1], run[2]);
            // Clip to the declared dimensions; a consistent map never needs it.
            if y < bounds.min_y || y > bounds.max_y {
                continue;
            }
            let from = x_start.max(bounds.min_x);
            let to = (x_start + count).min(bounds.max_x + 1);
            if from >= to {
                continue;
            }
            let offset = (y - bounds.min_y) as usize * width + (from - bounds.min_x) as usize;
            let len = (to - from) as usize;
            out.segment_lookup[offset..offset + len].fill(lookup_id);
            let rgba = &mut out.pixels[offset * 4..(offset + len) * 4];
            for (i, px) in rgba.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                let c: Rgb = if pattern != Pattern::Solid && pattern.is_accent(from + i as i64, y) {
                    accent_color
                } else {
                    color
                };
                *px = [c.r, c.g, c.b, 255];
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::super::colors::tests::rect_segment;
    use super::*;
    use valetudo_types::MetaData;

    fn layer(type_: LayerType, pixels: &[i64]) -> MapLayer {
        MapLayer::new(type_, pixels, MetaData::new()).unwrap()
    }

    fn pixel(r: &Rasterised, x: i64, y: i64) -> [u8; 4] {
        let o = ((y - r.top) as usize * r.width + (x - r.left) as usize) * 4;
        [
            r.pixels[o],
            r.pixels[o + 1],
            r.pixels[o + 2],
            r.pixels[o + 3],
        ]
    }

    #[test]
    fn empty_map_renders_nothing() {
        assert_eq!(process_layers(&[], 5, false, &[]), Rasterised::default());
        assert_eq!(Rasterised::default().intersecting_segment(0.0, 0.0), None);
    }

    #[test]
    fn layers_are_painted_in_order_and_offset_by_their_bounds() {
        // Listed wall first: the wall must still end up on top of the floor.
        let layers = vec![
            layer(LayerType::Wall, &[11, 20]),
            layer(LayerType::Floor, &[10, 20, 11, 20, 12, 20, 12, 21]),
        ];
        let r = process_layers(&layers, 5, false, &[]);
        assert_eq!((r.left, r.top, r.width, r.height), (10, 20, 3, 2));
        assert_eq!(pixel(&r, 10, 20), [0, 0x76, 0xff, 255]);
        assert_eq!(pixel(&r, 11, 20), [0x33, 0x33, 0x33, 255]);
        assert_eq!(pixel(&r, 12, 21), [0, 0x76, 0xff, 255]);
        // Nothing was drawn here.
        assert_eq!(pixel(&r, 10, 21), [0, 0, 0, 0]);
        assert!(r.segment_ids.is_empty());
    }

    #[test]
    fn segments_get_colours_lookup_ids_and_dimming() {
        let layers = vec![
            rect_segment("7", 0, 0, 9, 9),
            rect_segment("9", 10, 0, 19, 9),
        ];
        let palette = MapColors::for_mode(false);
        let r = process_layers(&layers, 5, false, &[]);
        let (c7, c9) = (pixel(&r, 0, 0), pixel(&r, 19, 9));
        assert_ne!(c7, c9);
        let s = palette.colors.segments;
        assert_eq!(c7, [s[0].r, s[0].g, s[0].b, 255]);
        assert_eq!(c9, [s[1].r, s[1].g, s[1].b, 255]);
        assert_eq!(r.intersecting_segment(3.2, 4.4), Some("7"));
        assert_eq!(r.intersecting_segment(15.0, 2.0), Some("9"));
        assert_eq!(r.intersecting_segment(-1.0, 2.0), None);
        assert_eq!(r.intersecting_segment(500.0, 2.0), None);

        // With "9" selected, "7" falls back to the background colours.
        let r = process_layers(&layers, 5, false, &["9".to_owned()]);
        let b = palette.background.segments[0];
        assert_eq!(pixel(&r, 0, 0), [b.r, b.g, b.b, 255]);
        assert_eq!(pixel(&r, 19, 9), c9);
    }

    #[test]
    fn materials_use_the_accent_colour() {
        let mut tiled = rect_segment("1", 0, 0, 11, 11);
        tiled
            .meta_data
            .insert("material".into(), Json::String("tile".into()));
        let palette = MapColors::for_mode(true);
        let r = process_layers(&[tiled], 5, true, &[]);
        let (base, accent) = (palette.colors.segments[0], palette.accent.segments[0]);
        assert_eq!(pixel(&r, 6, 3), [accent.r, accent.g, accent.b, 255]);
        assert_eq!(pixel(&r, 3, 3), [base.r, base.g, base.b, 255]);
    }

    #[test]
    fn patterns_match_the_original_formulas() {
        assert_eq!(Pattern::for_material(None), Pattern::Solid);
        assert_eq!(Pattern::for_material(Some("generic")), Pattern::Solid);
        assert_eq!(Pattern::for_material(Some("marble")), Pattern::Unknown);
        assert!(!Pattern::Solid.is_accent(0, 0));
        assert!(Pattern::Tile.is_accent(12, 5) && !Pattern::Tile.is_accent(1, 5));
        // Planks: every fifth line, joints alternating between 0 and 12.
        assert!(Pattern::PlankVertical.is_accent(5, 3));
        assert!(
            Pattern::PlankVertical.is_accent(1, 24) && !Pattern::PlankVertical.is_accent(1, 12)
        );
        assert!(
            Pattern::PlankVertical.is_accent(6, 12) && !Pattern::PlankVertical.is_accent(6, 24)
        );
        assert!(Pattern::PlankHorizontal.is_accent(3, 5));
        assert!(Pattern::PlankHorizontal.is_accent(12, 6));
        // Chevron: x+y in even 8-wide sections, x-y in odd ones.
        assert!(Pattern::Chevron.is_accent(1, 3) && !Pattern::Chevron.is_accent(1, 2));
        assert!(Pattern::Chevron.is_accent(9, 5) && !Pattern::Chevron.is_accent(9, 3));
        assert!(Pattern::Carpet.is_accent(0, 0) && !Pattern::Carpet.is_accent(2, 0));
        assert!(Pattern::CarpetLowPile.is_accent(2, 6) && !Pattern::CarpetLowPile.is_accent(2, 4));
        assert!(
            Pattern::CarpetHighPile.is_accent(8, 8) && !Pattern::CarpetHighPile.is_accent(3, 3)
        );
        assert!(Pattern::Unknown.is_accent(4, 8) && !Pattern::Unknown.is_accent(0, 0));
    }
}
