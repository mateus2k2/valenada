//! Reactive state shared by all pages: the equivalent of the original's
//! react-query hooks (`api/hooks.ts`) and its `CapabilitiesProvider`.
//!
//! - [`Query`] loads something from the backend and exposes data, error and
//!   loading state as a signal. Pages create their own with [`Query::new`].
//! - [`Store`] holds the queries the whole app shares (robot information,
//!   capabilities, state attributes, map, events) and keeps attributes and
//!   map current through SSE.
//! - [`Store::run_command`] sends a command and reports failures as a toast.

use super::types::{
    parse_map, parse_state_attributes, Capability, DuststreamingConfiguration, RobotInformation,
    ValetudoEvent, ValetudoInformation,
};
use super::{client, sse, ApiError};
use leptos::prelude::*;
use leptos::task::spawn_local;
use std::future::Future;
use std::pin::Pin;
use std::rc::Rc;
use std::sync::Arc;
use valetudo_types::map::ValetudoMap;
use valetudo_types::state::StateAttribute;

/// What a [`Query`] currently knows.
#[derive(Clone, Debug, PartialEq)]
pub struct QueryState<T> {
    pub data: Option<T>,
    pub error: Option<ApiError>,
    /// A request is in flight (also true while refreshing existing data).
    pub fetching: bool,
}

type Fetcher<T> = Rc<dyn Fn() -> Pin<Box<dyn Future<Output = Result<T, ApiError>>>>>;

/// Data loaded from the backend, with its loading and error state.
pub struct Query<T: 'static> {
    state: RwSignal<QueryState<T>>,
    fetcher: StoredValue<Fetcher<T>, LocalStorage>,
}

impl<T: 'static> Clone for Query<T> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<T: 'static> Copy for Query<T> {}

