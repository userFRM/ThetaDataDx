//! The server's stdio loop, driven as a client drives it.

use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::process::{Command, Stdio};

/// A tool call still waiting on the upstream holds up no other request, and
/// it is answered even if the client has closed stdin by then.
#[test]
fn a_waiting_tool_call_blocks_no_request_and_is_still_answered() {
    // Never answers, so the server's sign-in, and the tool call that waits
    // for it, stay in flight until this listener closes.
    let upstream = TcpListener::bind("127.0.0.1:0").expect("bind");
    let address = upstream.local_addr().expect("local address");
    let mut child = Command::new(env!("CARGO_BIN_EXE_thetadatadx-mcp-server"))
        .env("THETADATA_API_KEY", "test")
        .env("THETADATA_NEXUS_URL", format!("http://{address}"))
        .env("THETADATA_MARKET_DATA_HOST", address.ip().to_string())
        .env("THETADATA_MARKET_DATA_PORT", address.port().to_string())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("start the server");
    let mut stdin = child.stdin.take().expect("stdin");
    let mut answers = BufReader::new(child.stdout.take().expect("stdout")).lines();

    let requests = r#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"ping"}}
{"jsonrpc":"2.0","id":2,"method":"initialize","params":{}}
"#;
    stdin.write_all(requests.as_bytes()).expect("send");
    let first = answers.next().expect("an answer").expect("read");
    assert!(first.contains(r#""id":2,"#), "{first}");

    drop(stdin);
    drop(upstream);
    let rest: Vec<String> = answers.map(|line| line.expect("read")).collect();
    assert_eq!(rest.len(), 1, "{rest:?}");
    assert!(rest[0].contains(r#""id":1,"#), "{}", rest[0]);
    child.wait().expect("the server ends");
}
