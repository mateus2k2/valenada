# valetudo-frontend

The web UI of valetudo-rs: a client-side rendered WebAssembly app written with
[Leptos](https://leptos.dev) and built with [trunk](https://trunkrs.dev). It is a port of
`../../../Valetudo/frontend` (React, TypeScript, MUI) and talks to the same HTTP API.

No CSS framework and no JavaScript dependencies: the styles are one hand-written file
(`style.css`), the icons are inline SVG paths (`src/icons.rs`).

## Build and run

Everything runs in WSL. Needed once: `rustup target add wasm32-unknown-unknown` and
`cargo install trunk --locked`.

```sh
cd crates/frontend
./build-wasm.sh                # release build -> dist/ (smallest wasm; see below)
trunk build --release          # plain release build (what build-wasm.sh falls back to)
cargo test                     # host tests of the plain-Rust logic
cargo clippy --target wasm32-unknown-unknown -- -D warnings
cargo clippy --all-targets -- -D warnings      # host side, including tests
```

`build-wasm.sh` is the preferred release build. With a nightly toolchain + rust-src
it rebuilds std with `panic=immediate-abort` (`-Z build-std`) for a ~4% smaller wasm,
and otherwise falls back to a plain `trunk build --release`. For the full win once:
`rustup toolchain install nightly --component rust-src --target wasm32-unknown-unknown`.
A release build also precompresses the assets (brotli + gzip) via a Trunk hook so the
robot serves them without compressing on its CPU; `brotli` comes from the CLI or
Python's `brotli` module.

The backend serves `dist/` when `VALETUDO_FRONTEND_PATH` points at it:

```sh
VALETUDO_CONFIG_PATH=ref/rust/config.json VALETUDO_FRONTEND_PATH=$PWD/crates/frontend/dist \
  ./target/debug/valetudo     # then open http://localhost:18081/
```

For development, `trunk serve` rebuilds on change and forwards `/api/` to a backend on port 18581
(see `Trunk.toml`).

File names in `dist/` carry no content hash and all URLs are relative, so the app also works below
a sub-path of a reverse proxy. As in the original, the page reloads itself when the backend's
`X-Valetudo-Commit-Id` header changes.

`wasm-opt` needs the feature flags listed in `index.html` (`data-wasm-opt-params`); without them
it rejects the bulk-memory instructions current Rust emits.

Tools for checking the UI without a desktop browser are in `../../ref/agent-fe`: `cdp.mjs` drives a
headless Chrome through a list of steps (screenshots, clicks, drags, JS), `proxy.mjs` serves `dist/`
in front of any backend (e.g. the original Node backend with its all-capabilities mock robot) and
can substitute a map file.

## Layout

The crate is a library plus a three-line binary. Modules with plain logic build on every target and
are tested on the host; modules that need a browser are gated with
`#[cfg(target_arch = "wasm32")]` (as are the browser dependencies in `Cargo.toml`), so `cargo test`
needs no wasm toolchain.

| Path | Target | What |
|---|---|---|
| `src/api/types.rs`, `error.rs` | all | API types (on top of `valetudo-types`), lenient parsers, `ApiError` |
| `src/api/http.rs`, `client.rs` | wasm | fetch wrapper; one async function per API call (`client.ts`) |
| `src/api/sse.rs` | wasm | `EventSource` subscriptions with reconnect |
| `src/api/store.rs` | wasm | `Query` (data + loading + error as a signal), the app-wide `Store`, `run_command` |
| `src/router.rs` | all / wasm | the table of all routes and menu entries; hash location signal |
| `src/app.rs` | wasm | theme, boot sequence, route dispatch |
| `src/components/` | wasm | icons, cards, dialogs, toasts, app bar + drawer, events, welcome dialog, and the shared building blocks of the pages (list menu, form fields, cards, help; see "Shared components") |
| `src/home/logic.rs` | all | which buttons are enabled, preset order, battery/dock rating |
| `src/home/controls.rs`, `page.rs` | wasm | the home page |
| `src/map/colors.rs`, `layers.rs` | all | palettes, segment colouring, rasterising layers to RGBA |
| `src/map/transform.rs`, `gestures.rs`, `path.rs`, `structures.rs`, `zones.rs` | all | pan/zoom math, tap/pan/pinch recognition, path simplification, entities, zone editing |
| `src/map/client_structures.rs`, `edit_logic.rs`, `shapes.rs`, `help.rs` | all | editor structures (hit-testing, dragging, snapping, request bodies), editor rules, annotation geometry, help texts |
| `src/map/render.rs`, `live_map.rs` | wasm | canvas drawing; the live map component and its actions |
| `src/map/canvas.rs`, `edit_map.rs`, `coverage_map.rs`, `spectator_map.rs` | wasm | the map canvas of all other map views (`BaseMap`); the three editors; coverage and spectator maps |
| `src/robot/`, `options/` | wasm | the pages of each area |
| `src/util/format.rs`, `event_text.rs` | all | text formatting, event descriptions |
| `src/util/ratio_bar.rs` | all | placing the partitions of a `RatioBar` |
| `src/util/markdown.rs` | all | Markdown to HTML for help texts and changelogs; escapes everything, raw HTML is not passed through |
| `src/valetudo/*_logic.rs`, `texts.rs`, `eliza.rs` | all | log parsing and filtering, timer time-zone conversion and validation, updater state derivation, system information values, help texts, the assistant's responder |
| `src/valetudo/` (other files) | wasm | log, timers, updater, system information, AI assistant, help, about |
| `src/options/settings_logic.rs` | all | settings pages: input sanitising, MQTT validation, option order and labels, DND time conversion |
| `src/options/settings/` | wasm | connectivity, MQTT, robot options, system options, quirks, Valetudo options, analytics |
| `src/util/browser.rs` | wasm | local storage, dates, event listeners |
| `tests/real_maps.rs` | host | the map pipeline on real map files, with timings |

## Conventions

- Logic goes into plain modules without `web-sys`/Leptos types, with unit tests. Components stay
  thin: read signals, call the logic, render.
- No `unsafe`. `#[expect(lint, reason = "...")]` instead of `#[allow]`. A state that cannot happen
  gets an `// INFALLIBLE: <why>` comment.
- Texts, enable/disable rules and request bodies follow the original; where this frontend differs
  on purpose it says so in a comment and in the table below.
- Data access goes through `api::client` (never `fetch` in a component). Shared, live data comes
  from the `Store` (`use_store()`); page-specific data from a `Query` the page creates.
- Commands go through `store.run_command(pending, name, future, on_success)`, which tracks the
  pending state and reports failures as a toast.
- Get the store, theme and location at the top of a component (they are `Copy`), not inside event
  handlers, where no reactive owner is set.
- Colours only through the CSS variables at the top of `style.css`, so both themes work.

### Adding a page

1. The route already exists in `router::MENU` and renders the `NotPorted` placeholder.
2. Write the component in the area's directory, e.g. `src/valetudo/log.rs` (plus a pure
   `log_logic.rs` next to it, declared outside the `cfg` gate, if it has logic worth testing).
