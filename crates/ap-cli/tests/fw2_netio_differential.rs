//! fw2_netio_differential — face-gap fleet wave 2 leaf 4 (gh #338
//! socket/select/ssl, #340 _thread/threading, #341 urllib.request, #342
//! pdb/zipimport/ftplib/secrets/gzip), byte-exact vs the CPython 3.14
//! reference (tests/common seam).
//!
//! Per-issue test fns (value/kind faces only — machine-identical bytes):
//!   gh #338 socket: EAI_*/IPPROTO_*/IPV6_*/IP_*/ETHERTYPE_*/NI_* constant
//!            values, AddressFamily/SocketKind/AddressInfo/MsgFlag enum
//!            reprs + int coercion, error-class identities, helper band.
//!   gh #338 select: kqueue/kevent type faces + poll/select cfunc kinds
//!            (gh #223 constants already green).
//!   gh #338 ssl: ALERT_DESCRIPTION_*/SSL_ERROR_*/VERIFY_*/OP_*/PROTOCOL_*/
//!            CERT_* enum values, Purpose repr, error-dialect classes,
//!            PEM round-trip, HAS_* flags.
//!   gh #340 _thread/threading: TIMEOUT_MAX, LockType/lock identity, error
//!            identity, start_new_thread spawn (shared-flag handshake),
//!            threading private band presence.
//!   gh #341 urllib.request: urlopen/Request/build_opener surface,
//!            parse_http_list/parse_keqv_list, getproxies_environment,
//!            class faces. (Request()/pathname2url excluded: pre-existing
//!            engine seams — property-setter route + map() vs
//!            dict.__missing__; see gh #341 commit message.)
//!   gh #342 pdb/zipimport/ftplib/secrets/gzip: Restart/find_function/
//!            lasti2lineno; zip64/EOCD constants + cp437_table; FTP_PORT/
//!            MAXLINE/CRLF/parse150/227/229/257; token round-trips;
//!            gzip compress/decompress roundtrip + FTEXT band + __all__
//!            (pdb.runcall excluded: CPython enters the interactive
//!            debugger and blocks on stdin).
//!
//! Gate companions: stdlib_modules_differential, ap-run battery (i48/io19/
//! locale reds pre-existing and ignored), stdlib-provenance --check.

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
        std::env::temp_dir().join(format!("ap_fw2_netio_case_{}_{}.py", std::process::id(), n));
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
// gh #338 pins DARWIN socket constants (AF_LINK/AF_SYSTEM/AF_ROUTE are macOS address
// families; the linux reference CPython has no AF_LINK) - the differential is darwin-
// content, so it runs only where the constants exist. Ubuntu CI runs this job and the
// platform CPython diverges by construction (gh #394 Linux-port lineage made the ubuntu
// job run this suite for the first time).
#[cfg(target_os = "macos")]
fn gh338_socket_face_differential() {
    common::interpreter_gate();
    assert_differential(
        r#"
import enum, socket
print(type(socket.AF_INET).__name__, int(socket.AF_INET), repr(socket.AF_INET))
print(repr(socket.AF_LINK), repr(socket.AF_SYSTEM), repr(socket.AF_ROUTE))
print(int(socket.SOCK_SEQPACKET), int(socket.SOCK_RAW), repr(socket.SOCK_DGRAM))
print(int(socket.AI_MASK), int(socket.AI_DEFAULT), int(socket.AI_V4MAPPED_CFG))
print(int(socket.MSG_NOSIGNAL), int(socket.MSG_DONTWAIT), int(socket.MSG_EOF), int(socket.MSG_WAITALL))
print(type(socket.MsgFlag).__name__, type(socket.AddressInfo).__name__)
print(socket.EAI_AGAIN, socket.EAI_BADFLAGS, socket.EAI_MAX, socket.EAI_NONAME)
print(socket.IPPROTO_ICMPV6, socket.IPPROTO_SCTP, socket.IPPROTO_RAW, socket.IPPROTO_MAX)
print(socket.IPV6_V6ONLY, socket.IPV6_RECVPKTINFO, socket.IP_RECVTTL, socket.IP_MAX_MEMBERSHIPS)
print(socket.ETHERTYPE_ARP, socket.ETHERTYPE_IPV6, socket.INADDR_UNSPEC_GROUP)
print(socket.NI_MAXHOST, socket.NI_DGRAM, socket.NI_NUMERICHOST)
print(socket.SOMAXCONN, socket.SO_REUSEPORT, socket.SO_KEEPALIVE, socket.TCP_KEEPALIVE)
print(socket.LOCAL_PEERCRED, socket.SCM_RIGHTS, socket.SYSPROTO_CONTROL, socket.PF_SYSTEM)
print(socket.TCP_CONNECTION_INFO, socket.TCP_FASTOPEN, socket.TCP_NOTSENT_LOWAT)
print(socket.IPPORT_RESERVED, socket.IPPORT_USERRESERVED)
print(socket.EAGAIN, socket.EWOULDBLOCK, socket.EBADF)
print(socket.error is OSError, socket.gaierror is not None, socket.timeout is not None)
print(socket.getprotobyname("tcp"))
print(socket.getservbyname("http"), socket.getservbyname("domain", "udp"))
print(socket.htons(0x1234), socket.ntohs(socket.htons(0xABCD)))
print(socket.getaddrinfo is not None)
print(socket.has_dualstack_ipv6(), socket.getdefaulttimeout())
print(socket._blocking_errnos, socket._LOCALHOST, socket._LOCALHOST_V6)
print(type(socket.if_nameindex).__name__)
print(socket.CMSG_LEN(0) > 0, socket.CMSG_SPACE(0) > socket.CMSG_LEN(0))
"#,
    );
}

