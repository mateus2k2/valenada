//! The camera views without the browser: what to show, the placeholder
//! picture and image addresses (`robot/Duststream.tsx`,
//! `components/ObstacleImage.tsx`, `components/res/ValetudogPlaceholder.ts`).

use crate::api::types::{DuststreamingConfiguration, DuststreamingProperties};

/// What the camera page shows inside its frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CameraContent {
    /// The live video.
    Video,
    /// The placeholder picture: streaming is switched off or not installed.
    Placeholder,
}

/// The frame's content; `None` while the properties are not known, in which
/// case the original shows nothing at all.
pub fn camera_content(
    properties: Option<&DuststreamingProperties>,
    configuration: Option<&DuststreamingConfiguration>,
) -> Option<CameraContent> {
    let properties = properties?;
    let enabled = configuration.is_some_and(|c| c.enabled);
    Some(if enabled && properties.duststreamer_installed {
        CameraContent::Video
    } else {
        CameraContent::Placeholder
    })
}

/// Whether pages other than the camera page embed the camera (manual
/// control): only while streaming is switched on.
pub fn embeds_camera(
    properties: Option<&DuststreamingProperties>,
    configuration: Option<&DuststreamingConfiguration>,
) -> bool {
    properties.is_some() && configuration.is_some_and(|c| c.enabled)
}

/// Path (below the API base) of the picture taken of an obstacle.
pub fn obstacle_image_path(id: &str) -> String {
    format!(
        "/robot/capabilities/ObstacleImagesCapability/img/{}",
        encode_uri_component(id)
    )
}

/// The inside of the placeholder picture (Valetudo's confused pixel dog).
const PLACEHOLDER_BODY: &str = include_str!("../../assets/valetudog_placeholder_body.svg");
const PLACEHOLDER_WIDTH: f64 = 56.0;
const PLACEHOLDER_HEIGHT: f64 = 50.0;

/// The placeholder as an SVG document of the given size: the dog, at four
/// times its pixel size, in the middle.
pub fn placeholder_svg(width: u32, height: u32) -> String {
    let (view_width, view_height) = (f64::from(width) / 4.0, f64::from(height) / 4.0);
    let x = -(view_width - PLACEHOLDER_WIDTH) / 2.0;
    let y = -(view_height - PLACEHOLDER_HEIGHT) / 2.0;
    format!(
        "<svg width=\"{width}\" height=\"{height}\" viewBox=\"{x} {y} {view_width} {view_height}\" \
         shape-rendering=\"crispEdges\" xmlns=\"http://www.w3.org/2000/svg\">{PLACEHOLDER_BODY}</svg>"
    )
}

/// The placeholder as a `data:` URL for an `<img>`.
pub fn placeholder_data_url(width: u32, height: u32) -> String {
    format!(
        "data:image/svg+xml,{}",
        encode_uri_component(&placeholder_svg(width, height))
    )
}

/// JavaScript's `encodeURIComponent`.
pub fn encode_uri_component(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&byte) {
            out.push(char::from(byte));
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn properties(installed: bool) -> DuststreamingProperties {
        DuststreamingProperties {
            width: 640,
            height: 480,
            duststreamer_installed: installed,
        }
    }

    #[test]
    fn what_the_camera_page_shows() {
        let on = DuststreamingConfiguration { enabled: true };
        let off = DuststreamingConfiguration { enabled: false };
        assert_eq!(camera_content(None, Some(&on)), None);
        assert_eq!(
            camera_content(Some(&properties(true)), Some(&on)),
            Some(CameraContent::Video)
        );
        assert_eq!(
            camera_content(Some(&properties(false)), Some(&on)),
            Some(CameraContent::Placeholder)
        );
        assert_eq!(
            camera_content(Some(&properties(true)), Some(&off)),
            Some(CameraContent::Placeholder)
        );
        assert_eq!(
            camera_content(Some(&properties(true)), None),
            Some(CameraContent::Placeholder)
        );

        assert!(embeds_camera(Some(&properties(false)), Some(&on)));
        assert!(!embeds_camera(Some(&properties(true)), Some(&off)));
        assert!(!embeds_camera(None, Some(&on)));
        assert!(!embeds_camera(Some(&properties(true)), None));
    }

    #[test]
    fn placeholder_is_centred() {
        let svg = placeholder_svg(640, 480);
        assert!(svg.starts_with("<svg width=\"640\" height=\"480\" viewBox=\"-52 -35 160 120\""));
        assert!(svg.ends_with("</svg>"));
        assert!(svg.contains("<path"));
        // Smaller than the dog: it is cropped around its centre.
        assert!(placeholder_svg(160, 120).contains("viewBox=\"8 10 40 30\""));

        let url = placeholder_data_url(640, 480);
        assert!(url.starts_with("data:image/svg+xml,%3Csvg%20width%3D%22640%22"));
        assert!(!url.contains(['<', '"', '#', ' ']));
    }

    #[test]
    fn uri_encoding() {
        assert_eq!(encode_uri_component("a-b_c.d!~*'()"), "a-b_c.d!~*'()");
        assert_eq!(encode_uri_component("a b/c?d=é"), "a%20b%2Fc%3Fd%3D%C3%A9");
        assert_eq!(
            obstacle_image_path("abc/1 2"),
            "/robot/capabilities/ObstacleImagesCapability/img/abc%2F1%202"
        );
    }
}
