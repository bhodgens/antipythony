//! t8_httpx_roundtrip_differential — gh #603 (T8 httpx stretch tier): LIVE
//! HTTP/1.1 round-trip band. Each arm starts a tiny threaded HTTP/1.1
//! server on an EPHEMERAL 127.0.0.1 port from the test itself (stdlib
//! socket faces only — no external network), then drives real httpx
//! 0.28.1 requests through it and prints the machine-comparable response
//! faces. The identical script runs under the CPython 3.14 reference AND
//! this engine; stdout must match byte-for-byte.
//!
//! The server arms pin distinct ports per arm (each test binds its own
//! listener before spawning its client) so the two interpreter arms never
//! interleave connections on one listener.
//!
//! Product faces this band landed (each was a live round-trip divergence):
//! - del f.<name> on a python function (click decorators: del
//!   f.__click_params__ — classes.rs function attr-del arm).
//! - isinstance(x, typing.Mapping) — typing alias targets delegate through
//!   their class-level __origin__ (interp.rs class_isinstance).
//! - REAL loopback socket data-path faces (socket band): _ap_bind_listen /
//!   _ap_accept / _ap_dial / _ap_send / _ap_recv / _ap_close — the gh #338
//!   connect-probe posture is kept for connect()'s errno dialects, and the
//!   live fds ride the new faces; the vendored socket shim routes
//!   bind/connect/accept/send/recv/fileno through them.
//! - _ap_connect's v4 loopback probe targets the TRUE destination (the old
//!   ::1 remap refused real 127.0.0.1 listeners).
//! - create_connection dials the REQUESTED endpoint (not the inert
//!   getaddrinfo placeholder).
//! - select()-gated shim recv (a blocking native recv on the main engine
//!   thread never wakes when a worker thread writes later).
//! - socket fileno() reports the LIVE kernel fd for connected/listening
//!   sockets (httpcore's wait_writable polls it).
//! - socketserver._SocketWriter.closed (BufferedIOBase inheritance).
//! - socket.makefile serves a pure-Python buffered file object (the engine
//!   io.BufferedReader is a native face that ignores user raw.readinto).
//! - bytes partition/rpartition/expandtabs/removeprefix/removesuffix/
//!   casefold + the bytes is* predicate family (urllib.parse
//!   _NetlocResultMixinBase.port runs b"1".isdigit()).
//! - re over bytearray subjects (h11 ReceiveBuffer) — bytes-like coercion
//!   in re_str_arg AND bytes GROUP TEXT (gh #416 posture extended).
//! - bytearray del-slice / del-index (h11's `del self._data[:count]`).
//!
//! Gate companions: ap-run --lib; async_with_differential; fmt --all.
//!
//! SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception

use std::process::Command;

mod common;

/// The httpx staging (host pip site-packages) — both arms import the
/// identical tree via the ANTIPTYHONY_PATH seam.
const SITE: &str = "/opt/homebrew/lib/python3.14/site-packages";

fn httpx_available() -> bool {
    std::path::Path::new(SITE).join("httpx").is_dir()
}

/// Run `src` under both interpreters; assert identical stdout + exit code.
/// The source must start its own server(s) on ephemeral ports and print
/// only machine-comparable faces (no raw port numbers).
fn assert_roundtrip(src: &str) {
    let py = match common::reference_or_skip() {
        Some(p) => p,
        None => return,
    };
    if !httpx_available() {
        eprintln!("SKIP: httpx staging absent");
        return;
    }

    let tmp = std::env::temp_dir().join(format!(
        "ap_t8_rt_{}_{}.py",
        std::process::id(),
        CASE_SEQ.fetch_add(1, std::sync::atomic::Ordering::SeqCst)
    ));
    std::fs::write(&tmp, src).expect("write temp case");

    let expected = Command::new(py)
        .arg(&tmp)
        .env("ANTIPTYHONY_PATH", SITE)
        .env("PYTHONPATH", SITE)
        .output()
        .expect("spawn python3.14");

    let bin = env!("CARGO_BIN_EXE_ap-run-eval");
    let actual = common::fenced_output(Command::new(bin).arg(&tmp).env("ANTIPTYHONY_PATH", SITE));

    let expected_out = String::from_utf8_lossy(&expected.stdout).to_string();
    let actual_out = String::from_utf8_lossy(&actual.stdout).to_string();
    assert_eq!(
        expected.status.code(),
        actual.status.code(),
        "exit code mismatch for:\n{src}\nref-stderr: {}\nimpl-stderr: {}",
        String::from_utf8_lossy(&expected.stderr),
        String::from_utf8_lossy(&actual.stderr),
    );
    assert_eq!(
        expected_out, actual_out,
        "stdout byte mismatch for:\n{src}\n-- expected --\n{expected_out}-- actual --\n{actual_out}\nref-stderr: {}\nimpl-stderr: {}",
        String::from_utf8_lossy(&expected.stderr),
        String::from_utf8_lossy(&actual.stderr),
    );
}

use std::sync::atomic::{AtomicUsize, Ordering};
static CASE_SEQ: AtomicUsize = AtomicUsize::new(0);

