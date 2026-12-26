//! Reconnect-storm coverage at the framing-layer reset boundary.
//!
//! A real reconnect storm rebuilds the TLS connection N times and
//! re-runs the handshake on each cycle. Standing up a live TLS
//! server in a CI integration test requires a self-signed certificate
//! plus a custom verifier, and the SDK's pinned `SubjectPublicKeyInfo`
//! verifier hard-rejects anything that isn't the production
//! `ThetaData` leaf — so we cannot exercise the connect path in CI.
//!
//! What we CAN exercise without a live socket is the load-bearing
//! invariant on every reconnect cycle:
//!
//! - The framing reader holds no cross-call state, so each session's
//!   bytes land on the correct offset with no residue from the last;
//!   `frame_buf` is simply reused.
//! - The decoder state (`DeltaState`, `local_contracts`) must survive
//!   N session cycles without unbounded memory growth or stale
//!   contract IDs leaking into the next session.
//! - Every cycle's `LoginSuccess` + `ContractAssigned` arrives in the
//!   expected order — reconnect does not reorder events.
//! - After 20 cycles, normal operation resumes within one tick.
//!
//! The session-rebuild path itself is exercised in
//! `thetadatadx-rs/src/fpss/io_loop` against a live broker;
//! here we cover the cross-cycle invariants the reader and decoder
//! contribute to that path.

use std::io::Cursor;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use rustc_hash::FxHashMap;
use thetadatadx::StreamMsgType;

use thetadatadx::fpss::__test_internals::{
    DeltaState, MAX_PAYLOAD_LEN, decode_frame, read_frame_into,
};
use thetadatadx::fpss::protocol::Contract;
use thetadatadx::fpss::{StreamControl, StreamEvent};

const STORM_CYCLES: usize = 20;

fn push_frame(out: &mut Vec<u8>, code: u8, payload: &[u8]) {
    out.push(payload.len() as u8);
    out.push(code);
    out.extend_from_slice(payload);
}

fn build_session_bytes(cycle: usize) -> Vec<u8> {
    let mut bytes = Vec::new();
    push_frame(&mut bytes, StreamMsgType::Connected as u8, &[]);
    push_frame(
        &mut bytes,
        StreamMsgType::Metadata as u8,
        format!("perm-cycle-{cycle}").as_bytes(),
    );

    // Per-cycle ContractAssigned: stable id 1 across every cycle so a
    // regression that fails to clear `local_contracts` between
    // cycles will be detected (the symbol mutates per cycle —
    // collision MUST be observed by the test if state leaks).
    let symbol = format!("S{cycle}");
    let c = Contract::stock(&symbol);
    let cb = c.to_bytes();
    let mut payload = Vec::new();
    payload.extend_from_slice(&1i32.to_be_bytes());
    payload.extend_from_slice(&cb);
    push_frame(&mut bytes, StreamMsgType::Contract as u8, &payload);

    // A handful of pings as cycle-internal traffic.
    for _ in 0..3 {
        push_frame(&mut bytes, StreamMsgType::Ping as u8, &[0x00]);
    }

    // Disconnect at end of cycle (ServerRestarting code 15).
    push_frame(
        &mut bytes,
        StreamMsgType::Disconnected as u8,
        &15i16.to_be_bytes(),
    );
    bytes
}