impl<T: Clone + Send + Sync + 'static> Query<T> {
    /// Creates the query and starts loading right away.
    pub fn new<Fut>(fetcher: impl Fn() -> Fut + 'static) -> Self
    where
        Fut: Future<Output = Result<T, ApiError>> + 'static,
    {
        let query = Self::idle(fetcher);
        query.refetch();
        query
    }

    /// Creates the query without loading; call [`Query::refetch`] to start.
    /// Use it for data that only exists with a certain capability.
    pub fn idle<Fut>(fetcher: impl Fn() -> Fut + 'static) -> Self
    where
        Fut: Future<Output = Result<T, ApiError>> + 'static,
    {
        Self {
            state: RwSignal::new(QueryState {
                data: None,
                error: None,
                fetching: false,
            }),
            fetcher: StoredValue::new_local(Rc::new(move || Box::pin(fetcher()))),
        }
    }

    /// Loads only when `enabled`, e.g. when a capability is supported.
    pub fn new_if<Fut>(enabled: bool, fetcher: impl Fn() -> Fut + 'static) -> Self
    where
        Fut: Future<Output = Result<T, ApiError>> + 'static,
    {
        let query = Self::idle(fetcher);
        if enabled {
            query.refetch();
        }
        query
    }

    /// Loads again, keeping the current data visible meanwhile.
    pub fn refetch(&self) {
        let (state, fetcher) = (self.state, self.fetcher);
        let Some(fetch) = fetcher.try_get_value() else {
            return;
        };
        state.try_update(|s| s.fetching = true);
        spawn_local(async move {
            let result = fetch().await;
            // The owner may be gone by now (page left); then nobody cares.
            state.try_update(|s| {
                s.fetching = false;
                match result {
                    Ok(data) => {
                        s.data = Some(data);
                        s.error = None;
                    }
                    Err(e) => s.error = Some(e),
                }
            });
        });
    }

    /// Re-fetches every `millis` for as long as the calling component lives.
    pub fn refetch_every(&self, millis: u64) {
        let query = *self;
        if let Ok(handle) = set_interval_with_handle(
            move || query.refetch(),
            std::time::Duration::from_millis(millis),
        ) {
            on_cleanup(move || handle.clear());
        }
    }

    /// Stores data obtained elsewhere (an SSE event, a command's response).
    pub fn set(&self, data: T) {
        self.state.try_update(|s| {
            s.data = Some(data);
            s.error = None;
        });
    }

    /// The data, if loaded. Reactive.
    pub fn data(&self) -> Option<T> {
        self.state.with(|s| s.data.clone())
    }

    /// Reads the data without cloning it. Reactive.
    pub fn with<R>(&self, f: impl FnOnce(Option<&T>) -> R) -> R {
        self.state.with(|s| f(s.data.as_ref()))
    }

    /// Reads the data without subscribing to changes.
    pub fn with_untracked<R>(&self, f: impl FnOnce(Option<&T>) -> R) -> R {
        self.state.with_untracked(|s| f(s.data.as_ref()))
    }

    /// The last error; cleared by the next successful load. Reactive.
    pub fn error(&self) -> Option<ApiError> {
        self.state.with(|s| s.error.clone())
    }

    /// Nothing to show yet: no data and no error. Reactive.
    pub fn is_pending(&self) -> bool {
        self.state.with(|s| s.data.is_none() && s.error.is_none())
    }

    /// No data, and loading failed. Reactive.
    pub fn is_error(&self) -> bool {
        self.state.with(|s| s.data.is_none() && s.error.is_some())
    }

    /// A request is in flight. Reactive.
    pub fn is_fetching(&self) -> bool {
        self.state.with(|s| s.fetching)
    }
}

/// A message shown briefly at the bottom of the screen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Toast {
    pub id: u32,
    pub message: String,
    pub is_error: bool,
}

/// App-wide state. Cheap to copy; get it with [`use_store`].
#[derive(Clone, Copy)]
pub struct Store {
    pub capabilities: Query<Vec<Capability>>,
    pub robot_information: Query<RobotInformation>,
    pub valetudo_information: Query<ValetudoInformation>,
    /// The robot's state attributes, kept current through SSE.
    pub attributes: Query<Vec<StateAttribute>>,
    /// The map. Only kept current while someone called [`Store::watch_map`].
    pub map: Query<Arc<ValetudoMap>>,
    pub events: Query<Vec<ValetudoEvent>>,
    /// Whether the camera stream is switched on. Loaded once the robot is
    /// known to have the capability; refetch it after changing the setting.
    pub duststreaming_configuration: Query<DuststreamingConfiguration>,
    pub toasts: RwSignal<Vec<Toast>>,
    /// The live map has a selection the user has not acted on yet.
    pub has_pending_map_action: RwSignal<bool>,
    map_watchers: StoredValue<(u32, Option<sse::Subscription>), LocalStorage>,
    attribute_subscription: StoredValue<Option<sse::Subscription>, LocalStorage>,
    next_toast_id: StoredValue<u32>,
}

impl Store {
    fn new() -> Self {
        let store = Self {
            capabilities: Query::new(client::fetch_capabilities),
            robot_information: Query::new(client::fetch_robot_information),
            valetudo_information: Query::new(client::fetch_valetudo_information),
            attributes: Query::idle(client::fetch_state_attributes),
            map: Query::idle(|| async { client::fetch_map().await.map(Arc::new) }),
            events: Query::new(client::fetch_valetudo_events),
            duststreaming_configuration: Query::idle(client::fetch_duststreaming_configuration),
            toasts: RwSignal::new(Vec::new()),
            has_pending_map_action: RwSignal::new(false),
            map_watchers: StoredValue::new_local((0, None)),
            attribute_subscription: StoredValue::new_local(None),
            next_toast_id: StoredValue::new(0),
        };

        // Attributes: every (re)connect loads a snapshot, events replace it.
        let attributes = store.attributes;
        let subscription = sse::subscribe_to_state_attributes(
            move |data| {
                if let Ok(parsed) = parse_state_attributes(&data) {
                    attributes.set(parsed);
                }
            },
            move || attributes.refetch(),
        );
        store.attribute_subscription.set_value(Some(subscription));
        attributes.refetch();

        // The camera setting only exists on robots with the capability.
        let (capabilities, duststreaming) = (store.capabilities, store.duststreaming_configuration);
        Effect::new(move |_| {
            let supported =
                capabilities.with(|c| c.is_some_and(|c| c.contains(&Capability::Duststreaming)));
            if supported && duststreaming.with_untracked(|d| d.is_none()) {
                duststreaming.refetch();
            }
        });
        store
    }

    /// Whether the camera stream is switched on: `None` while that is not
    /// known (or the robot has no camera stream). Reactive.
    pub fn duststreaming_enabled(&self) -> Option<bool> {
        self.duststreaming_configuration
            .with(|c| c.map(|c| c.enabled))
    }

    /// Whether the robot has the capability. Reactive.
    pub fn supports(&self, capability: Capability) -> bool {
        self.capabilities
            .with(|c| c.is_some_and(|c| c.contains(&capability)))
    }

    /// Whether the robot has at least one of the capabilities. Reactive.
    pub fn supports_any(&self, capabilities: &[Capability]) -> bool {
        self.capabilities
            .with(|c| c.is_some_and(|c| capabilities.iter().any(|x| c.contains(x))))
    }

    /// Keeps the map current for as long as the calling component lives.
    /// The SSE connection is shared and closed when the last watcher leaves.
    pub fn watch_map(&self) {
        let (map, watchers) = (self.map, self.map_watchers);
        watchers.update_value(|(count, subscription)| {
            *count += 1;
            if subscription.is_none() {
                *subscription = Some(sse::subscribe_to_map(
                    move |data| {
                        if let Ok(parsed) = parse_map(&data) {
                            map.set(Arc::new(parsed));
                        }
                    },
                    move || map.refetch(),
                ));
                map.refetch();
            }
        });
        on_cleanup(move || {
            watchers.try_update_value(|(count, subscription)| {
                *count = count.saturating_sub(1);
                if *count == 0 {
                    *subscription = None;
                }
            });
        });
    }

    /// Shows a message for a few seconds.
    pub fn toast(&self, message: impl Into<String>, is_error: bool) {
        let message = message.into();
        let id = self
            .next_toast_id
            .try_update_value(|n| {
                *n += 1;
                *n
            })
            .unwrap_or(0);
        let toasts = self.toasts;
        toasts.try_update(|t| {
            // The same message is not stacked, and at most three are shown.
            t.retain(|x| x.message != message);
            t.push(Toast {
                id,
                message,
                is_error,
            });
            if t.len() > 3 {
                t.remove(0);
            }
        });
        set_timeout(
            move || {
                toasts.try_update(|t| t.retain(|x| x.id != id));
            },
            std::time::Duration::from_millis(5000),
        );
    }

    pub fn dismiss_toast(&self, id: u32) {
        self.toasts.update(|t| t.retain(|x| x.id != id));
    }

    /// Runs a command against the backend. While it runs, `pending` is true;
    /// a failure is shown as a toast naming `what` (a capability or setting).
    pub fn run_command<T: 'static>(
        &self,
        pending: RwSignal<bool>,
        what: impl Into<String>,
        command: impl Future<Output = Result<T, ApiError>> + 'static,
        on_success: impl FnOnce(T) + 'static,
    ) {
        let store = *self;
        let what = what.into();
        pending.set(true);
        spawn_local(async move {
            let result = command.await;
            pending.try_set(false);
            match result {
                Ok(value) => on_success(value),
                Err(e) => store.toast(
                    format!("An error occurred while sending command to {what}:\n{e}"),
                    true,
                ),
            }
        });
    }
}

/// Creates the store and makes it available to all components below.
pub fn provide_store() -> Store {
    let store = Store::new();
    provide_context(store);
    store
}

/// The app-wide store.
pub fn use_store() -> Store {
    expect_context::<Store>()
}
