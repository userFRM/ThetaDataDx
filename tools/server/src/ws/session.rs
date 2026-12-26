//! Per-connection WebSocket session: main loop and response helper.

use std::time::Duration;

use axum::extract::ws::{Message, Utf8Bytes, WebSocket};
use futures_util::SinkExt;
use serde::Serialize;
use tokio::sync::mpsc;
use tokio::time::Instant;

use crate::state::AppState;

use super::subscribe;

/// The most queued events written before one flush, so a long backlog still
/// lets the heartbeat and client commands through.
const EVENTS_PER_FLUSH: usize = 256;

/// Between two `STATUS` messages, the first of which comes this long after the
/// connection, as from the terminal, so that a client's first answer is not
/// always behind one.
const HEARTBEAT: Duration = Duration::from_secs(1);

/// How long a client may take to read the reply to its Close frame.
const CLOSE_REPLY_TIMEOUT: Duration = Duration::from_secs(1);

/// How long a replaced client may take to read its Close frame.
const CLOSE_TIMEOUT: Duration = Duration::from_secs(30);

/// Main WebSocket connection handler: serves the client until it leaves or a
/// newer one takes the session over.
pub(super) async fn handle_socket(mut socket: WebSocket, state: AppState) {
    // Beginning the session fires the close signal of any session that
    // was already active: one client at a time, the newest.
    let (close_signal, mut ws_rx) = state.begin_ws_session();
    tracing::debug!("WebSocket client connected");

    // The signal ends a write to a client that has stopped reading as well.
    let replaced = tokio::select! {
        biased;
        _ = close_signal.notified() => true,
        () = serve(&mut socket, &state, &mut ws_rx) => false,
    };
    // Release the unread events first: a replaced client is owed only its Close
    // frame, which may take a while.
    drop(ws_rx);
    if replaced {
        tracing::info!("WebSocket session replaced by a new client; closing");
        // Best-effort Close frame so the displaced client learns
        // WHY instead of seeing a bare TCP reset.
        let frame = axum::extract::ws::CloseFrame {
            code: axum::extract::ws::close_code::NORMAL,
            reason: "replaced by a new client connection".into(),
        };
        let close = socket.send(Message::Close(Some(frame)));
        let _ = tokio::time::timeout(CLOSE_TIMEOUT, close).await;
    }

    // Clears the active-session slot only if this session still owns it —
    // a replaced session exiting late must not evict its replacement.
    state.end_ws_session(&close_signal);
    tracing::debug!("WebSocket connection closed");
}

/// Multiplexes three event sources in `tokio::select!`:
/// 1. Heartbeat tick (1s) -> send STATUS, and log the events the stream's
///    ring dropped since the last
/// 2. Queued events -> forward to client (zero-copy)
/// 3. Client messages -> process subscription commands
async fn serve(socket: &mut WebSocket, state: &AppState, ws_rx: &mut mpsc::Receiver<Utf8Bytes>) {
    let mut heartbeat = tokio::time::interval_at(Instant::now() + HEARTBEAT, HEARTBEAT);
    let mut ring_dropped = state.client().stream().dropped_event_count();
    loop {
        tokio::select! {
            _ = heartbeat.tick() => {
                let dropped = state.client().stream().dropped_event_count();
                if dropped > ring_dropped {
                    tracing::warn!(
                        dropped = dropped - ring_dropped,
                        dropped_total = dropped,
                        "stream event ring full, events dropped"
                    );
                    ring_dropped = dropped;
                }
                let msg = super::format::heartbeat(state.fpss_status());
                // Never send an empty WS frame when serialization fails --
                // downstream clients have no way to distinguish an empty
                // string from a valid heartbeat and will silently drop it.
                // A serialization failure on the server-built heartbeat is
                // either a bug in sonic_rs or a panic elsewhere; treat it
                // as fatal for this connection and log so operators notice.
                let text = match sonic_rs::to_string(&msg) {
                    Ok(s) => s,
                    Err(e) => {
                        tracing::error!(error = %e, "ws heartbeat serialize failed; closing socket");
                        break;
                    }
                };
                if socket.send(Message::Text(text.into())).await.is_err() {
                    break;
                }
            }

            // The queue closes when a new client takes the session over, and the
            // close signal then ends this session with its Close frame.
            Some(event) = ws_rx.recv() => {
                if send_queued(socket, event, ws_rx).await.is_err() {
                    break;
                }
            }

            msg = socket.recv() => {
                match msg {
                    Some(Ok(Message::Text(text))) => {
                        tracing::debug!(msg = %text, "WebSocket client message");
                        subscribe::handle_client_message(state, &text, socket).await;
                    }
                    Some(Ok(Message::Close(_))) => {
                        tracing::debug!("WebSocket client closed the connection");
                        // The reply is queued and goes out with the next read.
                        let _ = tokio::time::timeout(CLOSE_REPLY_TIMEOUT, socket.recv()).await;
                        break;
                    }
                    None => {
                        tracing::debug!("WebSocket client disconnected");
                        break;
                    }
                    Some(Err(e)) => {
                        tracing::warn!(error = %e, "WebSocket recv error");
                        break;
                    }
                    _ => {} // Ignore binary/ping/pong.
                }
            }
        }
    }
}

