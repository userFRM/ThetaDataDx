//! FPSS event fan-out: event-dispatch callback -> WS clients.

use thetadatadx::fpss::StreamEvent;

use crate::state::AppState;

use super::format::fpss_event_to_ws_json;

/// Start the FPSS -> WebSocket bridge via `Client::start_streaming()`.
///
/// While a WS client is connected, the event-dispatch callback writes each
/// event's JSON and hands it to the client. Writing it here, on the dispatch thread, leaves one queue ahead of
/// a client, its own: when the callback falls behind, the SDK's event ring
/// absorbs the backlog. The contract rides on the event itself, so the bridge
/// keeps no contract map of its own.
///
/// # Errors
/// Returns an error when `Client::start_streaming` fails to
/// establish the FPSS stream.
pub fn start_fpss_bridge(state: AppState) -> Result<(), thetadatadx::Error> {
    let state_for_cb = state.clone();
    state
        .client()
        .stream()
        .start_streaming(move |event: &StreamEvent| {
            state_for_cb.send_ws(|| fpss_event_to_ws_json(event, state_for_cb.strike_format()));
        })
}
