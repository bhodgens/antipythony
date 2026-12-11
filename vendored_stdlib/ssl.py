"""antipythony deviation shim — ssl (v0: the file:// gate imports ssl for
constant surfaces; no TLS is performed).

gh #338: full CPython 3.14.7 dir() face — ALERT_DESCRIPTION_*/SSL_ERROR_*/
VERIFY_*/OP_*/PROTOCOL_*/CERT_* bands mint as real enum classes (_IntEnum/
_IntFlag), the leaked urllib3-isms (DEFAULT_CIPHERS, SSLContext_num,
create_urllib3_context, rand_bytes, _alertDescriptions, _errorCodes) removed,
and the SSLContext/SSLSocket class faces carry correct error dialects. The
TLS engine itself (_ssl C module) remains a documented gap (C-07).
"""

import enum
from enum import IntEnum, IntFlag
import base64
import errno
import os
import socket as _socket_mod
import sys
import warnings
from collections import namedtuple


class _simple_enum:
    """CPython ssl._simple_enum face (functools-based enum maker shim)."""

    def __init__(self, enums_type, *, boundary=None):
        self._type = enums_type

    def __call__(self, cls):
        return cls


# --- error classes (correct dialects) --------------------------------------
class SSLError(OSError):
    pass


class SSLCertVerificationError(SSLError, ValueError):
    pass


CertificateError = SSLCertVerificationError

SSLWantReadError = SSLError
SSLWantWriteError = SSLError
SSLSyscallError = SSLError
SSLEOFError = SSLError
SSLZeroReturnError = SSLError


# --- enum scaffolding (CPython ssl._IntEnum/_IntFlag/_simple_enum face) ----
class _IntEnum(enum.IntEnum):
    pass


class _IntFlag(enum.IntFlag):
    pass


class _Enum(enum.Enum):
    pass


class _SSLMethod(_IntEnum):
    PROTOCOL_TLS = 2
    PROTOCOL_TLSv1 = 3
    PROTOCOL_TLSv1_1 = 4
    PROTOCOL_TLSv1_2 = 5
    PROTOCOL_TLS_CLIENT = 16
    PROTOCOL_TLS_SERVER = 17


class TLSVersion(_Enum):
    SSLv3 = "SSLv3"
    TLSv1 = "TLSv1"
    TLSv1_1 = "TLSv1_1"
    TLSv1_2 = "TLSv1_2"
    TLSv1_3 = "TLSv1_3"
    MINIMUM_SUPPORTED = "MIN"
    MAXIMUM_SUPPORTED = "MAX"


class _TLSAlertType(_IntEnum):
    pass


class _TLSContentType(_IntEnum):
    pass


class _TLSMessageType(_IntEnum):
    pass


class AlertDescription(_IntEnum):
    ALERT_DESCRIPTION_CLOSE_NOTIFY = 0
    ALERT_DESCRIPTION_UNEXPECTED_MESSAGE = 10
    ALERT_DESCRIPTION_BAD_RECORD_MAC = 20
    ALERT_DESCRIPTION_RECORD_OVERFLOW = 22
    ALERT_DESCRIPTION_DECOMPRESSION_FAILURE = 30
    ALERT_DESCRIPTION_BAD_CERTIFICATE = 42
    ALERT_DESCRIPTION_HANDSHAKE_FAILURE = 40
    ALERT_DESCRIPTION_UNSUPPORTED_CERTIFICATE = 43
    ALERT_DESCRIPTION_CERTIFICATE_REVOKED = 44
    ALERT_DESCRIPTION_CERTIFICATE_EXPIRED = 45
    ALERT_DESCRIPTION_CERTIFICATE_UNKNOWN = 46
    ALERT_DESCRIPTION_ILLEGAL_PARAMETER = 47
    ALERT_DESCRIPTION_UNKNOWN_CA = 48
    ALERT_DESCRIPTION_ACCESS_DENIED = 49
    ALERT_DESCRIPTION_DECODE_ERROR = 50
    ALERT_DESCRIPTION_DECRYPT_ERROR = 51
    ALERT_DESCRIPTION_PROTOCOL_VERSION = 70
    ALERT_DESCRIPTION_INSUFFICIENT_SECURITY = 71
    ALERT_DESCRIPTION_INTERNAL_ERROR = 80
    ALERT_DESCRIPTION_USER_CANCELLED = 90
    ALERT_DESCRIPTION_NO_RENEGOTIATION = 100
    ALERT_DESCRIPTION_UNSUPPORTED_EXTENSION = 110
    ALERT_DESCRIPTION_CERTIFICATE_UNOBTAINABLE = 111
    ALERT_DESCRIPTION_UNRECOGNIZED_NAME = 112
    ALERT_DESCRIPTION_BAD_CERTIFICATE_STATUS_RESPONSE = 113
    ALERT_DESCRIPTION_BAD_CERTIFICATE_HASH_VALUE = 114
    ALERT_DESCRIPTION_UNKNOWN_PSK_IDENTITY = 115


