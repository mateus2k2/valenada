//! Server-sent event subscriptions with reconnect.
//!
//! The browser's `EventSource` reconnects by itself after a dropped
//! connection, but gives up when the server answers with an error. In that
//! case a new one is created after a growing pause (at most 30 seconds).

use super::http::url;
use std::cell::RefCell;
use std::rc::Rc;
use wasm_bindgen::prelude::*;
use web_sys::{EventSource, MessageEvent};

const MAX_RETRY_MS: i32 = 30_000;

type Listener = Rc<dyn Fn(String)>;

struct Inner {
    endpoint: String,
    event: String,
    on_message: Listener,
    on_open: Listener,
    source: Option<EventSource>,
    // Kept alive for as long as the EventSource may call them.
    handlers: Vec<Closure<dyn FnMut(MessageEvent)>>,
    retry_timer: Option<(i32, Closure<dyn FnMut()>)>,
    retry_delay_ms: i32,
    closed: bool,
}

/// A live subscription. Dropping it closes the connection.
pub struct Subscription {
    inner: Rc<RefCell<Inner>>,
}

/// Subscribes to `event` on an SSE endpoint (path below the API base).
/// `on_message` receives the raw event data; `on_open` runs every time a
/// connection is established, which is the moment to re-fetch a snapshot.
pub fn subscribe(
    endpoint: &str,
    event: &str,
    on_message: impl Fn(String) + 'static,
    on_open: impl Fn() + 'static,
) -> Subscription {
    let inner = Rc::new(RefCell::new(Inner {
        endpoint: endpoint.to_owned(),
        event: event.to_owned(),
        on_message: Rc::new(on_message),
        on_open: Rc::new(move |_| on_open()),
        source: None,
        handlers: Vec::new(),
        retry_timer: None,
        retry_delay_ms: 1000,
        closed: false,
    }));
    connect(&inner);
    Subscription { inner }
}

fn connect(inner: &Rc<RefCell<Inner>>) {
    let (endpoint, event, on_message, on_open) = {
        let i = inner.borrow();
        if i.closed {
            return;
        }
        (
            i.endpoint.clone(),
            i.event.clone(),
            i.on_message.clone(),
            i.on_open.clone(),
        )
    };
    let Ok(source) = EventSource::new(&url(&endpoint)) else {
        schedule_retry(inner);
        return;
    };

    let message = Closure::<dyn FnMut(MessageEvent)>::new(move |e: MessageEvent| {
        if let Some(data) = e.data().as_string() {
            on_message(data);
        }
    });
    let weak = Rc::downgrade(inner);
    let open = Closure::<dyn FnMut(MessageEvent)>::new(move |_| {
        if let Some(inner) = weak.upgrade() {
            inner.borrow_mut().retry_delay_ms = 1000;
        }
        on_open(String::new());
    });
    let weak = Rc::downgrade(inner);
    let error = Closure::<dyn FnMut(MessageEvent)>::new(move |_| {
        let Some(inner) = weak.upgrade() else {
            return;
        };
        let gave_up = inner
            .borrow()
            .source
            .as_ref()
            .is_some_and(|s| s.ready_state() == EventSource::CLOSED);
        if gave_up {
            schedule_retry(&inner);
        }
    });

    let _ = source.add_event_listener_with_callback(&event, message.as_ref().unchecked_ref());
    source.set_onopen(Some(open.as_ref().unchecked_ref()));
    source.set_onerror(Some(error.as_ref().unchecked_ref()));

    let mut i = inner.borrow_mut();
    i.source = Some(source);
    i.handlers = vec![message, open, error];
}

fn schedule_retry(inner: &Rc<RefCell<Inner>>) {
    let Some(window) = web_sys::window() else {
        return;
    };
    let mut i = inner.borrow_mut();
    if i.closed || i.retry_timer.is_some() {
        return;
    }
    if let Some(source) = i.source.take() {
        source.close();
    }
    let delay = i.retry_delay_ms;
    i.retry_delay_ms = (delay * 2).min(MAX_RETRY_MS);
    let weak = Rc::downgrade(inner);
    let callback = Closure::<dyn FnMut()>::new(move || {
        if let Some(inner) = weak.upgrade() {
            inner.borrow_mut().retry_timer = None;
            connect(&inner);
        }
    });
    if let Ok(id) = window.set_timeout_with_callback_and_timeout_and_arguments_0(
        callback.as_ref().unchecked_ref(),
        delay,
    ) {
        i.retry_timer = Some((id, callback));
    }
}

impl Drop for Subscription {
    fn drop(&mut self) {
        let mut i = self.inner.borrow_mut();
        i.closed = true;
        if let Some(source) = i.source.take() {
            source.set_onopen(None);
            source.set_onerror(None);
            source.close();
        }
        if let Some((id, _)) = i.retry_timer.take() {
            if let Some(window) = web_sys::window() {
                window.clear_timeout_with_handle(id);
            }
        }
        i.handlers.clear();
    }
}

/// State attribute updates: the full attribute list as JSON.
pub fn subscribe_to_state_attributes(
    on_message: impl Fn(String) + 'static,
    on_open: impl Fn() + 'static,
) -> Subscription {
    subscribe(
        "/robot/state/attributes/sse",
        "StateAttributesUpdated",
        on_message,
        on_open,
    )
}

/// Map updates: the full map as JSON.
pub fn subscribe_to_map(
    on_message: impl Fn(String) + 'static,
    on_open: impl Fn() + 'static,
) -> Subscription {
    subscribe("/robot/state/map/sse", "MapUpdated", on_message, on_open)
}

/// Log lines as they are written, one event per line.
pub fn subscribe_to_log_messages(
    on_message: impl Fn(String) + 'static,
    on_open: impl Fn() + 'static,
) -> Subscription {
    subscribe(
        "/valetudo/log/content/sse",
        "LogMessage",
        on_message,
        on_open,
    )
}
