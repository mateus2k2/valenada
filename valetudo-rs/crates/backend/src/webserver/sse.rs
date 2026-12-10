//! Server-sent events: a hub fans each event out to its connected clients.

use axum::body::{Body, Bytes};
use axum::http::{header, HeaderValue};
use axum::response::Response;
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::mpsc;
use tokio_stream::wrappers::ReceiverStream;
use tokio_stream::StreamExt;

/// Messages a client may have waiting before it counts as stale and is dropped.
const CLIENT_BUFFER: usize = 256;
pub const KEEP_ALIVE_INTERVAL: Duration = Duration::from_millis(5000);
pub const MAX_CLIENTS: usize = 5;

pub struct SseHub {
    pub name: &'static str,
    max_clients: usize,
    clients: Mutex<VecDeque<mpsc::Sender<Bytes>>>,
}

impl SseHub {
    /// Creates a hub and starts its keep-alive ticker.
    pub fn new(name: &'static str) -> Arc<Self> {
        let hub = Arc::new(Self {
            name,
            max_clients: MAX_CLIENTS,
            clients: Mutex::new(VecDeque::new()),
        });
        let weak = Arc::downgrade(&hub);
        tokio::spawn(async move {
            let mut tick = tokio::time::interval(KEEP_ALIVE_INTERVAL);
            tick.tick().await;
            loop {
                tick.tick().await;
                match weak.upgrade() {
                    Some(hub) => hub.write(Bytes::from_static(b": sse-keep-alive\n")),
                    None => break,
                }
            }
        });
        hub
    }

    pub fn client_count(&self) -> usize {
        self.clients.lock().unwrap().len()
    }

    /// Sends `payload` to every client, dropping those that are gone or have
    /// stopped reading.
    fn write(&self, payload: Bytes) {
        self.clients
            .lock()
            .unwrap()
            .retain(|c| c.try_send(payload.clone()).is_ok());
    }

    pub fn event(&self, event: &str, data: &str) {
        if self.client_count() > 0 {
            self.write(Bytes::from(format!("event: {event}\ndata: {data}\n\n")));
        }
    }

    /// Disconnects every client.
    pub fn shutdown(&self) {
        self.clients.lock().unwrap().clear();
    }

    /// Connects a client. When the hub is full, the oldest one is dropped.
    pub fn connect(&self) -> Response {
        let (tx, rx) = mpsc::channel::<Bytes>(CLIENT_BUFFER);
        {
            let mut clients = self.clients.lock().unwrap();
            clients.retain(|c| !c.is_closed());
            while clients.len() >= self.max_clients {
                crate::log_debug!(
                    "More than {} SSE clients are connected to the {} SSE Hub. Terminating the oldest connection.",
                    self.max_clients,
                    self.name
                );
                clients.pop_front();
            }
            clients.push_back(tx);
        }
        let stream = ReceiverStream::new(rx).map(Ok::<_, std::convert::Infallible>);
        let mut res = Response::new(Body::from_stream(stream));
        let h = res.headers_mut();
        h.insert(
            header::CONTENT_TYPE,
            HeaderValue::from_static("text/event-stream"),
        );
        h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
        h.insert("x-accel-buffering", HeaderValue::from_static("no"));
        res
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use http_body_util::BodyExt;

    #[tokio::test]
    async fn delivers_events_and_drops_the_oldest_client() {
        let hub = SseHub::new("Test");
        let first = hub.connect();
        let mut others: Vec<Response> = (0..MAX_CLIENTS).map(|_| hub.connect()).collect();
        assert_eq!(hub.client_count(), MAX_CLIENTS);
        hub.event("StateUpdated", "{}");
        let mut body = others.remove(0).into_body();
        let frame = body.frame().await.unwrap().unwrap();
        assert_eq!(
            frame.into_data().unwrap(),
            "event: StateUpdated\ndata: {}\n\n"
        );
        // The first client was dropped to make room, so its stream has ended.
        assert!(first.into_body().frame().await.is_none());
    }

    #[tokio::test]
    async fn a_client_that_stops_reading_is_dropped() {
        let hub = SseHub::new("Test");
        let _res = hub.connect();
        for _ in 0..=CLIENT_BUFFER {
            hub.event("e", "d");
        }
        assert_eq!(hub.client_count(), 0);
    }
}