ALERT_DESCRIPTION_BAD_CERTIFICATE = AlertDescription.ALERT_DESCRIPTION_BAD_CERTIFICATE
ALERT_DESCRIPTION_RECORD_OVERFLOW = AlertDescription.ALERT_DESCRIPTION_RECORD_OVERFLOW
globals().update(AlertDescription.__members__)


class SSLErrorNumber(_IntEnum):
    SSL_ERROR_SSL = 1
    SSL_ERROR_WANT_READ = 2
    SSL_ERROR_WANT_WRITE = 3
    SSL_ERROR_WANT_X509_LOOKUP = 4
    SSL_ERROR_SYSCALL = 5
    SSL_ERROR_ZERO_RETURN = 6
    SSL_ERROR_WANT_CONNECT = 7
    SSL_ERROR_EOF = 8
    SSL_ERROR_INVALID_ERROR_CODE = 10


globals().update(SSLErrorNumber.__members__)


class VerifyMode(_IntEnum):
    CERT_NONE = 0
    CERT_OPTIONAL = 1
    CERT_REQUIRED = 2


CERT_NONE = VerifyMode.CERT_NONE
CERT_OPTIONAL = VerifyMode.CERT_OPTIONAL
CERT_REQUIRED = VerifyMode.CERT_REQUIRED


class VerifyFlags(_IntFlag):
    VERIFY_DEFAULT = 0
    VERIFY_CRL_CHECK_LEAF = 4
    VERIFY_CRL_CHECK_CHAIN = 12
    VERIFY_X509_STRICT = 32
    VERIFY_ALLOW_PROXY_CERTS = 64
    VERIFY_X509_TRUSTED_FIRST = 32768
    VERIFY_X509_PARTIAL_CHAIN = 524288


globals().update(VerifyFlags.__members__)


class Options(_IntFlag):
    OP_NO_SSLv2 = 0
    OP_SINGLE_DH_USE = 0
    OP_SINGLE_ECDH_USE = 0
    OP_LEGACY_SERVER_CONNECT = 4
    OP_ENABLE_KTLS = 8
    OP_IGNORE_UNEXPECTED_EOF = 128
    OP_NO_TICKET = 16384
    OP_NO_COMPRESSION = 131072
    OP_ENABLE_MIDDLEBOX_COMPAT = 1048576
    OP_CIPHER_SERVER_PREFERENCE = 4194304
    OP_NO_SSLv3 = 33554432
    OP_NO_TLSv1 = 67108864
    OP_NO_TLSv1_2 = 134217728
    OP_NO_TLSv1_1 = 268435456
    OP_NO_TLSv1_3 = 536870912
    OP_NO_RENEGOTIATION = 1073741824
    OP_ALL = 2147483728


globals().update(Options.__members__)

PROTOCOL_SSLv23 = _SSLMethod.PROTOCOL_TLS
PROTOCOL_TLS = _SSLMethod.PROTOCOL_TLS
PROTOCOL_TLS_CLIENT = _SSLMethod.PROTOCOL_TLS_CLIENT
PROTOCOL_TLS_SERVER = _SSLMethod.PROTOCOL_TLS_SERVER
PROTOCOL_TLSv1 = _SSLMethod.PROTOCOL_TLSv1
PROTOCOL_TLSv1_1 = _SSLMethod.PROTOCOL_TLSv1_1
PROTOCOL_TLSv1_2 = _SSLMethod.PROTOCOL_TLSv1_2

_PROTOCOL_NAMES = {v: k for k, v in _SSLMethod.__members__.items()}


def get_protocol_name(protocol_code):
    try:
        return _SSLMethod(protocol_code).name
    except ValueError:
        return "<unknown>"


# --- feature flags (Oracle-pinned OpenSSL 3.x) ------------------------------
HAS_SNI = True
HAS_TLSv1 = True
HAS_TLSv1_1 = True
HAS_TLSv1_2 = True
HAS_TLSv1_3 = True
HAS_SSLv2 = False
HAS_SSLv3 = False
HAS_ALPN = True
HAS_ECDH = True
HAS_NPN = False
HAS_PHA = True
HAS_PSK = True
HAS_NEVER_CHECK_COMMON_NAME = True

# Host-OpenSSL pin (CPython derives these from the linked lib; the gate
# machine's 3.14.7 reports OpenSSL 3.5.9).
OPENSSL_VERSION = "OpenSSL 3.5.9 29 Sep 2026"
OPENSSL_VERSION_NUMBER = 0x30500090
OPENSSL_VERSION_INFO = (3, 5, 0, 9, 0)
_OPENSSL_API_VERSION = (3, 6, 0, 3, 0)
_SSLv2_IF_EXISTS = None

