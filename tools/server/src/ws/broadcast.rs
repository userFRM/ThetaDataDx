//! FPSS event fan-out: event-dispatch callback -> WS clients.

use thetadatadx::fpss::{StreamControl, StreamEvent};

use crate::state::{AppState, FpssStatus};

use super::bars::Bars;
use super::format::fpss_event_to_ws_json;

/// Start the FPSS -> WebSocket bridge via `Client::start_streaming()`.
///
/// The event-dispatch callback follows the connection's status and, while a
/// WS client is connected, writes each event's JSON and hands it to the
/// client. Writing it here, on the dispatch thread, leaves one queue ahead of
/// a client, its own: when the callback falls behind, the SDK's event ring
/// absorbs the backlog. The contract rides on the event itself, so the bridge
/// keeps no contract map of its own.
///
/// # Errors
/// Returns an error when `Client::start_streaming` fails to
/// establish the FPSS stream.
pub fn start_fpss_bridge(state: AppState) -> Result<(), thetadatadx::Error> {
    let state_for_cb = state.clone();
    let mut bars = Bars::default();
    state
        .client()
        .stream()
        .start_streaming(move |event: &StreamEvent| {
            // Drive the four-state FPSS status from the stream control
            // events, matching the terminal's CONNECTED / UNVERIFIED /
            // DISCONNECTED / ERROR reporting. The callback is the single
            // writer, so the status tracks the connection lifecycle across
            // reconnects: socket ack -> UNVERIFIED, login -> CONNECTED, a
            // server/protocol error -> ERROR, a drop -> DISCONNECTED.
            match event {
                StreamEvent::Control(StreamControl::Connected) => {
                    state_for_cb.set_fpss_status(FpssStatus::Unverified);
                }
                StreamEvent::Control(StreamControl::LoginSuccess { .. }) => {
                    state_for_cb.set_fpss_status(FpssStatus::Connected);
                }
                StreamEvent::Control(
                    StreamControl::ServerError { .. } | StreamControl::Error { .. },
                ) => {
                    state_for_cb.set_fpss_status(FpssStatus::Error);
                }
                StreamEvent::Control(StreamControl::Disconnected { .. }) => {
                    state_for_cb.set_fpss_status(FpssStatus::Disconnected);
                }
                // Data only flows on a live, authenticated stream. A transient
                // decode/protocol error (a single bad frame that did not drop
                // the connection) may have latched ERROR; clear it back to
                // CONNECTED now that flowing data proves the stream healthy,
                // matching the terminal which reports CONNECTED while data is
                // delivered. A genuinely stuck stream delivers no data, so it
                // stays ERROR.
                StreamEvent::Data(_) if state_for_cb.fpss_status_kind() == FpssStatus::Error => {
                    state_for_cb.set_fpss_status(FpssStatus::Connected);
                }
                _ => {}
            }

            // The terminal sends a contract's bar ahead of each trade that
            // changes it.
            for event in bars.update(event).iter().chain([event]) {
                state_for_cb
                    .broadcast_ws(|| fpss_event_to_ws_json(event, state_for_cb.strike_format()));
            }
        })?;

    // No forced status here: the FPSS status starts at DISCONNECTED and is
    // driven entirely by the control events above (Connected -> UNVERIFIED,
    // LoginSuccess -> CONNECTED). Forcing CONNECTED post-start would both
    // skip the UNVERIFIED pre-login state and race the dispatcher thread,
    // which may already have delivered LoginSuccess.
    Ok(())
}
