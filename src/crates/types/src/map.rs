//! The Valetudo map: pixel layers plus point/line/path/polygon entities.

use crate::state::string_enum;
use crate::{Json, MetaData};
use serde::{Deserialize, Serialize};

string_enum!(LayerType { Floor => "floor", Wall => "wall", Segment => "segment" });

/// Floor materials (`MapLayer.MATERIAL`).
pub mod material {
    pub const GENERIC: &str = "generic";
    pub const TILE: &str = "tile";
    pub const WOOD: &str = "wood";
    pub const WOOD_HORIZONTAL: &str = "wood_horizontal";
    pub const WOOD_VERTICAL: &str = "wood_vertical";
    pub const CARPET: &str = "carpet";
    pub const CARPET_LOW: &str = "carpet_low";
    pub const CARPET_HIGH: &str = "carpet_high";
}

/// Entity types, grouped by entity class as in the original.
pub mod entity_type {
    pub const CHARGER_LOCATION: &str = "charger_location";
    pub const ROBOT_POSITION: &str = "robot_position";
    pub const GO_TO_TARGET: &str = "go_to_target";
    pub const OBSTACLE: &str = "obstacle";
    pub const VIRTUAL_WALL: &str = "virtual_wall";
    pub const THRESHOLD: &str = "threshold";
    pub const CURTAIN: &str = "curtain";
    pub const PATH: &str = "path";
    pub const PREDICTED_PATH: &str = "predicted_path";
    pub const ACTIVE_ZONE: &str = "active_zone";
    pub const NO_GO_AREA: &str = "no_go_area";
    pub const NO_MOP_AREA: &str = "no_mop_area";
    pub const CARPET: &str = "carpet";
    pub const RAMP: &str = "ramp";
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MapError(pub String);

impl std::fmt::Display for MapError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for MapError {}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct AxisDimensions {
    pub min: i64,
    pub max: i64,
    pub mid: i64,
    pub avg: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct LayerDimensions {
    pub x: AxisDimensions,
    pub y: AxisDimensions,
    #[serde(rename = "pixelCount")]
    pub pixel_count: u64,
}

/// A layer of pixels. Pixels are kept run-length compressed as
/// `[xStart, y, count, ...]`; `pixels` is always empty on the wire.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "__class", rename = "MapLayer")]
pub struct MapLayer {
    #[serde(rename = "metaData", default)]
    pub meta_data: MetaData,
    #[serde(rename = "type")]
    pub type_: LayerType,
    #[serde(default)]
    pub pixels: Vec<i64>,
    pub dimensions: LayerDimensions,
    #[serde(rename = "compressedPixels")]
    pub compressed_pixels: Vec<i64>,
}

/// JavaScript's `Math.round`: halves round towards positive infinity.
fn js_round(v: f64) -> i64 {
    (v + 0.5).floor() as i64
}

impl MapLayer {
    /// Builds a layer from a flat `[x0, y0, x1, y1, ...]` pixel list.
    pub fn new(type_: LayerType, pixels: &[i64], meta_data: MetaData) -> Result<Self, MapError> {
        if pixels.is_empty() || !pixels.len().is_multiple_of(2) {
            return Err(MapError(format!(
                "Invalid pixels array. Pixel count: {}",
                pixels.len()
            )));
        }
        Ok(Self {
            meta_data,
            type_,
            pixels: Vec::new(),
            dimensions: Self::calculate_dimensions(pixels),
            compressed_pixels: Self::compress_pixels(pixels),
        })
    }