/// The shared tiny HTTP/1.1 server (worker thread) + client shape. The
/// server speaks raw HTTP/1.1 over the stdlib socket faces; the client is
/// real httpx. Server body comes in per-arm so each arm pins its faces.
const SERVER_PRELUDE: &str = r#"
import socket, threading

def serve_requests(srv_fd, handler, max_requests):
    """Tiny HTTP/1.1 server on a REAL loopback listener (worker thread).
    `handler(method, path, headers, body) -> (status, reason, headers, body)`.
    Answers `max_requests` requests then returns."""
    ls = socket.socket()
    ls.bind(("127.0.0.1", 0))
    port = ls.getsockname()[1]
    for _ in range(max_requests):
        conn, addr = ls.accept()
        f = conn.makefile("rb", -1)
        line = f.readline()
        parts = line.split()
        method, path = parts[0], parts[1]
        headers = {}
        while True:
            hl = f.readline()
            if hl in (b"\r\n", b"\n", b""):
                break
            k, _, v = hl.partition(b":")
            headers[k.strip().lower()] = v.strip()
        body = b""
        if b"content-length" in headers:
            body = f.read(int(headers[b"content-length"]))
        status, reason, rheaders, rbody = handler(method, path, headers, body)
        head = b"HTTP/1.1 %d %s\r\n" % (status, reason)
        for hk, hv in rheaders:
            head += hk + b": " + hv + b"\r\n"
        head += b"content-length: %d\r\n\r\n" % len(rbody)
        conn.sendall(head + rbody)
        conn.close()
    return port
"#;

/// Arm 1: httpx GET — status line + headers + JSON body round-trip.
#[test]
fn t8_httpx_get_roundtrip() {
    common::interpreter_gate();
    assert_roundtrip(&format!(
        r#"{SERVER_PRELUDE}
import httpx

def handler(method, path, headers, body):
    return (200, b"OK", [(b"content-type", b"application/json"), (b"x-t8-marker", b"get-ok")],
            b'{{"ok": true, "path": "%s"}}' % path)

port = serve_requests(srv_fd, handler, 1)
r = httpx.get("http://127.0.0.1:%d/hello?x=1" % port)
print("status:", r.status_code)
print("reason:", r.reason_phrase)
print("ct:", r.headers.get("content-type"))
print("marker:", r.headers.get("x-t8-marker"))
print("body:", r.text)
print("json:", r.json()["ok"], r.json()["path"])
print("http-version:", r.http_version)
"#,
    ));
}

/// Arm 2: httpx POST with a JSON body — request-body serialization +
/// echo response.
#[test]
fn t8_httpx_post_roundtrip() {
    common::interpreter_gate();
    assert_roundtrip(&format!(
        r#"{SERVER_PRELUDE}
import httpx

def handler(method, path, headers, body):
    print("srv-saw:", method, path, headers.get(b"content-type"), body)
    return (201, b"Created", [(b"content-type", b"application/json")],
            b'{{"echo_len": %d}}' % len(body))

port = serve_requests(srv_fd, handler, 1)
r = httpx.post("http://127.0.0.1:%d/echo" % port, json={{"k": "v", "n": 7}})
print("status:", r.status_code)
print("body:", r.text)
print("json:", r.json()["echo_len"])
"#,
    ));
}

/// Arm 3: httpx PUT with raw content — byte-exact payload through sendall.
#[test]
fn t8_httpx_put_roundtrip() {
    common::interpreter_gate();
    assert_roundtrip(&format!(
        r#"{SERVER_PRELUDE}
import httpx

def handler(method, path, headers, body):
    return (200, b"OK", [(b"content-type", b"text/plain")], b"got:" + body)

port = serve_requests(srv_fd, handler, 1)
r = httpx.put("http://127.0.0.1:%d/put" % port, content=b"raw-payload-123")
print("status:", r.status_code)
print("ct:", r.headers.get("content-type"))
print("body:", r.text)
"#,
    ));
}

/// Arm 4: httpx DELETE — body-less 204 response face.
#[test]
fn t8_httpx_delete_roundtrip() {
    common::interpreter_gate();
    assert_roundtrip(&format!(
        r#"{SERVER_PRELUDE}
import httpx

def handler(method, path, headers, body):
    return (204, b"No Content", [], b"")

port = serve_requests(srv_fd, handler, 1)
r = httpx.delete("http://127.0.0.1:%d/gone" % port)
print("status:", r.status_code)
print("body:", repr(r.text))
print("is-error:", r.is_error)
"#,
    ));
}

/// Arm 5: status-line diversity — 404 with a reason phrase, plus the
/// response-header iteration face.
#[test]
fn t8_httpx_status_faces_roundtrip() {
    common::interpreter_gate();
    assert_roundtrip(&format!(
        r#"{SERVER_PRELUDE}
import httpx

def handler(method, path, headers, body):
    return (404, b"Not Found", [(b"content-type", b"text/plain")], b"nope")

port = serve_requests(srv_fd, handler, 1)
r = httpx.get("http://127.0.0.1:%d/nope" % port)
print("status:", r.status_code)
print("reason:", r.reason_phrase)
print("is-error:", r.is_error)
print("is-success:", r.is_success)
print("body:", r.text)
print("header-names:", sorted(r.headers.keys()))
"#,
    ));
}