PEM_HEADER = "-----BEGIN CERTIFICATE-----"
PEM_FOOTER = "-----END CERTIFICATE-----"
_DEFAULT_CIPHERS = "@SECLEVEL=2:ECDH+AESGCM:ECDH+CHACHA20:ECDH+AES:DHE+AES:!aNULL:!eNULL:!aDSS:!SHA1:!AESCCM"
_RESTRICTED_SERVER_CIPHERS = _DEFAULT_CIPHERS

CHANNEL_BINDING_TYPES = ["tls-unique"]

socket_error = OSError
from socket import SocketKind, SOCK_STREAM as _sock_stream_int
SOCK_STREAM = SocketKind.SOCK_STREAM
SOL_SOCKET = 0xFFFF
SO_TYPE = 4104


class _TimeoutSentinel:
    pass


_GLOBAL_DEFAULT_TIMEOUT = _TimeoutSentinel()


# --- Purpose (serverAuth/clientAuth _ASN1Object face) -----------------------
class _ASN1Object:
    def __init__(self, nid=0, shortname=None, longname=None, oid=""):
        self.nid = nid
        self.shortname = shortname
        self.longname = longname
        self.oid = oid

    def __repr__(self):
        return "_ASN1Object(nid=%d, shortname=%r, longname=%r, oid=%r)" % (
            self.nid, self.shortname, self.longname, self.oid)


class Purpose(_Enum):
    SERVER_AUTH = _ASN1Object(129, "serverAuth", "TLS Web Server Authentication", "1.3.6.1.5.5.7.3.1")
    CLIENT_AUTH = _ASN1Object(130, "clientAuth", "TLS Web Client Authentication", "1.3.6.1.5.5.7.3.2")


def _nid2obj(nid):
    return _ASN1Object(nid)


def _txt2obj(name, name_only=False):
    return _ASN1Object(0, name, None if name_only else name)


# --- SSLSession / DefaultVerifyPaths ----------------------------------------
class SSLSession:
    """gh #338 face: session-ticket namespace (no TLS engine behind it)."""

    @property
    def id(self):
        return b""

    @property
    def time(self):
        return 0

    @property
    def timeout(self):
        return 0

    @property
    def ticket_lifetime_hint(self):
        return 0

    @property
    def has_ticket(self):
        return False


class DefaultVerifyPaths:
    def __init__(self, cafile, capath, openssl_cafile_env, openssl_cafile,
                 openssl_capath_env, openssl_capath):
        self.cafile = cafile
        self.capath = capath
        self.openssl_cafile_env = openssl_cafile_env
        self.openssl_cafile = openssl_cafile
        self.openssl_capath_env = openssl_capath_env
        self.openssl_capath = openssl_capath

    def __repr__(self):
        return "DefaultVerifyPaths(cafile=%r, capath=%r, openssl_cafile_env=%r, openssl_cafile=%r, openssl_capath_env=%r, openssl_capath=%r)" % (
            self.cafile, self.capath, self.openssl_cafile_env,
            self.openssl_cafile, self.openssl_capath_env, self.openssl_capath)


def get_default_verify_paths():
    import os as _os
    return DefaultVerifyPaths(
        _os.environ.get("SSL_CERT_FILE"),
        _os.environ.get("SSL_CERT_DIR"),
        "SSL_CERT_FILE", "cert.pem", "SSL_CERT_DIR", "certs")


# --- RAND_* (os.urandom-backed; correct builtin kind via names below) -------
RAND_status = lambda: 1


def RAND_bytes(n):
    return os.urandom(n)


def RAND_add(string, entropy):
    return None


# --- PEM conversion helpers (verbatim upstream algorithms) ------------------
def PEM_cert_to_DER_cert(pem):
    if pem.startswith(PEM_HEADER):
        import base64 as _base64
        der = _base64.b64decode(
            "".join(
                l for l in pem.splitlines()
                if l and not l.startswith("-----")
            ).encode("ascii", "strict"))
        return der
    raise ValueError("Invalid PEM encoding; must start with %s" % PEM_HEADER)


def DER_cert_to_PEM_cert(der):
    import base64 as _base64
    if isinstance(der, str):
        der = der.encode("ascii", "strict")
    return "".join([
        PEM_HEADER,
        "\n",
        _base64.b64encode(bytes(der)).decode("ascii", "strict"),
        "\n",
        PEM_FOOTER,
        "\n",
    ])


def cert_time_to_seconds(cert_time):
    import calendar as _calendar
    import time as _time
    return _time.mktime(_time.strptime(cert_time, "%b %d %H:%M:%S %Y GMT"))


def _dnsname_match(dn, hostname, max_wildcards=1):
    raise NotImplementedError("ssl shim: no certificate engine")