    fn calculate_dimensions(pixels: &[i64]) -> LayerDimensions {
        let (mut sx, mut sy) = (0i64, 0i64);
        let (mut xmin, mut xmax, mut ymin, mut ymax) = (i64::MAX, i64::MIN, i64::MAX, i64::MIN);
        for p in pixels.as_chunks::<2>().0 {
            sx += p[0];
            sy += p[1];
            xmin = xmin.min(p[0]);
            xmax = xmax.max(p[0]);
            ymin = ymin.min(p[1]);
            ymax = ymax.max(p[1]);
        }
        let n = (pixels.len() / 2) as f64;
        LayerDimensions {
            x: AxisDimensions {
                min: xmin,
                max: xmax,
                mid: js_round((xmax + xmin) as f64 / 2.0),
                avg: js_round(sx as f64 / n),
            },
            y: AxisDimensions {
                min: ymin,
                max: ymax,
                mid: js_round((ymax + ymin) as f64 / 2.0),
                avg: js_round(sy as f64 / n),
            },
            pixel_count: (pixels.len() / 2) as u64,
        }
    }

    /// Run-length compresses pixels the way the original does: a run continues
    /// while `y` is unchanged and `x` does not jump past the end of the run
    /// (a repeated start pixel does not grow it).
    fn compress_pixels(pixels: &[i64]) -> Vec<i64> {
        let mut out = Vec::new();
        let mut block: Option<(i64, i64, i64)> = None; // xStart, y, count
        for p in pixels.as_chunks::<2>().0 {
            let (x, y) = (p[0], p[1]);
            match &mut block {
                Some((xs, by, count)) if y == *by && x <= *xs + *count => {
                    if x != *xs {
                        *count += 1;
                    }
                }
                _ => {
                    if let Some((xs, by, count)) = block {
                        out.extend([xs, by, count]);
                    }
                    block = Some((x, y, 1));
                }
            }
        }
        if let Some((xs, by, count)) = block {
            out.extend([xs, by, count]);
        }
        out
    }