#[test]
// gh #410: darwin-content differential (kqueue/kevent types + the KQ_* band
// do not exist on CPython-linux — AttributeError there) — runs on macOS only,
// matching the gh338_socket_face sibling above. The linux band (PIPE_BUF 4096,
// POLLWRNORM 256, POLLWRBAND 512, POLLMSG/POLLRDHUP) is covered by
// gh410_select_linux_band_differential below, which is differential on BOTH
// platforms.
#[cfg(target_os = "macos")]
fn gh338_select_face_differential() {
    common::interpreter_gate();
    assert_differential(
        r#"
import select
print(type(select.kqueue).__name__, type(select.kevent).__name__)
print(type(select.poll).__name__, type(select.select).__name__)
print(select.PIPE_BUF, select.POLLRDNORM, select.POLLRDBAND, select.POLLWRNORM, select.POLLWRBAND)
print(select.KQ_FILTER_READ, select.KQ_FILTER_WRITE, select.KQ_EV_ADD, select.KQ_EV_ONESHOT)
print(select.KQ_NOTE_DELETE, select.KQ_NOTE_FORK, select.KQ_NOTE_EXIT)
print(select.error is OSError)
print(hasattr(select, "epoll"), hasattr(select, "devpoll"))
"#,
    );
}

#[test]
// gh #410: the platform-split POLL band, differential on BOTH platforms —
// each side prints its own platform's real numbers (darwin: POLLRDNORM 64
// POLLRDBAND 128 POLLWRNORM 4 POLLWRBAND 256 PIPE_BUF 512, no POLLMSG/
// POLLRDHUP; linux: 64/128/256/512/4096 with POLLMSG 1024 POLLRDHUP 8192).
// The band membership loop lets the two reference bands differ without
// hardcoding either side, so this test runs on the ubuntu CI runner and the
// macOS dev host with the same source.
fn gh410_select_poll_band_differential() {
    common::interpreter_gate();
    assert_differential(
        r#"
import select
band = sorted(n for n in dir(select) if n.startswith("POLL") or n == "PIPE_BUF")
print(" ".join(f"{n}={getattr(select, n)}" for n in band))
print("POLLMSG" in dir(select), "POLLRDHUP" in dir(select))
"#,
    );
}