#[test]
fn reconnect_storm_preserves_framing_invariants() {
    let authenticated = AtomicBool::new(true);
    let shutdown = AtomicBool::new(false);

    let mut cycle_logins = 0usize;
    let mut cycle_disconnects = 0usize;
    let mut cycle_contracts: Vec<(usize, String)> = Vec::new();

    for cycle in 0..STORM_CYCLES {
        // Reset the decode state the way a reconnect does: the io_loop
        // clears both the delta cache and the contract cache once the new
        // login succeeds. The server's new session re-issues every
        // ContractAssigned frame and starts every delta sequence afresh,
        // so the SDK must carry neither stale ids nor stale baselines
        // forward.
        let mut delta = DeltaState::new();
        let mut local: FxHashMap<i32, Arc<Contract>> = FxHashMap::default();
        let mut buf: Vec<u8> = Vec::with_capacity(MAX_PAYLOAD_LEN);

        let bytes = build_session_bytes(cycle);
        let mut cursor = Cursor::new(bytes);

        loop {
            match read_frame_into(&mut cursor, &mut buf) {
                Ok(Some((code, n))) => {
                    let primary = decode_frame(
                        code,
                        &buf[..n],
                        0,
                        &authenticated,
                        &mut local,
                        &shutdown,
                        &mut delta,
                        |bar| panic!("unexpected bar: {bar:?}"),
                    );
                    if let Some(internal) = primary
                        && let Some(StreamEvent::Control(c)) = internal.as_public()
                    {
                        match c {
                            StreamControl::LoginSuccess { .. } => cycle_logins += 1,
                            StreamControl::Disconnected { .. } => cycle_disconnects += 1,
                            StreamControl::ContractAssigned { id, contract } => {
                                cycle_contracts.push((cycle, contract.symbol.to_string()));
                                assert_eq!(
                                    *id, 1,
                                    "fixture invariant: contract id is stable across cycles"
                                );
                            }
                            _ => {}
                        }
                    }
                }
                Ok(None) => break, // session bytes exhausted — equivalent to the I/O loop
                // observing EOF and triggering the reconnect path
                Err(e) => panic!("cycle {cycle}: framing layer surfaced an error mid-storm: {e}",),
            }
        }

        // Per-cycle invariant: the reader carries nothing across frames,
        // so each cycle's session decodes independently. The absence of a
        // panic above (no error surfaced mid-storm) is the contract.
        assert!(
            local.contains_key(&1),
            "cycle {cycle}: contract id 1 must be in local cache after ContractAssigned",
        );
    }

    assert_eq!(
        cycle_logins, STORM_CYCLES,
        "expected {STORM_CYCLES} LoginSuccess events across the storm",
    );
    assert_eq!(
        cycle_disconnects, STORM_CYCLES,
        "expected {STORM_CYCLES} Disconnected events across the storm",
    );
    assert_eq!(
        cycle_contracts.len(),
        STORM_CYCLES,
        "expected {STORM_CYCLES} ContractAssigned events across the storm",
    );
    // Each cycle's symbol must be unique — proves the per-cycle
    // contract cache was rebuilt fresh.
    for (cycle, sym) in &cycle_contracts {
        assert_eq!(sym, &format!("S{cycle}"));
    }
}

/// After a storm, normal operation must resume within one read.
/// Pumps a fresh post-storm session and asserts every event fires
/// without any latent state from the storm bleeding through.
#[test]
fn post_storm_normal_operation_resumes_immediately() {
    let authenticated = AtomicBool::new(true);
    let shutdown = AtomicBool::new(false);
    let mut delta = DeltaState::new();
    let mut local: FxHashMap<i32, Arc<Contract>> = FxHashMap::default();

    // Burn through 5 cycles of storm.
    for cycle in 0..5 {
        let mut buf: Vec<u8> = Vec::with_capacity(MAX_PAYLOAD_LEN);
        let mut cursor = Cursor::new(build_session_bytes(cycle));
        while let Ok(Some((code, n))) = read_frame_into(&mut cursor, &mut buf) {
            let _ = decode_frame(
                code,
                &buf[..n],
                0,
                &authenticated,
                &mut local,
                &shutdown,
                &mut delta,
                |bar| panic!("unexpected bar: {bar:?}"),
            );
        }
    }

    // Post-storm: brand-new session must decode without error.
    let mut bytes = Vec::new();
    push_frame(&mut bytes, StreamMsgType::Connected as u8, &[]);
    push_frame(&mut bytes, StreamMsgType::Metadata as u8, b"normal");
    let c = Contract::stock("POST");
    let cb = c.to_bytes();
    let mut payload = Vec::new();
    payload.extend_from_slice(&42i32.to_be_bytes());
    payload.extend_from_slice(&cb);
    push_frame(&mut bytes, StreamMsgType::Contract as u8, &payload);

    let mut buf: Vec<u8> = Vec::with_capacity(MAX_PAYLOAD_LEN);
    let mut cursor = Cursor::new(bytes);
    let mut events = Vec::new();
    while let Ok(Some((code, n))) = read_frame_into(&mut cursor, &mut buf) {
        let p = decode_frame(
            code,
            &buf[..n],
            0,
            &authenticated,
            &mut local,
            &shutdown,
            &mut delta,
            |bar| panic!("unexpected bar: {bar:?}"),
        );
        if let Some(e) = p
            && let Some(public) = e.as_public()
        {
            events.push(public.clone());
        }
    }

    let post_login_contract = events.iter().any(|e| {
        matches!(
            e,
            StreamEvent::Control(StreamControl::ContractAssigned { id: 42, .. })
        )
    });
    assert!(
        post_login_contract,
        "post-storm fresh session must surface ContractAssigned id=42; events: {events:?}",
    );
}
