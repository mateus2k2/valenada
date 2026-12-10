//! Runs the map pipeline (parse, colour, rasterise, build structures) on real
//! map files: the backend's default map and a robot map from the original's
//! test resources. Skipped when the files are not there.
//!
//! `cargo test --release --test real_maps -- --nocapture` prints timings.

use std::path::{Path, PathBuf};
use std::time::Instant;
use valetudo_frontend::api::types::parse_map;
use valetudo_frontend::map::colors::{segment_id, SegmentColoring};
use valetudo_frontend::map::layers::process_layers;
use valetudo_frontend::map::structures::{build_structures, path_lines, MapStructure};
use valetudo_types::map::{LayerType, ValetudoMap};

fn load(relative: &str) -> Option<(ValetudoMap, f64)> {
    let path: PathBuf = Path::new(env!("CARGO_MANIFEST_DIR")).join(relative);
    let Ok(json) = std::fs::read_to_string(&path) else {
        eprintln!("skipped: {} not found", path.display());
        return None;
    };
    let started = Instant::now();
    let map = parse_map(&json).expect("map parses");
    Some((map, started.elapsed().as_secs_f64() * 1000.0))
}

#[test]
fn default_map() {
    let Some((map, parse_ms)) = load("../backend/res/default_map.json") else {
        return;
    };
    let started = Instant::now();
    let raster = process_layers(&map.layers, map.pixel_size, false, &[]);
    let raster_ms = started.elapsed().as_secs_f64() * 1000.0;
    let started = Instant::now();
    let structures = build_structures(&map, &[], true);
    let structures_ms = started.elapsed().as_secs_f64() * 1000.0;
    println!(
        "default map: parse {parse_ms:.1}ms, rasterise {raster_ms:.1}ms ({}x{}), structures {structures_ms:.2}ms",
        raster.width, raster.height
    );

    let pixels: u64 = map.layers.iter().map(|l| l.dimensions.pixel_count).sum();
    let opaque = raster
        .pixels
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|p| p[3] == 255)
        .count() as u64;
    assert!(opaque > 0 && opaque <= pixels);
    assert_eq!(raster.pixels.len(), raster.width * raster.height * 4);
    assert!(structures
        .iter()
        .any(|s| matches!(s, MapStructure::Robot { .. })));
    assert!(structures
        .iter()
        .any(|s| matches!(s, MapStructure::Charger(_))));
}

#[test]
fn robot_map_with_segments_and_restrictions() {
    let Some((map, _)) = load(
        "../../../Valetudo/backend/test/lib/robots/3irobotix/res/map/viomi_v6_41_virtual_restrictions_and_active_zones.json",
    ) else {
        return;
    };
    let ids: Vec<String> = map
        .layers
        .iter()
        .filter(|l| l.type_ == LayerType::Segment)
        .filter_map(segment_id)
        .collect();
    assert_eq!(ids.len(), 2);

    // The two rooms touch, so they get different colours.
    let coloring = SegmentColoring::new(&map.layers, map.pixel_size);
    assert_ne!(coloring.color(&ids[0]), coloring.color(&ids[1]));

    // Every segment can be found again through the lookup at its own pixels.
    let raster = process_layers(&map.layers, map.pixel_size, true, &ids[..1]);
    for layer in map.layers.iter().filter(|l| l.type_ == LayerType::Segment) {
        let run = &layer.compressed_pixels[..3];
        let found = raster.intersecting_segment(run[0] as f64, run[1] as f64);
        assert_eq!(found.map(str::to_owned), segment_id(layer));
    }

    let structures = build_structures(&map, &ids[..1], true);
    let count = |f: fn(&MapStructure) -> bool| structures.iter().filter(|s| f(s)).count();
    assert_eq!(count(|s| matches!(s, MapStructure::NoGoArea(_))), 2);
    assert_eq!(count(|s| matches!(s, MapStructure::VirtualWall(..))), 2);
    assert_eq!(count(|s| matches!(s, MapStructure::ActiveZone(_))), 2);
    assert_eq!(count(|s| matches!(s, MapStructure::SegmentLabel(_))), 2);
    assert_eq!(
        count(
            |s| matches!(s, MapStructure::SegmentLabel(l) if l.selected && l.top_label.as_deref() == Some("I"))
        ),
        1
    );
    // Drawing order: the robot comes last.
    assert!(matches!(
        structures.last(),
        Some(MapStructure::Robot { .. })
    ));
    assert_eq!(path_lines(&map, "path").len(), 1);
}

/// Timing run on any map: `VALETUDO_TEST_MAP=/path/to/map.json cargo test
/// --release --test real_maps -- --nocapture` (e.g. a dump of
/// `/api/v2/robot/state/map`).
#[test]
fn map_from_environment() {
    let Ok(path) = std::env::var("VALETUDO_TEST_MAP") else {
        return;
    };
    let json = std::fs::read_to_string(&path).expect("map file is readable");
    let started = Instant::now();
    let map = parse_map(&json).expect("map parses");
    let parse_ms = started.elapsed().as_secs_f64() * 1000.0;
    let started = Instant::now();
    let raster = process_layers(&map.layers, map.pixel_size, false, &[]);
    let raster_ms = started.elapsed().as_secs_f64() * 1000.0;
    println!(
        "{path}: {} bytes, parse {parse_ms:.1}ms, rasterise {raster_ms:.1}ms ({}x{})",
        json.len(),
        raster.width,
        raster.height
    );
    assert_eq!(raster.pixels.len(), raster.width * raster.height * 4);
}