#[test]
// gh #410: the kqueue OBJECT disposition, differential on BOTH platforms —
// darwin: the kqueue/kevent types exist and construct; linux: CPython raises
// AttributeError for select.kqueue (no kqueue face at all; DefaultSelector is
// EpollSelector) and our module matches by construction (the types are minted
// only under cfg(target_os = "macos")). selectors.DefaultSelector is
// KqueueSelector on darwin, EpollSelector on linux — both sides print their
// own reference's answer.
fn gh410_kqueue_object_disposition_differential() {
    common::interpreter_gate();
    assert_differential(
        r#"
import select, selectors
print(hasattr(select, "kqueue"), hasattr(select, "kevent"))
print("KQ_FILTER_READ" in dir(select))
try:
    select.kqueue
    print("kqueue: present")
except AttributeError as e:
    print("kqueue:", e)
print(selectors.DefaultSelector.__name__)
"#,
    );
}

#[test]
fn gh338_ssl_face_differential() {
    common::interpreter_gate();
    assert_differential(
        r#"
import enum, ssl
print(int(ssl.ALERT_DESCRIPTION_CLOSE_NOTIFY), int(ssl.ALERT_DESCRIPTION_BAD_RECORD_MAC))
print(int(ssl.ALERT_DESCRIPTION_UNKNOWN_PSK_IDENTITY), int(ssl.ALERT_DESCRIPTION_USER_CANCELLED))
print(repr(ssl.AlertDescription.ALERT_DESCRIPTION_HANDSHAKE_FAILURE))
print(len(ssl.AlertDescription.__members__))
print(int(ssl.SSL_ERROR_SSL), int(ssl.SSL_ERROR_WANT_READ), int(ssl.SSL_ERROR_ZERO_RETURN), int(ssl.SSL_ERROR_INVALID_ERROR_CODE))
print(repr(ssl.SSLErrorNumber.SSL_ERROR_SYSCALL))
print(int(ssl.CERT_NONE), int(ssl.CERT_REQUIRED), type(ssl.CERT_REQUIRED).__name__, repr(ssl.CERT_OPTIONAL))
print(int(ssl.VERIFY_X509_STRICT), int(ssl.VERIFY_X509_PARTIAL_CHAIN), repr(ssl.VerifyFlags.VERIFY_DEFAULT))
print(int(ssl.OP_NO_SSLv3), int(ssl.OP_NO_TLSv1_3), int(ssl.OP_ALL > 0), repr(ssl.Options.OP_NO_COMPRESSION))
print(int(ssl.PROTOCOL_TLS_CLIENT), int(ssl.PROTOCOL_TLS_SERVER), repr(ssl._SSLMethod.PROTOCOL_TLS))
print(ssl.get_protocol_name(2), ssl.get_protocol_name(771), ssl.get_protocol_name(999))
print(ssl.HAS_SNI, ssl.HAS_TLSv1_3, ssl.HAS_SSLv2, ssl.HAS_ALPN, ssl.HAS_NPN, ssl.HAS_PHA, ssl.HAS_PSK)
print(ssl.HAS_NEVER_CHECK_COMMON_NAME, ssl.HAS_ECDH)
print(issubclass(ssl.SSLError, OSError), issubclass(ssl.SSLCertVerificationError, ValueError))
print(ssl.CertificateError is ssl.SSLCertVerificationError)
print(repr(ssl.Purpose.SERVER_AUTH), repr(ssl.Purpose.CLIENT_AUTH))
print(ssl.CHANNEL_BINDING_TYPES)
pem = "-----BEGIN CERTIFICATE-----\nZm9v\n-----END CERTIFICATE-----\n"
der = ssl.PEM_cert_to_DER_cert(pem)
print(der, ssl.DER_cert_to_PEM_cert(der).startswith(ssl.PEM_HEADER))
print(ssl.PEM_HEADER, ssl.PEM_FOOTER)
print(ssl._DEFAULT_CIPHERS.startswith("@SECLEVEL"), ssl.socket_error is OSError)
print(ssl.SSLSession is not None, ssl.DefaultVerifyPaths is not None)
print(ssl.SSLSocket is not None, ssl.SSLObject is not None, ssl.MemoryBIO is not None)
print(ssl.SSLContext(ssl.PROTOCOL_TLS_CLIENT).verify_mode, ssl.SSLContext(ssl.PROTOCOL_TLS_CLIENT).protocol)
print(ssl.RAND_bytes(4) is not None, ssl.RAND_status() == 1)
"#,
    );
}