3. In that area's `mod.rs`, return the component from `page()` for its route instead of the
   placeholder entry.
4. Load data with `Query::new(client::fetch_...)` (or `Query::new_if(store.supports(..), ..)`),
   poll with `query.refetch_every(ms)` where the original has a `refetchInterval`.
5. Update the status table below.

### Shared components

All in `src/components/` (one file each, re-exported from `components`), styles in the
"shared components" section of `style.css`. Texts take `&str` or `String`; props marked *opt* can
be left out; `Signal<..>` props also take a plain value, an `RwSignal` or a closure wrapped in
`Signal::derive`; `Callback` props take a closure directly (`on_change=move |v| ...`).

| Component | Props | Notes |
|---|---|---|
| `PaperContainer` | children | The page frame: `view! { <PaperContainer>...</PaperContainer> }` |
| `DetailPageHeaderRow` | `title`, `icon: Icon`, *opt* `help_text` (Markdown), *opt* `on_refresh: Callback<()>`, *opt* `refreshing: Signal<bool>` | Title row with divider |
| `ReloadableCard` | `title`, *opt* `on_reload: Callback<()>`, *opt* `loading: Signal<bool>`, *opt* `no_divider`, *opt* `help_text`, children | |
| `CapabilityContainer`, `CapabilityItem` | item: `title`, *opt* `on_reload`, `loading`, `help_text`, children | Cards in 3/2/1 columns (`CapabilityLayout.tsx`) |
| `InfoBox` | children | Note with an announcement icon |
| `TextInformationGrid` | `items: Signal<Vec<(String, String)>>` | (header, body) pairs |
| `RatioBar` | `total: Signal<f64>`, `partitions: Signal<Vec<RatioBarPartition>>`, *opt* `total_label`, `hide_legend`, `none_legend_label` | `RatioBarPartition { label, value_label, value, color }` |
| `HelpDialog` | `open: RwSignal<bool>`, `help_text` | Markdown text and an OK button |
| `HelpButton` | `help_text` | "?" icon button with its own `HelpDialog` |
| `Markdown` | `text` | Renders through `util::markdown::to_html` |
| `ConfirmationDialog` | `open: RwSignal<bool>`, `title`, `on_accept: Callback<()>`, children | Yes/No |
| `Dialog` | `open: Signal<bool>`, `title`, *opt* `on_close: Callback<()>`, children | Put `<div class="dialog-content">` and `<div class="dialog-actions">` inside |
| `Spinner`, `LoadingFade`, `Skeleton` | `Skeleton`: *opt* `height` | inline ring; centred ring that fades in late; grey block |
| `LoadState` | `is_error: Signal<bool>`, `error` | Spinner or error text; meant as the `fallback` of a `Show` around a page's content |
| `TextField` | `label`, `value: RwSignal<String>`, *opt* `input_type` ("password" adds show/hide), `error: Signal<Option<String>>`, `helper_text`, `disabled`, `prefix`, `placeholder`, `transform: Callback<String, String>` (applied to what was typed, e.g. to strip characters), `on_input` | Two-way bound. For own inputs with such a filter use `transformed_input(&ev, f)`, which also corrects the field |
| `Checkbox`, `LabelledSwitch` | `label`, `checked: RwSignal<bool>`, *opt* `disabled`, `on_change` | Two-way bound |

