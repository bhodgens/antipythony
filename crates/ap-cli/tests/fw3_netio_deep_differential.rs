//! fw3_netio_deep_differential — face-gap fleet wave 3 leaf 2 (gh #338
//! deep band + gh #354 mint-registry gate), byte-exact vs the CPython 3.14
//! reference (tests/common seam).
//!
//! gh #338 deep rows (behavior, not just dir() kind):
//!   getaddrinfo full band (v4/v6 tuples, flowinfo/scope, gaierror[8]),
//!   getnameinfo (numeric/flags dialects), if_nameindex band,
//!   create_connection (arity guard, ConnectionRefusedError[61],
//!   gaierror[8]), socket.socket TYPE face (repr, dup/detach/fileno,
//!   settimeout/gettimeout errno/ValueError dialects, bind/connect
//!   TypeError dialects), SSLSocket ctor guard + repr, SSLContext
//!   attribute/method face (security_level, TLSVersion ints,
//!   verify_mode ValueError dialect, sni_callback, session_stats),
//!   SSLError.__str__ dialect, TLSVersion _IntEnum values.
//! TLS-engine handshake rows are NOT pinned: C-07 gap (noted honestly).
//!
//! Gate companions: stdlib_modules_differential, ap-run battery (i48/io19/
//! locale reds pre-existing and ignored).

use std::process::Command;

mod common;

/// Run `src` under both interpreters; assert identical stdout + exit 0.
fn assert_differential(src: &str) {
    let py = match common::reference_or_skip() {
        Some(p) => p,
        None => return,
    };
    let expected = Command::new(py)
        .arg("-S")
        .arg("-c")
        .arg(src)
        .output()
        .expect("spawn python3.14");
    let bin = env!("CARGO_BIN_EXE_ap-run-eval");
    use std::sync::atomic::{AtomicUsize, Ordering};
    static CASE_SEQ: AtomicUsize = AtomicUsize::new(0);
    let n = CASE_SEQ.fetch_add(1, Ordering::SeqCst);
    let tmp =
        std::env::temp_dir().join(format!("ap_fw3_niod_case_{}_{}.py", std::process::id(), n));
    std::fs::write(&tmp, src).expect("write temp case");
    let actual = common::fenced_output(Command::new(bin).arg(&tmp));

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
        "stdout mismatch for:\n{src}\nref: {expected_out:?}\nimpl: {actual_out:?}"
    );
}

// ----------------------------------------------------------------- gh #338 --

#[test]
// gh #338 darwin socket-band content - the linux reference CPython diverges by
// construction (see the fw2 gh338_socket_face cfg note); macOS-only.
#[cfg(target_os = "macos")]
fn gh338_getaddrinfo_band_differential() {
    common::interpreter_gate();
    assert_differential(
        r#"
import socket
def gai(h, p, *a, **k):
    return [(t[0], t[1], t[2], t[3], t[4]) for t in socket.getaddrinfo(h, p, *a, **k)]
print(gai("127.0.0.1", 80))
print(gai("::1", 80))
print(len(gai("127.0.0.1", 0)[0]))
print(gai("127.0.0.1", "http", socket.AF_INET, socket.SOCK_STREAM, socket.IPPROTO_TCP))
try:
    socket.getaddrinfo("nonexistent.invalid", 80)
except socket.gaierror as e:
    print("gai", e.errno, str(e))
print(socket.getnameinfo(("127.0.0.1", 80), 0))
print(socket.getnameinfo(("127.0.0.1", 80), socket.NI_NUMERICHOST | socket.NI_NUMERICSERV))
print(socket.getnameinfo(("10.0.0.1", 80), 0))
try:
    socket.getnameinfo("x", 0)
except TypeError as e:
    print("tni", e)
print(socket.if_nametoindex("lo0"))
print(socket.if_indextoname(1))
try:
    socket.if_indextoname(99999)
except OSError as e:
    print("ifx", str(e))
"#,
    );
}

#[test]
fn gh338_create_connection_differential() {
    common::interpreter_gate();
    assert_differential(
        r#"
import socket
try:
    socket.create_connection()
except TypeError as e:
    print("arity", e)
try:
    socket.create_connection(("127.0.0.1", 1), timeout=0.3)
except ConnectionRefusedError as e:
    print("refused", e.errno, str(e))
try:
    socket.create_connection(("nonexistent.invalid", 80))
except socket.gaierror as e:
    print("gai", e.errno, str(e))
try:
    socket.create_connection(("127.0.0.1", 1), timeout=0.5, source_address=("127.0.0.1", 0))
except ConnectionRefusedError as e:
    print("refused2", e.errno, str(e))
"#,
    );
}