/// Write `first` and the events already queued behind it, then flush once: a
/// burst costs one write rather than one per event, and a lone event is still
/// flushed at once.
async fn send_queued(
    socket: &mut WebSocket,
    first: Utf8Bytes,
    queue: &mut mpsc::Receiver<Utf8Bytes>,
) -> Result<(), axum::Error> {
    socket.feed(Message::Text(first)).await?;
    for _ in 1..EVENTS_PER_FLUSH {
        let Ok(event) = queue.try_recv() else { break };
        socket.feed(Message::Text(event)).await?;
    }
    socket.flush().await
}

/// Serialize a response envelope and send it to the client.
///
/// Never sends an empty WS frame on serialization failure -- logs the
/// error instead. The socket is left open so the client can retry the
/// command.
pub(super) async fn send_response(socket: &mut WebSocket, resp: &impl Serialize, ctx: &str) {
    match sonic_rs::to_string(resp) {
        Ok(s) => {
            let _ = socket.send(Message::Text(s.into())).await;
        }
        Err(e) => {
            tracing::error!(error = %e, context = %ctx, "ws response serialize failed; dropping");
        }
    }
}

#[cfg(test)]
mod tests {
    use axum::Router;
    use axum::extract::ws::WebSocketUpgrade;
    use axum::routing::get;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    use super::*;

    /// Queued events reach the client in their order and without waiting for
    /// a later one, when they fill more than one flush.
    #[tokio::test]
    async fn queued_events_arrive_in_order_and_at_once() {
        let events = 0..EVENTS_PER_FLUSH + 3;
        let queued = events.clone();
        let app = Router::new().route(
            "/",
            get(async move |ws: WebSocketUpgrade| {
                ws.on_upgrade(async move |mut socket| {
                    let (tx, mut rx) = mpsc::channel(queued.len());
                    for event in queued {
                        tx.try_send(event.to_string().into()).unwrap();
                    }
                    // `tx` is still open, so this waits after the last event.
                    while let Some(first) = rx.recv().await {
                        send_queued(&mut socket, first, &mut rx).await.unwrap();
                    }
                })
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, app).await });

        let mut client = tokio::net::TcpStream::connect(addr).await.unwrap();
        client
            .write_all(
                b"GET / HTTP/1.1\r\nHost: x\r\nConnection: Upgrade\r\nUpgrade: websocket\r\n\
                  Sec-WebSocket-Version: 13\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\n\r\n",
            )
            .await
            .unwrap();
        // One unmasked text frame per event: the type, the length, the text.
        let mut frames = Vec::new();
        for event in events {
            let text = event.to_string();
            frames.extend([0x81, text.len() as u8]);
            frames.extend(text.bytes());
        }
        let mut received = Vec::new();
        tokio::time::timeout(Duration::from_secs(5), async {
            while !received.ends_with(&frames) {
                assert_ne!(client.read_buf(&mut received).await.unwrap(), 0);
            }
        })
        .await
        .expect("every event arrives, in order");
    }
}