The list menu (`list_menu.rs`, the original's `components/list_menu/*`):

| Component | Props |
|---|---|
| `ListMenu` | `primary_header`, `secondary_header`, *opt* `help_text`, children (the rows) |
| `ToggleSwitchListMenuItem` | `icon`, `primary_label`, `secondary_label`, `value: Signal<bool>`, *opt* `disabled`, *opt* `load_error`, `on_change: Callback<bool>` |
| `SelectListMenuItem` | `icon`, labels, `options: Signal<Vec<SelectOption>>`, `value: Signal<String>`, *opt* `disabled`, `loading_options`, `load_error`, `on_change: Callback<String>` |
| `ButtonListMenuItem` | *opt* `icon`, labels, `button_label`, *opt* `button_color` ("success", "info", "warning", "error"), *opt* `confirmation: (title, body)`, *opt* `loading`, `action: Callback<()>` |
| `TextEditModalListMenuItem` | `icon`, labels, `dialog_title`, *opt* `dialog_description`, *opt* `validating_transformer: Callback<String, String>`, `value: Signal<String>`, *opt* `loading`, `on_save: Callback<String>` |
| `LinkListMenuItem` | `url` (a route such as `/options/robot/quirks`), `icon`, labels |
| `SubHeaderListMenuItem` | `primary_label`, *opt* `icon` |
| `SpacerListMenuItem` | *opt* `half_height` |
| `ListMenuItem` | *opt* `icon`, `primary_label`, *opt* `secondary_label`, children (the control) — for custom rows |

Labels are `TextProp`s: a `&str`, a `String` or a closure returning one (for labels that change).
Dividers between rows come from CSS (`.list-item + .list-item`), so rows can be left out freely;
do not wrap rows in extra elements. Controls show what the backend reports: bind `value` to the
query and refetch in the command's `on_success`, e.g.

```rust
let state = Query::new(|| client::fetch_toggle_state(Capability::KeyLock));
let pending = RwSignal::new(false);
view! {
    <ListMenu primary_header="Robot Options" secondary_header="Tunables">
        <ToggleSwitchListMenuItem
            icon=Icon::Lock
            primary_label="Lock Keys"
            secondary_label="Prevent the robot from being operated using its physical buttons."
            value=Signal::derive(move || state.with(|s| s.is_some_and(|s| s.enabled)))
            disabled=Signal::derive(move || state.is_pending() || pending.get())
            load_error=Signal::derive(move || state.is_error())
            on_change=move |enable| {
                store.run_command(
                    pending,
                    Capability::KeyLock.as_str(),
                    client::send_toggle_state(Capability::KeyLock, enable),
                    move |()| state.refetch(),
                );
            }
        />
    </ListMenu>
}
```

## Status

Legend: **done**, **partial** (works, with the listed gaps), **todo**.

### Shell

| Original | Status | Notes |
|---|---|---|
| `App.tsx` | done | light/dark theme, stored under the same `palette-mode` key; fonts are not bundled |
| `AppRouter.tsx`, `options/*Router.tsx`, `robot/RobotRouter.tsx`, `valetudo/ValetudoRouter.tsx` | done | own hash router; all 29 routes |
| `MainApp.tsx`, `CapabilitiesProvider.tsx` | done | `Store::supports` |
| `RouterChoice.tsx` | done | splash while the Wi-Fi state loads, then provisioning page or app |
| `ProvisioningPage.tsx` | done | `src/provisioning/`; scan list, form, success dialog |
| `HomePage.tsx`, `controls/MobileControls.tsx` | done | one DOM, layout switched by CSS at 750px |
| `components/ValetudoAppBar.tsx` | done | the Camera entry and the camera routes follow the "enabled" setting (`Store::duststreaming_configuration`, refetched when the drawer opens) |
| `components/SplashBoundary.tsx`, `ValetudoSplash.tsx` | done | splash logo, spinner, rotating hints that fade in; the error view shows the message and retries instead of reloading; no font preloading |
| `components/ValetudoEvents.tsx`, `ValetudoEventControls.tsx` | done | polled every 30s |
| `components/WelcomeDialog.tsx` | done | |
| `components/ConfirmationDialog.tsx`, `LoadingFade.tsx` | done | `ConfirmationDialog`, `Spinner`, `LoadingFade`, `Skeleton`, `LoadState` |
| `components/CustomIcons.tsx`, MUI icons | done | own line icons; own preset level icons (`icons::preset_icon`) |
| `components/list_menu/*` | partial | `components/list_menu.rs`, see "Shared components"; dividers come from CSS. `DuststreamingListMenuItem` lives with the Valetudo options page. Avatars show this frontend's own line icons |
| `components/ReloadableCard`, `PaperContainer`, `DetailPageHeaderRow`, `InfoBox`, `TextInformationGrid`, `RatioBar`, `HelpDialog` | done | see "Shared components"; Markdown through the own renderer in `util/markdown.rs` |
| `components/IntegrationHelpDialog`, `ObstacleImage` | done | in `src/home/map_extras.rs` |
| `components/LogViewer.tsx` | done | in `valetudo/log.rs`; sticks to the end while scrolled to the end |
| `components/ValetudoBounce.tsx`, `Woodcock.tsx`, `util/XmPlayer.ts` | todo | easter eggs; left out on purpose |
| `hooks/*` | done | local storage, committing slider, feedback pending; mobile view and colours via CSS |
| `colors.ts`, `presetUtils.tsx` | done | |
| `utils.ts` | partial | formatting, roman numerals, median, consumable names; `extractHostFromUrl` (in `options/settings_logic.rs`); `adjustHexColorBrightness` (in `robot/statistics_logic.rs`); not `deepCopy` |

### API

| Original | Status | Notes |
|---|---|---|
| `api/client.ts` | done | every function, same URLs and bodies; SSE with reconnect |
| `api/types.ts`, `RawRobotState.ts`, `RawMapData.ts`, `utils.ts`, `mapUtils.ts` | done | pixel runs stay compressed |
| `api/hooks.ts` | partial | `Query`, `Store`, `run_command`; shared queries for capabilities, robot and Valetudo information, attributes (SSE), map (SSE), events. Per-capability hooks are written with `Query` by the pages that need them |

### Home page controls

| Original | Status | Notes |
|---|---|---|
| `controls/BasicControls.tsx` | done | including the pending-map-action confirmation |
| `controls/RobotStatus.tsx`, `Attachments.tsx`, `ControlsBody.tsx`, `ControlsCard.tsx` | done | |
| `controls/PresetSelection.tsx` | done | native range input; marks are level icons |
| `controls/Dock.tsx` | done | components shown as text without icons |
| `controls/CurrentStatistics.tsx` | done | |

### Map

| Original | Status | Notes |
|---|---|---|
| `map/LiveMapPage.tsx`, `LiveMap.tsx`, `BaseMap.tsx` | done | pan, wheel zoom, pinch, fit; updates held back while interacting or while the tab is hidden. Not ported: the April Fools watermark |
| `map/MapLayerManager*.ts` | done | on the main thread (see Performance) |
| `map/utils/colors/*` | done | |
| `map/PathDrawer.ts`, `utils/simplify_js.ts` | done | stroked on the canvas instead of via an SVG image; own simplification |
| `map/StructureManager.ts`, `utils/Canvas2DContextTrackingWrapper.ts`, `utils/helpers.ts` | done | including the Safari special case of `considerHiDPI` (`transform::HiDpi`) |
| `map/utils/touch_handling/*` | done | on pointer events; reviewed against `TouchHandler`, tested with recorded touch sequences. Deliberate differences: a cancelled touch is not a tap, a third finger does not restart a pinch |
| `map_structures`: robot, charger, go-to target, no-go, no-mop, virtual wall, active zone, segment label | done | icons are drawn without the mipmap cache of `Structure.ts` |
| `map_structures`: obstacle | done | icon, label, tap dialog with picture (live map only) |
| `map_structures`: carpet, threshold, curtain, ramp | done | hatching, grooves, wave and dashed outline as in the original |
| `client_structures`: zone, go-to target | done | |
| `client_structures`: cutting line, virtual wall, no-go, no-mop, threshold, curtain, ramp | done | `client_structures.rs`; handles for delete, move, resize, rotate |
| `map/LiveMapModeSwitcher.tsx` | done | speed dial; a "fit to view" button next to it is an addition |
| `actions/live_map_actions/*` | done | segments, zones (add, move, resize, delete), go-to, iterations; a long press on the main button shows the integration payload |
| `map/EditMap*.tsx`, `actions/edit_map_actions/*` | done | on `canvas.rs`; request bodies checked against a model of the original's arithmetic |
| `map/RobotCoverageMap*.tsx`, `SpectatorMapPage.tsx`, `MapActionsCombinedActionsMenuPopoverButton.tsx` | partial | spectator map: no obstacle tap dialog, camera shows the placeholder (no video decoder); its split layout is a CSS media query |

### Pages

| Original | Route | Status |
|---|---|---|
| `robot/Consumables.tsx` | `/robot/consumables` | done: list with bars, reset with confirmation, help |
| `robot/ManualControl.tsx`, `manual_control/*` | `/robot/manual_control` | done: both capabilities; joystick, D-pad, keyboard, 250 ms sampler; embeds the camera frame |
| `robot/TotalStatistics.tsx` | `/robot/total_statistics` | done: sorted cards, medals (own drawing), achievement overview |
| `robot/Duststream.tsx` | `/robot/camera` | partial: frame, placeholder, fullscreen toggle; the MPEG-TS video is not decoded (the original uses jsmpeg), a note is shown instead |
| `options/MapManagement.tsx` | `/options/map_management` | done |
| `map/EditMapPage.tsx` (segments, virtual restrictions, annotations) | `/options/map_management/{segments,virtual_restrictions,annotations}` | done |
| `map/RobotCoverageMapPage.tsx` | `/options/map_management/robot_coverage` | done |
| `map/SpectatorMapPage.tsx` | `/options/map_management/spectator` | partial (not opened in a browser yet) |
| `options/connectivity/ConnectivityOptions.tsx` | `/options/connectivity` | done |
| `options/connectivity/AuthSettingsPage.tsx` | `/options/connectivity/auth` | done |
| `options/connectivity/MQTTConnectivityPage.tsx` | `/options/connectivity/mqtt` | done; the port stays text while editing and must be a port number to save; the focused topic field underlines its part of the topic preview instead of an arrow popping up |
| `options/connectivity/NetworkAdvertisementSettingsPage.tsx` | `/options/connectivity/networkadvertisement` | done |
| `options/connectivity/NTPConnectivityPage.tsx` | `/options/connectivity/ntp` | done; numbers must parse to save |
| `options/connectivity/WifiConnectivityPage.tsx` | `/options/connectivity/wifi` | done; one Wi-Fi icon instead of five signal-strength icons (the dBm value is shown) |
| `robot/RobotOptions.tsx` | `/options/robot` | done; all 19 capability rows, grouped as in the original |
| `robot/capabilities/SystemRobotOptions.tsx`, `DoNotDisturb.tsx`, `Speaker.tsx`, `VoicePackManagement.tsx`, `CapabilityLayout.tsx` | `/options/robot/system` | done; native range and time inputs |
| `robot/capabilities/Quirks.tsx` | `/options/robot/quirks` | done |
| `options/ValetudoOptions.tsx`, `components/list_menu/DuststreamingListMenuItem.tsx` | `/options/valetudo` | done; after restoring the default configuration the page reloads instead of refetching every query |
| `options/ValetudoActivation.tsx` | (row on `/options/valetudo`, April 1st only) | todo; easter egg that needs a tracker music file and a 3D model |
| `valetudo/Analytics.tsx` | `/options/valetudo/analytics` | done |
| `valetudo/timers/*` | `/valetudo/timers` | done; weekdays are toggle buttons at every width (the last day cannot be deselected); no fallback for unknown action types (the list fails to decode instead) |
| `valetudo/Log.tsx` | `/valetudo/log` | done; keeps the newest 5000 entries, reloads the log after an SSE reconnect |
| `valetudo/Updater.tsx` | `/valetudo/updater` | done; changelog through `util/markdown.rs` |
| `valetudo/SystemInformation.tsx` | `/valetudo/system_information` | done; the "Node" button reads "Runtime" for backends that are not Node |
| `valetudo/ValetudoAI.tsx` | `/valetudo/ai` | partial; own small ELIZA-style responder instead of the bundled JavaScript library, no hidden extras (movienight, aprilfools, woodcock) |
| `valetudo/Help.tsx` | `/valetudo/help` | done; the assistant section is reworded, the Wikipedia quotation left out |
| `valetudo/About.tsx` | `/valetudo/about` | done; with a note that this is the Rust port |

## Performance

The original rasterises layers in a web worker. Here it happens on the main thread, working
directly on the run-length compressed pixels. Measured with the mock robot's map (601x601 pixels,
361,201 one-pixel runs, 3.6 MB of JSON):

- native, release build (`tests/real_maps.rs`): parsing 16 ms, rasterising 2.6 ms;
- in headless Chrome (software rendering, 1280x800): a full update (rasterise, upload to the layer
  canvas, structures, paths) took 3-4 ms; dragging and wheel-zooming held 60 fps (frame time
  median 16.6 ms, 95th percentile 17.7 ms, maximum 18.2 ms over 180 frames).

JSON parsing inside wasm was not timed separately.

## Size

Release build (`opt-level = "z"`, LTO, one codegen unit, `panic = "abort"`, `wasm-opt -Oz`), measured
with `gzip -9`:

| File | Raw | Gzip |
|---|---|---|
| `valetudo-frontend_bg.wasm` | 816,648 | 315,179 |
| `valetudo-frontend.js` | 55,813 | 9,803 |
| `style.css` | 17,608 | 3,897 |
