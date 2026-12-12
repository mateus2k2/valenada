//! Routes and navigation menu (the original's routers and the menu tree in
//! `components/ValetudoAppBar.tsx`).
//!
//! Like the original, the app uses hash routes (`#/options/robot`), so the
//! backend only ever serves `/`. The table below is the single place that
//! lists every page; which component renders a route is decided in
//! `app.rs`.

use crate::api::types::Capability;
use crate::icons::Icon;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuKind {
    /// A page listed in the drawer.
    Entry,
    /// A page reached from its parent page; the app bar shows a back arrow.
    SubEntry { parent: &'static str },
    /// A section title in the drawer.
    Subheader,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Requires {
    Nothing,
    AllOf(&'static [Capability]),
    AnyOf(&'static [Capability]),
}

impl Requires {
    pub fn is_met(&self, supported: &[Capability]) -> bool {
        match self {
            Requires::Nothing => true,
            Requires::AllOf(needed) => needed.iter().all(|c| supported.contains(c)),
            Requires::AnyOf(needed) => needed.iter().any(|c| supported.contains(c)),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MenuItem {
    pub kind: MenuKind,
    /// Empty for subheaders.
    pub route: &'static str,
    pub title: &'static str,
    pub icon: Option<Icon>,
    /// Needed for the item to show up in the drawer.
    pub drawer_requires: Requires,
    /// Needed for the route to exist at all; otherwise it leads home.
    pub route_requires: Requires,
}

const fn entry(route: &'static str, title: &'static str, icon: Icon) -> MenuItem {
    MenuItem {
        kind: MenuKind::Entry,
        route,
        title,
        icon: Some(icon),
        drawer_requires: Requires::Nothing,
        route_requires: Requires::Nothing,
    }
}

const fn sub(route: &'static str, title: &'static str, parent: &'static str) -> MenuItem {
    MenuItem {
        kind: MenuKind::SubEntry { parent },
        route,
        title,
        icon: None,
        drawer_requires: Requires::Nothing,
        route_requires: Requires::Nothing,
    }
}

const fn header(title: &'static str) -> MenuItem {
    MenuItem {
        kind: MenuKind::Subheader,
        route: "",
        title,
        icon: None,
        drawer_requires: Requires::Nothing,
        route_requires: Requires::Nothing,
    }
}

impl MenuItem {
    const fn drawer(mut self, requires: Requires) -> Self {
        self.drawer_requires = requires;
        self
    }
    const fn route(mut self, requires: Requires) -> Self {
        self.route_requires = requires;
        self
    }
}

use Capability as C;
const MAP_MANAGEMENT: &str = "/options/map_management";
const CONNECTIVITY: &str = "/options/connectivity";

/// Every page of the app, in drawer order.
pub const MENU: &[MenuItem] = &[
    entry("/", "Home", Icon::Home),
    header("Robot").drawer(Requires::AnyOf(&[
        C::ConsumableMonitoring,
        C::ManualControl,
        C::HighResolutionManualControl,
        C::TotalStatistics,
        C::Duststreaming,
    ])),
    entry("/robot/consumables", "Consumables", Icon::Consumables)
        .drawer(Requires::AllOf(&[C::ConsumableMonitoring])),
    entry(
        "/robot/manual_control",
        "Manual control",
        Icon::ManualControl,
    )
    .drawer(Requires::AnyOf(&[
        C::ManualControl,
        C::HighResolutionManualControl,
    ])),
    entry("/robot/total_statistics", "Statistics", Icon::Statistics)
        .drawer(Requires::AllOf(&[C::TotalStatistics])),
    entry("/robot/camera", "Camera", Icon::Camera)
        .drawer(Requires::AllOf(&[C::Duststreaming]))
        .route(Requires::AllOf(&[C::Duststreaming])),
    header("Options"),
    entry(MAP_MANAGEMENT, "Map Options", Icon::Map).drawer(Requires::AnyOf(&[
        C::PersistentMapControl,
        C::MappingPass,
        C::MapReset,
        C::MapSegmentEdit,
        C::MapSegmentRename,
        C::CombinedVirtualRestrictions,
        C::MapAnnotations,
    ])),
    sub(
        "/options/map_management/segments",
        "Segment Management",
        MAP_MANAGEMENT,
    )
    .route(Requires::AnyOf(&[C::MapSegmentEdit, C::MapSegmentRename])),
    sub(
        "/options/map_management/virtual_restrictions",
        "Virtual Restriction Management",
        MAP_MANAGEMENT,
    )
    .route(Requires::AllOf(&[C::CombinedVirtualRestrictions])),
    sub(
        "/options/map_management/annotations",
        "Map Annotations",
        MAP_MANAGEMENT,
    )
    .route(Requires::AllOf(&[C::MapAnnotations])),
    sub("/options/map_management/saved_maps", "Saved Maps", MAP_MANAGEMENT),
    sub(
        "/options/map_management/robot_coverage",
        "Robot Coverage Map",
        MAP_MANAGEMENT,
    ),
    sub(
        "/options/map_management/spectator",
        "Spectator Map",
        MAP_MANAGEMENT,
    )
    .route(Requires::AllOf(&[C::Duststreaming])),
    entry(CONNECTIVITY, "Connectivity Options", Icon::Connectivity),
    sub("/options/connectivity/auth", "Auth Settings", CONNECTIVITY),
    sub(
        "/options/connectivity/mqtt",
        "MQTT Connectivity",
        CONNECTIVITY,
    ),
    sub(
        "/options/connectivity/networkadvertisement",
        "Network Advertisement",
        CONNECTIVITY,
    ),
    sub(
        "/options/connectivity/ntp",
        "NTP Connectivity",
        CONNECTIVITY,
    ),
    sub(
        "/options/connectivity/wifi",
        "Wi-Fi Connectivity",
        CONNECTIVITY,
    )
    .route(Requires::AllOf(&[C::WifiConfiguration])),
    entry("/options/robot", "Robot Options", Icon::Robot),
    sub("/options/robot/system", "System Options", "/options/robot"),
    sub("/options/robot/quirks", "Quirks", "/options/robot"),
    sub("/options/robot/audio_files", "Audio Files", "/options/robot"),
    sub("/options/robot/debug_sensors", "Debug Sensors", "/options/robot"),
    entry("/options/valetudo", "Valenada Options", Icon::Valetudo),
    sub(
        "/options/valetudo/analytics",
        "Analytics",
        "/options/valetudo",
    ),
    header("Misc"),
    entry("/valetudo/timers", "Timers", Icon::Timer),
    entry("/valetudo/log", "Log", Icon::Log),
    entry("/valetudo/updater", "Updater", Icon::Updater),
    entry(
        "/valetudo/system_information",
        "System Information",
        Icon::Info,
    ),
    entry("/valetudo/ai", "AI Assistant", Icon::Ai),
    entry("/valetudo/help", "General Help", Icon::Help),
    entry("/valetudo/about", "About Valenada", Icon::Info),
];

/// The path inside a location hash: `#/a/b/` becomes `/a/b`, nothing `/`.
pub fn path_from_hash(hash: &str) -> String {
    let path = hash.trim_start_matches('#');
    let path = path.split(['?', '#']).next().unwrap_or("");
    let path = path.trim_end_matches('/');
    if path.is_empty() {
        "/".to_owned()
    } else if path.starts_with('/') {
        path.to_owned()
    } else {
        format!("/{path}")
    }
}

/// The page for a path. Unknown paths and pages the robot lacks the
/// capabilities for lead home, except below `/options/valetudo`, where they
/// lead to that page (as the original's routers do).
pub fn resolve(path: &str, supported: &[Capability]) -> &'static MenuItem {
    let found = MENU.iter().find(|item| {
        item.kind != MenuKind::Subheader
            && item.route == path
            && item.route_requires.is_met(supported)
    });
    match found {
        Some(item) => item,
        None if path.starts_with("/options/valetudo/") => resolve("/options/valetudo", supported),
        // INFALLIBLE: the first menu item is the home page.
        None => &MENU[0],
    }
}

/// The browser tab title: "Valenada - Map Options - Segment Management".
pub fn document_title(path: &str) -> String {
    let trail: Vec<&str> = MENU
        .iter()
        .filter(|item| item.kind != MenuKind::Subheader && item.route != "/")
        .filter(|item| path.contains(item.route))
        .map(|item| item.title)
        .collect();
    if trail.is_empty() {
        "Valenada".to_owned()
    } else {
        format!("Valenada - {}", trail.join(" - "))
    }
}

/// The drawer's items for a robot: no sub pages, nothing it cannot do.
pub fn drawer_items(supported: &[Capability]) -> Vec<&'static MenuItem> {
    MENU.iter()
        .filter(|item| !matches!(item.kind, MenuKind::SubEntry { .. }))
        .filter(|item| item.drawer_requires.is_met(supported))
        .collect()
}

/// The pages that show the camera. Besides the capability they depend on
/// the "enabled" setting of the camera stream.
pub fn shows_camera(route: &str) -> bool {
    matches!(route, "/robot/camera" | "/options/map_management/spectator")
}

/// Whether a route may be shown given the camera stream setting (`None`
/// while it is not known). The camera pages lead home once the stream is
/// known to be switched off, as in the original's routers.
pub fn route_possible(route: &str, duststreaming_enabled: Option<bool>) -> bool {
    !shows_camera(route) || duststreaming_enabled != Some(false)
}

/// Whether the drawer lists an item given the camera stream setting: the
/// camera only once the stream is known to be switched on.
pub fn drawer_item_enabled(route: &str, duststreaming_enabled: Option<bool>) -> bool {
    route != "/robot/camera" || duststreaming_enabled == Some(true)
}

#[cfg(target_arch = "wasm32")]
pub use browser::*;

#[cfg(target_arch = "wasm32")]
mod browser {
    use super::path_from_hash;
    use leptos::ev;
    use leptos::prelude::*;

    /// The current route path. Follows the location hash.
    #[derive(Clone, Copy)]
    pub struct Location(pub ReadSignal<String>);

    fn current_hash() -> String {
        window().location().hash().unwrap_or_default()
    }

    /// Starts following the location hash and provides [`Location`].
    pub fn provide_location() -> Location {
        let (path, set_path) = signal(path_from_hash(&current_hash()));
        let handle = window_event_listener(ev::hashchange, move |_| {
            let new = path_from_hash(&current_hash());
            if path.get_untracked() != new {
                set_path.set(new);
            }
        });
        on_cleanup(move || handle.remove());
        let location = Location(path);
        provide_context(location);
        location
    }

    pub fn use_location() -> Location {
        expect_context::<Location>()
    }

    /// Goes to a route (adds a history entry).
    pub fn navigate(path: &str) {
        let _ = window().location().set_hash(path);
    }

    /// The `href` for a link to a route.
    pub fn href(path: &str) -> String {
        format!("#{path}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hash_to_path() {
        assert_eq!(path_from_hash(""), "/");
        assert_eq!(path_from_hash("#"), "/");
        assert_eq!(path_from_hash("#/"), "/");
        assert_eq!(path_from_hash("#/robot/consumables"), "/robot/consumables");
        assert_eq!(path_from_hash("#/options/robot/"), "/options/robot");
        assert_eq!(path_from_hash("#valetudo/log?x=1"), "/valetudo/log");
    }

    #[test]
    fn every_route_is_unique_and_sub_entries_have_parents() {
        let routes: Vec<&str> = MENU
            .iter()
            .filter(|i| i.kind != MenuKind::Subheader)
            .map(|i| i.route)
            .collect();
        for (i, r) in routes.iter().enumerate() {
            assert!(r.starts_with('/'));
            assert!(!routes[..i].contains(r), "duplicate {r}");
        }
        // The original has 29 routes in its menu tree; plus our "Audio Files",
        // "Debug Sensors" and "Saved Maps" pages.
        assert_eq!(routes.len(), 32);
        for item in MENU {
            if let MenuKind::SubEntry { parent } = item.kind {
                assert!(routes.contains(&parent));
                assert!(item.route.starts_with(parent));
            }
        }
    }

    #[test]
    fn resolving_routes() {
        assert_eq!(resolve("/", &[]).title, "Home");
        assert_eq!(resolve("/valetudo/log", &[]).title, "Log");
        assert_eq!(resolve("/nope", &[]).title, "Home");
        // Pages that need a capability lead home without it.
        assert_eq!(resolve("/options/connectivity/wifi", &[]).title, "Home");
        assert_eq!(
            resolve("/options/connectivity/wifi", &[C::WifiConfiguration]).title,
            "Wi-Fi Connectivity"
        );
        assert_eq!(resolve("/robot/camera", &[]).title, "Home");
        assert_eq!(
            resolve("/options/map_management/segments", &[C::MapSegmentRename]).title,
            "Segment Management"
        );
        // Consumables is reachable by URL even without the capability, as in
        // the original; only the drawer hides it.
        assert_eq!(resolve("/robot/consumables", &[]).title, "Consumables");
        assert_eq!(
            resolve("/options/valetudo/unknown", &[]).title,
            "Valenada Options"
        );
    }

    #[test]
    fn camera_pages_follow_the_stream_setting() {
        for route in ["/robot/camera", "/options/map_management/spectator"] {
            assert!(
                route_possible(route, None),
                "{route}: allowed while unknown"
            );
            assert!(route_possible(route, Some(true)));
            assert!(!route_possible(route, Some(false)));
        }
        assert!(route_possible("/robot/consumables", Some(false)));
        assert!(route_possible("/", Some(false)));

        assert!(!drawer_item_enabled("/robot/camera", None));
        assert!(!drawer_item_enabled("/robot/camera", Some(false)));
        assert!(drawer_item_enabled("/robot/camera", Some(true)));
        assert!(drawer_item_enabled("/robot/consumables", None));
        // The "Robot" subheader has an empty route.
        assert!(drawer_item_enabled("", None));
    }

    #[test]
    fn titles() {
        assert_eq!(document_title("/"), "Valenada");
        assert_eq!(document_title("/valetudo/log"), "Valenada - Log");
        assert_eq!(
            document_title("/options/map_management/segments"),
            "Valenada - Map Options - Segment Management"
        );
    }

    #[test]
    fn drawer_depends_on_capabilities() {
        let titles = |caps: &[Capability]| -> Vec<&str> {
            drawer_items(caps).iter().map(|i| i.title).collect()
        };
        let bare = titles(&[]);
        assert_eq!(
            bare,
            [
                "Home",
                "Options",
                "Connectivity Options",
                "Robot Options",
                "Valenada Options",
                "Misc",
                "Timers",
                "Log",
                "Updater",
                "System Information",
                "AI Assistant",
                "General Help",
                "About Valenada"
            ]
        );
        let some = titles(&[C::ConsumableMonitoring, C::MapReset]);
        assert!(some.contains(&"Robot") && some.contains(&"Consumables"));
        assert!(some.contains(&"Map Options"));
        assert!(!some.contains(&"Manual control") && !some.contains(&"Camera"));
        assert!(!some.contains(&"Segment Management"));
    }
}