// ----------------------------------------------------------------- gh #340 --

#[test]
fn gh340_thread_face_differential() {
    common::interpreter_gate();
    assert_differential(
        r#"
import _thread, threading
print(_thread.TIMEOUT_MAX, threading.TIMEOUT_MAX)
print(_thread.LockType.__name__, type(_thread.allocate_lock()).__name__)
print(_thread.error is RuntimeError, _thread.exit is not None)
print(hasattr(_thread, "start_new_thread"), hasattr(_thread, "start_new"))
print(hasattr(_thread, "exit_thread"), hasattr(_thread, "interrupt_main"))
print(_thread.stack_size() >= 0, _thread.get_ident() != 0)
print(_thread.get_native_id() > 0)
print(_thread._is_main_interpreter, _thread._NAME_MAXLEN > 0)
print(threading._os is not None, threading._sys is not None)
print(threading.__excepthook__ is not None, threading._counter is not None)
print(threading._is_main_interpreter, threading._get_main_thread_ident() != 0)
print(threading._register_atexit is not None)
import time
done = []
def worker(flag):
    done.append(flag)
t_ident = _thread.start_new_thread(worker, (42,))
deadline = time.time() + 5
while not done and time.time() < deadline:
    time.sleep(0.01)
print(done == [42], t_ident != 0)
"#,
    );
}

// ----------------------------------------------------------------- gh #341 --

#[test]
fn gh341_urllib_request_face_differential() {
    common::interpreter_gate();
    assert_differential(
        r#"
import urllib.request as r
print(hasattr(r, "urlopen"), hasattr(r, "build_opener"), hasattr(r, "install_opener"))
print(hasattr(r, "urlretrieve"), hasattr(r, "urlcleanup"), hasattr(r, "Request"))
print(r.Request is not None, r.OpenerDirector is not None, r.URLError is not None)
print(r.HTTPError is not None, r.HTTPHandler is not None, r.HTTPSHandler is not None)
print(r.FileHandler is not None, r.FTPHandler is not None, r.ProxyHandler is not None)
print(r.HTTPCookieProcessor is not None, r.UnknownHandler is not None, r.DataHandler is not None)
print(r.BaseHandler is not None, r.HTTPRedirectHandler is not None)
print(r.HTTPBasicAuthHandler is not None, r.HTTPDigestAuthHandler is not None)
print(r.HTTPPasswordMgr is not None, r.HTTPPasswordMgrWithDefaultRealm is not None)
print(r.addinfourl is not None, r.ftpwrapper is not None, r.ContentTooShortError is not None)
print(r.__version__)
print(r.parse_http_list('a, "b, c", d'), r.parse_keqv_list(["k=v", 'j="q"']))
import os
os.environ["http_proxy"] = "http://1.2.3.4:8080"
print(r.getproxies().get("http"))
print(r.proxy_bypass("localhost") in (0, False, True))
print(r.thishost is not None, r._localhost is not None)
print(r._have_ssl in (True, False), r.ftperrors is not None)
"#,
    );
}

// ----------------------------------------------------------------- gh #342 --