    pub fn decompress_pixels(compressed: &[i64]) -> Vec<i64> {
        let mut out = Vec::new();
        for c in compressed.as_chunks::<3>().0 {
            for j in 0..c[2] {
                out.push(c[0] + j);
                out.push(c[1]);
            }
        }
        out
    }
}

/// A map entity. All four classes share one shape and differ in `__class`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MapEntity {
    #[serde(rename = "__class")]
    pub class: EntityClass,
    #[serde(rename = "metaData", default)]
    pub meta_data: MetaData,
    pub points: Vec<i64>,
    #[serde(rename = "type")]
    pub type_: String,
}

string_enum!(EntityClass {
    Point => "PointMapEntity",
    Line => "LineMapEntity",
    Path => "PathMapEntity",
    Polygon => "PolygonMapEntity",
});

impl MapEntity {
    pub fn new(
        class: EntityClass,
        type_: impl Into<String>,
        points: Vec<i64>,
        meta_data: MetaData,
    ) -> Result<Self, MapError> {
        if points.is_empty() || !points.len().is_multiple_of(2) {
            return Err(MapError("Invalid points array".into()));
        }
        if class == EntityClass::Point && points.len() != 2 {
            return Err(MapError("Coordinate count mismatch".into()));
        }
        Ok(Self {
            class,
            meta_data,
            points,
            type_: type_.into(),
        })
    }
    pub fn point(type_: &str, x: i64, y: i64) -> Self {
        Self {
            class: EntityClass::Point,
            meta_data: MetaData::new(),
            points: vec![x, y],
            type_: type_.into(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct MapSize {
    pub x: i64,
    pub y: i64,
}

/// A map segment as listed by the segmentation capability.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "__class", rename = "ValetudoMapSegment")]
pub struct ValetudoMapSegment {
    #[serde(rename = "metaData", default)]
    pub meta_data: MetaData,
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub material: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "__class", rename = "ValetudoMap")]
pub struct ValetudoMap {
    /// Holds `version`, `nonce` and `totalLayerArea` besides caller-supplied keys.
    #[serde(rename = "metaData", default)]
    pub meta_data: MetaData,
    pub size: MapSize,
    #[serde(rename = "pixelSize")]
    pub pixel_size: i64,
    pub layers: Vec<MapLayer>,
    pub entities: Vec<MapEntity>,
}

impl ValetudoMap {
    /// Builds a map. `nonce` identifies this instance (the backend passes a
    /// fresh UUID); each layer's `metaData.area` and the total are computed.
    pub fn new(
        mut meta_data: MetaData,
        size: MapSize,
        pixel_size: i64,
        layers: Vec<MapLayer>,
        entities: Vec<MapEntity>,
        nonce: String,
    ) -> Self {
        meta_data.insert("version".into(), 2.into());
        meta_data.insert("nonce".into(), nonce.into());
        meta_data.insert("totalLayerArea".into(), 0.into());
        let mut map = Self {
            meta_data,
            size,
            pixel_size,
            layers: Vec::new(),
            entities,
        };
        for layer in layers {
            map.add_layer(layer);
        }
        map
    }

    pub fn add_layer(&mut self, mut layer: MapLayer) {
        let area = layer.dimensions.pixel_count as i64 * self.pixel_size * self.pixel_size;
        layer.meta_data.insert("area".into(), area.into());
        let total = self.total_layer_area() + area;
        self.meta_data.insert("totalLayerArea".into(), total.into());
        self.layers.push(layer);
    }

    pub fn total_layer_area(&self) -> i64 {
        self.meta_data
            .get("totalLayerArea")
            .and_then(Json::as_i64)
            .unwrap_or(0)
    }

    pub fn nonce(&self) -> Option<&str> {
        self.meta_data.get("nonce").and_then(Json::as_str)
    }

    pub fn segments(&self) -> Vec<ValetudoMapSegment> {
        self.layers
            .iter()
            .filter(|l| l.type_ == LayerType::Segment)
            .map(|l| ValetudoMapSegment {
                meta_data: MetaData::new(),
                id: match l.meta_data.get("segmentId") {
                    Some(Json::String(s)) => s.clone(),
                    Some(Json::Number(n)) => n.to_string(),
                    _ => String::new(),
                },
                name: l
                    .meta_data
                    .get("name")
                    .and_then(Json::as_str)
                    .map(str::to_owned),
                material: l
                    .meta_data
                    .get("material")
                    .and_then(Json::as_str)
                    .map(str::to_owned),
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compresses_runs_and_round_trips() {
        let pixels = [1, 1, 2, 1, 3, 1, 7, 1, 1, 2];
        let layer = MapLayer::new(LayerType::Floor, &pixels, MetaData::new()).unwrap();
        assert_eq!(layer.compressed_pixels, vec![1, 1, 3, 7, 1, 1, 1, 2, 1]);
        assert_eq!(
            MapLayer::decompress_pixels(&layer.compressed_pixels),
            pixels
        );
        assert_eq!(layer.dimensions.pixel_count, 5);
        assert_eq!(
            layer.dimensions.x,
            AxisDimensions {
                min: 1,
                max: 7,
                mid: 4,
                avg: 3
            }
        );
    }

    #[test]
    fn rejects_bad_input() {
        assert!(MapLayer::new(LayerType::Floor, &[], MetaData::new()).is_err());
        assert!(MapLayer::new(LayerType::Floor, &[1], MetaData::new()).is_err());
        assert!(
            MapEntity::new(EntityClass::Point, "x", vec![1, 2, 3, 4], MetaData::new()).is_err()
        );
    }

    #[test]
    fn map_accumulates_area() {
        let l = MapLayer::new(LayerType::Floor, &[0, 0, 1, 0], MetaData::new()).unwrap();
        let m = ValetudoMap::new(
            MetaData::new(),
            MapSize { x: 10, y: 10 },
            5,
            vec![l],
            vec![],
            "n".into(),
        );
        assert_eq!(m.total_layer_area(), 50);
        let s = serde_json::to_string(&m).unwrap();
        assert!(s.starts_with(r#"{"__class":"ValetudoMap","metaData":{"version":2,"nonce":"n","totalLayerArea":50},"size""#), "{s}");
    }
}