#[test]
// gh #338 darwin socket-band content - the linux reference CPython diverges by
// construction (see the fw2 gh338_socket_face cfg note); macOS-only.
#[cfg(target_os = "macos")]
fn gh338_socket_type_face_differential() {
    common::interpreter_gate();
    assert_differential(
        r#"
import socket
print(type(socket.socket).__name__)
s = socket.socket()
print(type(s).__name__, s.family, s.type, s.proto, s.fileno() > 0)
print(repr(s))
d = s.dup()
print(d.fileno() > 0, d.family == s.family)
print(s.detach() > 0)
try:
    s.recv(1)
except OSError as e:
    print("recv", e.errno, str(e))
try:
    socket.socket().send(b"x")
except OSError as e:
    print("send", e.errno, str(e))
try:
    socket.socket().sendall(b"x")
except OSError as e:
    print("sendall", e.errno, str(e))
try:
    socket.socket().accept()
except OSError as e:
    print("accept", e.errno, str(e))
try:
    socket.socket().listen()
except OSError as e:
    print("listen-never")
except Exception as e2:
    print("listen-other", str(e2))
try:
    socket.socket().recv(-1)
except ValueError as e:
    print("negrecv", e)
try:
    socket.socket().bind("x")
except TypeError as e:
    print("bindstr", e)
try:
    socket.socket().connect("x")
except TypeError as e:
    print("connstr", e)
try:
    socket.socket().settimeout(-1)
except ValueError as e:
    print("negtime", e)
try:
    socket.socket().settimeout("x")
except TypeError as e:
    print("strtime", e)
s2 = socket.socket()
s2.settimeout(2.0)
print(s2.gettimeout())
print(socket.socket().getblocking())
with socket.socket() as ctxs:
    print(ctxs.fileno() > 0)
print(socket.socket().getsockopt(socket.SOL_SOCKET, socket.SO_KEEPALIVE))
print(socket.socketpair().__class__ is socket.socket if hasattr(socket, "socketpair") else "nosockpair")
"#,
    );
}

#[test]
// gh #338 darwin socket-band content - the linux reference CPython diverges by
// construction (see the fw2 gh338_socket_face cfg note); macOS-only.
#[cfg(target_os = "macos")]
fn gh338_ssl_deep_differential() {
    common::interpreter_gate();
    assert_differential(
        r#"
import ssl
# ctor guard
try:
    ssl.SSLSocket()
except TypeError as e:
    print("ctor", e)
# SSLContext validation
try:
    ssl.SSLContext(999)
except ValueError as e:
    print("badproto", e)
try:
    ssl.SSLContext("x")
except TypeError as e:
    print("strproto", e)
c = ssl.SSLContext(ssl.PROTOCOL_TLS_CLIENT)
print(c.security_level, c.minimum_version, c.maximum_version, c.num_tickets)
print(repr(c.verify_flags), c.keylog_filename, c.sni_callback)
print(c.sslsocket_class.__name__, c.sslobject_class.__name__)
print(c.cert_store_stats())
print(c.session_stats())
print(c.get_ca_certs())
print(c.set_default_verify_paths())
print(len(c.get_ciphers()))
# TLSVersion ints
print(ssl.TLSVersion.MINIMUM_SUPPORTED, ssl.TLSVersion.MAXIMUM_SUPPORTED)
print(ssl.TLSVersion.SSLv3, ssl.TLSVersion.TLSv1_2, ssl.TLSVersion.TLSv1_3)
print(repr(ssl.TLSVersion.TLSv1_2))
# verify_mode dialects
try:
    c.verify_mode = 9
except ValueError as e:
    print("vm9", e)
try:
    c.verify_mode = "x"
except TypeError as e:
    print("vmstr", e)
try:
    c.verify_mode = ssl.CERT_NONE
except ValueError as e:
    print("vmnone", e)
# sni on client
try:
    c.set_servername_callback(lambda *a: None)
except ValueError as e:
    print("sni", e)
# wrap arg-validation
try:
    c.wrap_socket(1)
except AttributeError as e:
    print("wsint", e)
try:
    c.wrap_socket(1, server_hostname="x")
except AttributeError as e:
    print("wsint2", e)
try:
    c.wrap_bio()
except TypeError as e:
    print("bio0", e)
try:
    c.wrap_bio(1, 2)
except TypeError as e:
    print("bio12", e)
# SSLError.__str__ dialects
print(str(ssl.SSLError(1, "boom")), str(ssl.SSLError(1, 42)))
print(str(ssl.SSLError()), str(ssl.SSLError("x")))
print(repr(ssl.SSLError(1, 42)))
class E2(ssl.SSLError):
    pass
print(str(E2(1, "sub")))
# TLS engine gap (honest note; not a pass/fail row — both raise)
try:
    ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER).wrap_bio(ssl.MemoryBIO(), ssl.MemoryBIO())
except ssl.SSLError:
    print("engine-gap-raises")
print(issubclass(ssl.SSLError, OSError), ssl.SSLError.__mro__[1].__name__)
"#,
    );
}