#[test]
fn gh342_pdb_face_differential() {
    common::interpreter_gate();
    assert_differential(
        r#"
import pdb
print(pdb.Restart.__module__, pdb.Pdb is not None)
print(pdb.find_function.__name__, pdb.lasti2lineno.__name__, pdb.runctx.__name__)
print(pdb._post_mortem is not None, pdb.set_trace_async is not None)
print(pdb._PdbClient is not None, pdb._PdbServer is not None)
print(pdb._ExecutableTarget is not None, pdb._ModuleTarget is not None)
print(pdb.CodeType is not None, pdb.ExitStack is not None, pdb.bdb is not None)
print(pdb.deprecated is not None, pdb.TESTCMD == "import x; x.main()")
# pdb.runcall() runs the callable under the interactive debugger (CPython blocks on stdin) — excluded; the face-only surface is asserted above.
"#,
    );
}

#[test]
fn gh342_zipimport_face_differential() {
    common::interpreter_gate();
    assert_differential(
        r#"
import zipimport as zi
print(zi.STRING_END_ARCHIVE, zi.STRING_END_LOCATOR_64, zi.STRING_END_ZIP_64)
print(zi.END_CENTRAL_DIR_SIZE, zi.END_CENTRAL_DIR_SIZE_64, zi.END_CENTRAL_DIR_LOCATOR_SIZE_64)
print(zi.MAX_COMMENT_LEN, zi.MAX_UINT32, zi.ZIP64_EXTRA_TAG)
print(len(zi.cp437_table), zi.alt_path_sep, zi.path_sep)
print(zi._unpack_uint16(b"\x01\x02"), zi._unpack_uint32(b"\x01\x02\x03\x04"))
print(zi.zipimporter.__name__, zi.ZipImportError.__module__)
try:
    zi.zipimporter("/no/such.zip")
except zi.ZipImportError:
    print("zipimporterror-ok")
print(zi.marshal is not None, zi.sys is not None, zi.time is not None, zi._imp is not None)
print(zi._importing_zlib)
"#,
    );
}

#[test]
fn gh342_ftplib_face_differential() {
    common::interpreter_gate();
    assert_differential(
        r#"
import ftplib as f
print(f.FTP_PORT, f.MAXLINE, repr(f.CRLF), repr(f.B_CRLF), f.MSG_OOB)
print(f.error_reply.__module__, f.all_errors is not None)
print(f.parse150("150 Opening data connection."))
print(f.parse227("227 Entering Passive Mode (127,0,0,1,4,18)"))
print(f.parse229("229 Entering Extended Passive Mode (|||1947|)", "peer"))
print(f.parse257('257 "/pub" is current directory'))
print(f.FTP is not None, f.FTP_TLS is not None, f.ftpcp.__name__, f.print_line.__name__)
print(f._GLOBAL_DEFAULT_TIMEOUT is not None)
"#,
    );
}

#[test]
fn gh342_secrets_face_differential() {
    common::interpreter_gate();
    assert_differential(
        r#"
import secrets as s
print(len(s.token_hex(8)), len(s.token_bytes(16)), len(s.token_urlsafe(16)))
print(type(s.randbits).__name__, type(s.choice).__name__)
print(s.DEFAULT_ENTROPY, s.randbits(8) >= 0, s.choice([7]) == 7)
print(s.compare_digest(b"a", b"a"), s.compare_digest(b"a", b"b"))
print(s.SystemRandom is not None, s._sysrand is not None)
print(sorted(s.__all__))
"#,
    );
}

#[test]
fn gh342_gzip_face_differential() {
    common::interpreter_gate();
    assert_differential(
        r#"
import gzip as g
data = b"hello world hello world hello world"
print(g.decompress(g.compress(data)) == data)
print(g.FTEXT, g.FHCRC, g.FEXTRA, g.FNAME, g.FCOMMENT)
print(repr(g.READ), repr(g.WRITE), g.READ_BUFFER_SIZE)
print(g._COMPRESS_LEVEL_BEST, g._COMPRESS_LEVEL_FAST, g._COMPRESS_LEVEL_TRADEOFF)
print(g.BadGzipFile.__mro__[1].__name__)
print(g.__all__)
print(type(g.GzipFile).__name__)
print(g._read_exact.__name__, g.write32u.__name__, g.main.__name__)
print(g._PaddedFile is not None, g._GzipReader is not None, g._WriteBufferStream is not None)
"#,
    );
}