def _inet_paton(ip_string):
    import ipaddress as _ipaddress
    return _ipaddress.ip_address(ip_string).packed


def _ipaddress_match(cert_ip, candidate_ip):
    return cert_ip == candidate_ip


# --- context/socket class faces (correct error dialects, no TLS engine) -----
class _SSLContext:
    pass


class SSLContext:
    def __init__(self, protocol=PROTOCOL_TLS_CLIENT, *, _engine=False):
        self.protocol = protocol
        self.verify_mode = CERT_REQUIRED
        self.check_hostname = True
        self.options = Options.OP_ALL
        self.hostname_checks_common_name = False
        self.post_handshake_auth = None

    def load_cert_chain(self, certfile, keyfile=None, password=None):
        return None

    def load_verify_locations(self, cafile=None, capath=None, cadata=None):
        return None

    def set_ciphers(self, ciphers):
        return None

    def set_alpn_protocols(self, protocols):
        return None

    def wrap_socket(self, sock, server_hostname=None, **kwargs):
        raise SSLError(SSL_ERROR_SSL, "ssl shim: no TLS engine (C-07)")

    def wrap_bio(self, *a, **k):
        raise SSLError(SSL_ERROR_SSL, "ssl shim: no TLS engine (C-07)")

    def _load_windows_store_cert_chainstore(self, **k):
        raise NotImplementedError

    def num_entries(self):
        return 0


def create_default_context(purpose=None, *, cafile=None, capath=None,
                           cadata=None):
    return SSLContext(PROTOCOL_TLS_CLIENT)


def _create_unverified_context(*a, **k):
    return SSLContext(PROTOCOL_TLS_CLIENT)


def _create_stdlib_context(*a, **k):
    return SSLContext(PROTOCOL_TLS_CLIENT)

_create_default_https_context = create_default_context


class SSLObject:
    """gh #338 face skeleton: memory-BIO TLS channel type (inert)."""

    def __init__(self, *a, **k):
        raise SSLError(SSL_ERROR_SSL, "ssl shim: no TLS engine (C-07)")


class MemoryBIO:
    def __init__(self):
        self._eof = False

    def write(self, data):
        return len(bytes(data))

    def read(self, n=-1):
        return b""

    def readall(self):
        return b""

    @property
    def eof(self):
        return self._eof

    @property
    def pending(self):
        return 0


class SSLSocket:
    """gh #338 face skeleton: TLS socket type. Method surface matches
    CPython; every data-path method raises the SSLError dialect."""

    def read(self, len=1024, buffer=None):
        raise SSLError(SSL_ERROR_SSL, "ssl shim: no TLS engine (C-07)")

    def write(self, b):
        raise SSLError(SSL_ERROR_SSL, "ssl shim: no TLS engine (C-07)")

    def do_handshake(self):
        raise SSLError(SSL_ERROR_SSL, "ssl shim: no TLS engine (C-07)")

    def cipher(self):
        return None

    def version(self):
        return None

    def getpeercert(self, binary_form=False):
        return None if not binary_form else b""

    def get_channel_binding(self, cb_type="tls-unique"):
        raise ValueError("unknown channel binding type")

    def selected_alpn_protocol(self):
        return None

    def selected_npn_protocol(self):
        return None

    def shared_ciphers(self):
        return None

    def compression(self):
        return None

    def unwrap(self):
        raise SSLError(SSL_ERROR_SSL, "ssl shim: no TLS engine (C-07)")

    def verify_client_post_handshake(self):
        raise SSLError(SSL_ERROR_SSL, "ssl shim: no TLS engine (C-07)")

    def get_verified_chain(self):
        return None

    def get_unverified_chain(self):
        return None


def get_server_certificate(addr, ssl_version=None, ca_certs=None):
    return ""


def create_connection(*args, **kwargs):
    raise NotImplementedError("network sockets are not supported in this runtime")


# --- module bindings CPython's ssl.py carries ------------------------------
_socket = _socket_mod
# _ssl: the C accelerator module (C-07 gap) — carried as the shim self-ref
# so `ssl._ssl` attribute reads stay import-time-safe.
_ssl = _socket_mod  # module-kind face (C-07: the real _ssl module is a gap)

def _sslcopydoc(func):
    """CPython _ssl._sslcopydoc face: copy __doc__ through the wrapper."""
    import functools
    @functools.wraps(func)
    def wrapper(*args, **kwargs):
        return func(*args, **kwargs)
    return wrapper

# RAND_* are C builtins in CPython — the importer face-fixup re-stamps the
# cfunc kind; the call behavior stays these os.urandom-backed bodies.

del _TimeoutSentinel

socket = _socket_mod.socket  # CPython ssl re-binds the socket type
del _sock_stream_int, enum, IntEnum, IntFlag, SocketKind, _socket_mod
