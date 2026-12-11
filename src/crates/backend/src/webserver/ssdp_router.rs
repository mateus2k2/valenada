//! `/_ssdp`: the UPnP device description the SSDP responder points clients at.

use super::AppState;
use crate::{log_debug, tools};
use axum::extract::{ConnectInfo, State};
use axum::http::{header, HeaderMap, HeaderValue};
use axum::response::Response;
use axum::routing::get;
use axum::Router;
use std::net::SocketAddr;

/// Escapes `<`, `>`, `&` and `"` for XML. As in the original's XML writer, a
/// character that already starts something looking like an entity (word
/// characters or `#`, then `;`) is left alone.
pub fn escape_xml(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for (i, c) in text.char_indices() {
        let entity = match c {
            '<' => "&lt;",
            '>' => "&gt;",
            '&' => "&amp;",
            '"' => "&quot;",
            _ => {
                out.push(c);
                continue;
            }
        };
        let rest = text[i + c.len_utf8()..]
            .trim_start_matches(|n: char| n.is_ascii_alphanumeric() || n == '_' || n == '#');
        if rest.starts_with(';') {
            out.push(c);
        } else {
            out.push_str(entity);
        }
    }
    out
}

/// The host part of a `Host` header: without the port, IPv6 brackets kept.
pub fn hostname(host: &str) -> &str {
    let offset = if host.starts_with('[') {
        host.find(']').map_or(0, |i| i + 1)
    } else {
        0
    };
    match host[offset..].find(':') {
        Some(i) => &host[..offset + i],
        None => host,
    }
}

/// The UPnP "Basic Device" description of this robot.
pub fn device_description(
    friendly_name: &str,
    manufacturer: &str,
    model_name: &str,
    address: &str,
) -> String {
    let device = [
        (
            "deviceType",
            "urn:schemas-upnp-org:device:Basic:1".to_string(),
        ),
        ("friendlyName", friendly_name.to_string()),
        ("manufacturer", manufacturer.to_string()),
        ("manufacturerURL", "https://valetudo.cloud".to_string()),
        ("modelDescription", "Valetudo-enabled robot".to_string()),
        ("modelName", model_name.to_string()),
        (
            "modelNumber",
            format!("{} (Valetudo)", tools::valetudo_version()),
        ),
        ("modelURL", "https://valetudo.cloud".to_string()),
        ("UDN", format!("uuid:{}", tools::system_id())),
        ("presentationURL", format!("http://{address}")),
    ];
    let mut xml = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <root xmlns=\"urn:schemas-upnp-org:device-1-0\">\n  \
         <specVersion>\n    <major>1</major>\n    <minor>0</minor>\n  </specVersion>\n  \
         <device>\n",
    );
    for (tag, value) in device {
        xml.push_str(&format!("    <{tag}>{}</{tag}>\n", escape_xml(&value)));
    }
    xml.push_str("  </device>\n</root>");
    xml
}

pub fn router(app: AppState) -> Router {
    Router::new()
        .route(
            "/valetudo.xml",
            get(
                |State(app): State<AppState>,
                 ConnectInfo(from): ConnectInfo<SocketAddr>,
                 headers: HeaderMap| async move {
                    log_debug!(
                        "SSDP: Received device description request from {}",
                        from.ip()
                    );
                    let host = headers
                        .get(header::HOST)
                        .and_then(|h| h.to_str().ok())
                        .map_or("undefined", hostname);
                    let mut res = Response::new(axum::body::Body::from(device_description(
                        &app.services.valetudo_helper.friendly_name(),
                        &app.robot.manufacturer(),
                        &app.robot.model_name(),
                        host,
                    )));
                    res.headers_mut().insert(
                        header::CONTENT_TYPE,
                        HeaderValue::from_static("text/xml; charset=utf-8"),
                    );
                    res
                },
            ),
        )
        .with_state(app)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn xml_special_characters_are_escaped_once() {
        // The same input through the original's jstoxml gives this output.
        assert_eq!(
            escape_xml("A & B <c> \"d\" 'e' &amp;"),
            "A &amp; B &lt;c&gt; &quot;d&quot; 'e' &amp;"
        );
        assert_eq!(escape_xml("&#38; &x"), "&#38; &amp;x");
        assert_eq!(escape_xml("<a_1;"), "<a_1;");
        assert_eq!(escape_xml("Grüße"), "Grüße");
    }

    #[test]
    fn host_header_loses_its_port() {
        assert_eq!(hostname("192.168.1.7:8080"), "192.168.1.7");
        assert_eq!(hostname("valetudo.local"), "valetudo.local");
        assert_eq!(hostname("[::1]:80"), "[::1]");
        assert_eq!(hostname("[fe80::1]"), "[fe80::1]");
    }

    #[test]
    fn description_matches_the_original_layout() {
        let xml = device_description("Robo & Co", "Valetudo", "MockValetudoRobot", "[::1]");
        let expected = format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
<root xmlns=\"urn:schemas-upnp-org:device-1-0\">\n\
\x20 <specVersion>\n\
\x20   <major>1</major>\n\
\x20   <minor>0</minor>\n\
\x20 </specVersion>\n\
\x20 <device>\n\
\x20   <deviceType>urn:schemas-upnp-org:device:Basic:1</deviceType>\n\
\x20   <friendlyName>Robo &amp; Co</friendlyName>\n\
\x20   <manufacturer>Valetudo</manufacturer>\n\
\x20   <manufacturerURL>https://valetudo.cloud</manufacturerURL>\n\
\x20   <modelDescription>Valetudo-enabled robot</modelDescription>\n\
\x20   <modelName>MockValetudoRobot</modelName>\n\
\x20   <modelNumber>{} (Valetudo)</modelNumber>\n\
\x20   <modelURL>https://valetudo.cloud</modelURL>\n\
\x20   <UDN>uuid:{}</UDN>\n\
\x20   <presentationURL>http://[::1]</presentationURL>\n\
\x20 </device>\n\
</root>",
            tools::valetudo_version(),
            tools::system_id()
        );
        assert_eq!(xml, expected);
    }
}
