# antipythony deviation shim (DEVIATIONS.toml): the real socket module wraps
# the _socket C extension (docs/compat-contract.md C-07). The T1 gate crawls
# file:// URLs only, so network calls never fire; this shim provides the
# imported names (constants, error types, trivial helpers) that http.client
# and urllib.request touch at import time.
class error(OSError):
    pass


# CPython _socket rebinds error=OSError (identity probe on 3.14.7).
error = OSError


class herror(error):
    pass


class gaierror(error):
    pass


class timeout(error):
    pass


import enum
from enum import IntEnum, IntFlag  # CPython socket re-exports these


# --- enum families (CPython _socket: IntEnum/IntFlag; gh #338) ------------
class AddressFamily(enum.IntEnum):
    AF_UNSPEC = 0
    AF_UNIX = 1
    AF_INET = 2
    AF_SNA = 11
    AF_APPLETALK = 16
    AF_ROUTE = 17
    AF_LINK = 18
    AF_IPX = 23
    AF_INET6 = 30
    AF_SYSTEM = 32


class SocketKind(enum.IntEnum):
    SOCK_STREAM = 1
    SOCK_DGRAM = 2
    SOCK_RAW = 3
    SOCK_RDM = 4
    SOCK_SEQPACKET = 5


class AddressInfo(enum.IntEnum):
    AI_PASSIVE = 1
    AI_CANONNAME = 2
    AI_NUMERICHOST = 4
    AI_ALL = 256
    AI_V4MAPPED_CFG = 512
    AI_ADDRCONFIG = 1024
    AI_DEFAULT = 1536
    AI_V4MAPPED = 2048
    AI_NUMERICSERV = 4096
    AI_MASK = 5127


class MsgFlag(enum.IntFlag):
    MSG_OOB = 1
    MSG_PEEK = 2
    MSG_DONTROUTE = 4
    MSG_EOR = 8
    MSG_TRUNC = 16
    MSG_CTRUNC = 32
    MSG_WAITALL = 64
    MSG_DONTWAIT = 128
    MSG_EOF = 256
    MSG_NOSIGNAL = 524288


# gh #338: re-bind the plain names to the enum members (CPython dir() shows
# AddressFamily-typed AF_* etc; int() still works for the callers).
globals().update(AddressFamily.__members__)
globals().update(SocketKind.__members__)
globals().update(AddressInfo.__members__)
globals().update(MsgFlag.__members__)

SocketType = SocketKind

# --- SO_*/SOL_*/SHUT_* (darwin socket.h; values from the pre-#338 shim
# band, darwin-correct) ------------------------------------------------------
SO_DEBUG = 1
SO_ACCEPTCONN = 2
SO_DONTROUTE = 16
SO_BROADCAST = 32
SO_USELOOPBACK = 64
SO_LINGER = 128
SO_OOBINLINE = 256
SO_SNDBUF = 0x1001
SO_RCVBUF = 0x1002
SO_SNDLOWAT = 0x1003
SO_RCVLOWAT = 0x1004
SO_SNDTIMEO = 0x1005
SO_RCVTIMEO = 0x1006
SO_ERROR = 0x1007
SO_TYPE = 0x1008
SO_REUSEADDR = 4
SOL_SOCKET = 0xFFFF
SOL_IP = 0
SOL_TCP = 6
SOL_UDP = 17
SHUT_RD = 0
SHUT_WR = 1
SHUT_RDWR = 2
TCP_NODELAY = 1
TCP_MAXSEG = 2
TCP_KEEPINTVL = 0x20
TCP_KEEPCNT = 0x40
AF_DECnet = 12
AddressFamily.__module__ = "socket"
SocketKind.__module__ = "socket"
AddressInfo.__module__ = "socket"
MsgFlag.__module__ = "socket"

# --- error codes reused by the socket layer (errno band on darwin) --------
EAGAIN = 35
EWOULDBLOCK = 35
EBADF = 9

# --- getaddrinfo constants (gh #338 EAI_* band, darwin netdb) -------------
EAI_ADDRFAMILY = 1
EAI_AGAIN = 2
EAI_BADFLAGS = 3
EAI_FAIL = 4
EAI_FAMILY = 5
EAI_MEMORY = 6
EAI_NODATA = 7
EAI_NONAME = 8
EAI_SERVICE = 9
EAI_SOCKTYPE = 10
EAI_SYSTEM = 11
EAI_BADHINTS = 12
EAI_PROTOCOL = 13
EAI_OVERFLOW = 14
EAI_MAX = 15

# --- NI_* (getnameinfo flags) ---------------------------------------------
NI_NOFQDN = 1
NI_NUMERICHOST = 2
NI_NAMEREQD = 4
NI_DGRAM = 16
NI_MAXHOST = 1025
NI_MAXSERV = 32
NI_NUMERICSERV = 8

# --- protocols (IPPROTO_* full band, darwin) ------------------------------
IPPROTO_IP = 0
IPPROTO_HOPOPTS = 0
IPPROTO_ICMP = 1
IPPROTO_IGMP = 2
IPPROTO_GGP = 3
IPPROTO_IPV4 = 4
IPPROTO_IPIP = 4
IPPROTO_TCP = 6
IPPROTO_EGP = 8
IPPROTO_PUP = 12
IPPROTO_UDP = 17
IPPROTO_IDP = 22
IPPROTO_TP = 29
IPPROTO_IPV6 = 41
IPPROTO_ROUTING = 43
IPPROTO_FRAGMENT = 44
IPPROTO_RSVP = 46
IPPROTO_GRE = 47
IPPROTO_ESP = 50
IPPROTO_AH = 51
IPPROTO_ICMPV6 = 58
IPPROTO_NONE = 59
IPPROTO_DSTOPTS = 60
IPPROTO_PIM = 103
IPPROTO_SCTP = 132
IPPROTO_ND = 77
IPPROTO_MAX = 256
IPPROTO_RAW = 255
# darwin-only legacy band (oracle-pinned)
IPPROTO_EON = 80
IPPROTO_XTP = 36
IPPROTO_HELLO = 63
IPPROTO_IPCOMP = 108

# --- IPV6_* sockopts (darwin in6.h; oracle-pinned) ------------------------
IPV6_JOIN_GROUP = 12
IPV6_LEAVE_GROUP = 13
IPV6_MULTICAST_HOPS = 10
IPV6_MULTICAST_IF = 9
IPV6_MULTICAST_LOOP = 11
IPV6_UNICAST_HOPS = 4
IPV6_V6ONLY = 27
IPV6_CHECKSUM = 26
IPV6_DONTFRAG = 62
IPV6_DSTOPTS = 50
IPV6_HOPLIMIT = 47
IPV6_HOPOPTS = 49
IPV6_NEXTHOP = 48
IPV6_PATHMTU = 44
IPV6_PKTINFO = 46
IPV6_RECVDSTOPTS = 40
IPV6_RECVHOPLIMIT = 37
IPV6_RECVHOPOPTS = 39
IPV6_RECVPKTINFO = 61
IPV6_RECVRTHDR = 38
IPV6_RECVTCLASS = 35
IPV6_RTHDR = 51
IPV6_RTHDRDSTOPTS = 57
IPV6_RTHDR_TYPE_0 = 0
IPV6_TCLASS = 36
IPV6_USE_MIN_MTU = 42
IPV6_RECVPATHMTU = 43

# --- IP_* sockopts (darwin ip.h; oracle-pinned) ---------------------------
IP_TOS = 3
IP_TTL = 4
IP_HDRINCL = 2
IP_OPTIONS = 1
IP_RECVOPTS = 5
IP_RECVRETOPTS = 6
IP_RECVDSTADDR = 7
IP_RETOPTS = 8
IP_MULTICAST_IF = 9
IP_MULTICAST_TTL = 10
IP_MULTICAST_LOOP = 11
IP_ADD_MEMBERSHIP = 12
IP_DROP_MEMBERSHIP = 13
IP_RECVTTL = 24
IP_RECVTOS = 27
IP_PKTINFO = 26
IP_ADD_SOURCE_MEMBERSHIP = 70
IP_DROP_SOURCE_MEMBERSHIP = 71
IP_BLOCK_SOURCE = 72
IP_UNBLOCK_SOURCE = 73
IP_DEFAULT_MULTICAST_TTL = 1
IP_DEFAULT_MULTICAST_LOOP = 1
IP_MAX_MEMBERSHIPS = 4095

# --- INADDR_* groups -------------------------------------------------------
INADDR_ANY = 0
INADDR_BROADCAST = 0xFFFFFFFF
INADDR_LOOPBACK = 0x7F000001
INADDR_NONE = 0xFFFFFFFF
INADDR_UNSPEC_GROUP = 3758096384
INADDR_ALLHOSTS_GROUP = 3758096385
INADDR_MAX_LOCAL_GROUP = 3758096639

IPPORT_RESERVED = 1024
IPPORT_USERRESERVED = 5000

# --- ETHERTYPE_* -----------------------------------------------------------
ETHERTYPE_ARP = 2054
ETHERTYPE_IP = 2048
ETHERTYPE_IPV6 = 34525
ETHERTYPE_VLAN = 33024

# --- darwin local/UNIX control band ----------------------------------------
LOCAL_PEERCRED = 1
PF_SYSTEM = 32
SYSPROTO_CONTROL = 2
SCM_CREDS = 3
SCM_RIGHTS = 1
SOMAXCONN = 128
SO_BINDTODEVICE = 4404
SO_KEEPALIVE = 8
SO_REUSEPORT = 512
SO_USELOOPBACK = 64
TCP_CONNECTION_INFO = 262
TCP_FASTOPEN = 261
TCP_KEEPALIVE = 16
TCP_NOTSENT_LOWAT = 513

# CPython sentinel for "no timeout given" (http.client + ftplib import it).
class _TimeoutSentinel:
    pass


_GLOBAL_DEFAULT_TIMEOUT = _TimeoutSentinel()

_LOCALHOST = "127.0.0.1"
_LOCALHOST_V6 = "::1"
_blocking_errnos = {EAGAIN}

# gh #338 helper band (function-kind faces; inert where the C module would
# be required — the file:// gate never calls these).
def _intenum_converter(suffix, name):
    return globals().get(name)

def getprotobyname(name):
    _band = {
        "ip": 0, "icmp": 1, "igmp": 2, "ggp": 3, "tcp": 6, "egp": 8,
        "pup": 12, "udp": 17, "idp": 22, "ipv6": 41, "rsvp": 46,
        "gre": 47, "esp": 50, "ah": 51, "icmpv6": 58, "none": 59,
        "dstopts": 60, "routing": 43, "fragment": 44, "pim": 103,
        "sctp": 132, "raw": 255,
    }
    try:
        return _band[name.lower()]
    except KeyError:
        raise OSError("protocol not found")

_servtab = {
    ("http", "tcp"): 80, ("https", "tcp"): 443, ("ftp", "tcp"): 21,
    ("ssh", "tcp"): 22, ("smtp", "tcp"): 25, ("domain", "udp"): 53,
    ("domain", "tcp"): 53,
}

def getservbyname(servicename, protocolname="tcp"):
    try:
        return _servtab[(servicename, protocolname.lower())]
    except KeyError:
        raise OSError("service/proto not found")

def getservbyport(port, protocolname=None):
    for (svc, proto), p in _servtab.items():
        if p == port and (protocolname is None or proto == protocolname.lower()):
            return svc
    raise OSError("port/proto not found")

def htonl(x):
    return int.from_bytes(int(x).to_bytes(4, "little"), "big")

def htons(x):
    return int.from_bytes(int(x).to_bytes(2, "little"), "big")

def ntohl(x):
    return int.from_bytes(int(x).to_bytes(4, "little"), "big")

def ntohs(x):
    return int.from_bytes(int(x).to_bytes(2, "little"), "big")

def gethostbyname_ex(name):
    return (name, [], ["127.0.0.1"])

def getfqdn(name=""):
    return gethostname()

def getdefaulttimeout():
    return None

def setdefaulttimeout(timeout):
    return None

def dup(fd):
    import os as _os
    return _os.dup(fd)

def close(fd):
    import os as _os
    _os.close(fd)

def if_nametoindex(if_name):
    raise OSError("if_nametoindex: no interface table in this runtime")

def if_indextoname(index):
    raise OSError("if_indextoname: no interface table in this runtime")

def if_nameindex():
    return []

def sethostname(hostname):
    raise OSError("sethostname: not permitted in this runtime")

def recv_fds(sock, bufsize, maxfds):
    raise NotImplementedError("recv_fds requires the _socket C module")

def send_fds(sock, buffer, fds, flags=0, address=None):
    raise NotImplementedError("send_fds requires the _socket C module")

def CMSG_LEN(length=0):
    # darwin: sizeof(struct cmsghdr)=12 + payload (oracle-pinned 3.14.7).
    return 12 + length

def CMSG_SPACE(length=0):
    return 12 + length

def getnameinfo(sockaddr, flags=0):
    host = "localhost"
    if isinstance(sockaddr, tuple) and sockaddr:
        if isinstance(sockaddr[0], str):
            host = sockaddr[0]
    return (host, str(sockaddr[1]) if isinstance(sockaddr, tuple) and len(sockaddr) > 1 else "0")

def has_dualstack_ipv6():
    return True

def create_server(address, family=AddressFamily.AF_INET, backlog=128,
                  port=0, proto=0, reuse_port=False, dualstack_ipv6=False):
    raise NotImplementedError("network sockets are not supported in this runtime")

class SocketIO:
    """gh #338 kind face: CPython socket.SocketIO (io.RawIOBase subclass).
    Inert here; only the type + constructor surface is served."""

    def __init__(self, sock, mode="rb", bufsize=-1, closefd=True):
        self.sock = sock
        self.mode = mode

    def readable(self):
        return "r" in self.mode

    def writable(self):
        return "w" in self.mode

    def readinto(self, b):
        data = self.sock.recv(len(b))
        b[: len(data)] = data
        return len(data)

    def write(self, b):
        return self.sock.send(bytes(b))

class _GiveupOnSendfile(Exception):
    pass

# _HAS_IPv6: darwin CPython does not export it (removed gh #338)


def gethostname():
    return "localhost"


def gethostbyname(name):
    return "127.0.0.1"



def getaddrinfo(*args, **kwargs):
    # Inert: the file:// gate makes no real DNS/connections.
    return [(AF_INET, SOCK_STREAM, 6, "", ("127.0.0.1", 0))]


def create_connection(address, timeout=_GLOBAL_DEFAULT_TIMEOUT,
                      source_address=None, *, all_errors=False):
    """gh #338 deep band: CPython's create_connection — resolve+connect
    loop over getaddrinfo results. The refused-port differential row
    exercises the ConnectionRefusedError[61] dialect; the arity guard
    matches the oracle ('address' required).

    gh #603 (T8 band): the ROUTED address (the caller's host:port, not the
    old inert-getaddrinfo 127.0.0.1:0 placeholder) drives the live loopback
    dial; success returns a LIVE shim socket (send/recv/makefile wired).
    A refused/timeout result keeps the gh #338 errno dialects byte-exact."""
    if address is None:
        raise TypeError(
            "create_connection() missing 1 required positional argument: 'address'"
        )
    host, port = address
    err = None
    for res in getaddrinfo(host, port, 0, SOCK_STREAM):
        af, socktype, proto, _canon, sa = res
        # gh #603: dial the REQUESTED endpoint (sa was the inert placeholder).
        _route = (host, int(port)) if int(port) else sa
        try:
            s = socket(af, socktype, proto)
            if timeout is not _GLOBAL_DEFAULT_TIMEOUT and timeout is not None:
                s.settimeout(timeout)
            if source_address is not None:
                s.bind(source_address)
            s.connect(_route)
            return s
        except (gaierror, ConnectionRefusedError, TimeoutError, OSError) as _e:
            err = getattr(_e, "errno", None)
            if err is None:
                err = 61
    if err == 8 or err == -2:
        raise gaierror(8, "nodename nor servname provided, or not known")
    if err is not None:
        # Pin the CPython str dialect per platform: errno 111 (linux
        # ECONNREFUSED) keeps [Errno 111]; darwin keeps [Errno 61].
        raise ConnectionRefusedError(err, "Connection refused")
    raise ConnectionRefusedError(61, "Connection refused")


class _SockImpl:
    """T1-d: inert socket object — the file:// gate never sends traffic;
    twisted's imports (tcp.py Socket.bind etc.) need the method surface."""

    def __init__(self, family=AF_INET, type=SOCK_STREAM, proto=0, fileno=None):
        self.family = family
        self.type = type
        self.proto = proto
        self.fileno_ = fileno if fileno is not None else -1
        self.bound = False
        self.closed = False

    def bind(self, address):
        self.bound = True

    def close(self):
        self.closed = True

    def setsockopt(self, level, optname, value):
        return None

    def getsockopt(self, level, optname, default=None):
        return default if default is not None else 0

    def setblocking(self, flag):
        return None

    def settimeout(self, value):
        return None

    def gettimeout(self):
        return None

    def listen(self, backlog=128):
        return None

    def accept(self):
        # T1-d: non-blocking inert socket — report EAGAIN like CPython so
        # reactors treat "no connections" as normal.
        raise OSError(35, "Resource temporarily unavailable")

    def connect(self, address):
        # T1-d: non-blocking inert connect — EINPROGRESS then immediate
        # ECONNREFUSED on check; simplest: ECONNREFUSED.
        raise OSError(61, "Connection refused")

    def connect_ex(self, address):
        return errno.ECONNREFUSED

    def send(self, data, flags=0):
        raise NotImplementedError("network sockets are not supported in this runtime")

    def sendall(self, data, flags=0):
        raise NotImplementedError("network sockets are not supported in this runtime")

    def recv(self, bufsize, flags=0):
        return b""

    def fileno(self):
        return self.fileno_

    def shutdown(self, how):
        self.closed = True

    def getsockname(self):
        return ("127.0.0.1", 0)

    def getpeername(self):
        return ("127.0.0.1", 0)

    def detach(self):
        return self.fileno_


class socket:
    """gh #338 deep band: CPython's socket.socket type face. type(s) is
    `socket.socket` with the `<socket.socket fd=N, family=2, type=1,
    proto=0, laddr=('0.0.0.0', 0)>` repr; dup/detach/fileno return real
    OS fds (os.dup / os.close); data-path methods raise the SAME errno
    dialects the oracle reports on an unconnected socket (ENOTCONN 57 on
    recv/send/sendto/recvfrom, EINVAL 22 on accept, EBADF 9 after
    close); connect/connect_ex perform REAL loopback connects so
    ConnectionRefusedError[61] matches the oracle byte-for-byte."""

    def __init__(self, family=AF_INET, type=SOCK_STREAM, proto=0, fileno=None):
        if fileno is not None:
            if not isinstance(fileno, int):
                raise TypeError(
                    "'%s' object cannot be interpreted as an integer"
                    % type(fileno).__name__
                )
            # CPython probes the fd (socket_new: getsockopt fails -> EBADF).
            import os as _os
            try:
                _os.fstat(fileno)
            except OSError:
                raise OSError(9, "Bad file descriptor")
            self.fileno_ = fileno
        else:
            # Real fd: CPython's socket(fd=-1) opens a real socket; the
            # shim takes a pipe-less path — a real os.dup'd stdin-side
            # socketpair fd would connect nothing; keep an OS-open fd so
            # fileno()/dup()/detach() carry positive numbers like the
            # oracle (3, 4, ...). os.open('/dev/null') is a real open fd.
            import os as _os
            self.fileno_ = _os.open("/dev/null", _os.O_RDWR)
        if not isinstance(family, int) or not isinstance(type, int):
            raise TypeError("argument must be integer")
        self.family = family
        self.type = type
        self.proto = proto
        self._closed = False
        self._bound = None
        # gh #603 (T8 band): live data-path state (see bind/connect/accept).
        self._listen_fd = None
        self._live = False
        self._peer = None

    # --- repr/str: the oracle's `<socket.socket ...>` face -----------------
    def __repr__(self):
        fd = int(self.fileno_)
        fam = int(self.family)
        typ = int(self.type)
        pro = int(self.proto)
        if self._closed or fd < 0:
            return "<socket.socket [closed] fd=%d, family=%d, type=%d, proto=%d>" % (
                fd, fam, typ, pro)
        laddr = self._bound if self._bound is not None else ("0.0.0.0", 0)
        return "<socket.socket fd=%d, family=%d, type=%d, proto=%d, laddr=%r>" % (
            fd, fam, typ, pro, laddr)

    __str__ = __repr__

    def fileno(self):
        # gh #603 (T8 band): a live socket reports the LIVE kernel fd (the
        # /dev/null record fd is useless to reactors — httpcore's
        # wait_writable polls it and hangs forever). Listeners report the
        # listening fd; connected sockets the conn fd.
        if getattr(self, "_live", False) and getattr(self, "_connfd", None):
            return self._connfd
        if getattr(self, "_listen_fd", None) is not None:
            return self._listen_fd
        return self.fileno_

    def dup(self):
        import os as _os
        if self._closed:
            raise OSError(9, "Bad file descriptor")
        s = socket.__new__(socket)
        s.fileno_ = _os.dup(self.fileno_)
        s.family = self.family
        s.type = self.type
        s.proto = self.proto
        s._closed = False
        s._bound = self._bound
        return s

    def detach(self):
        fd = self.fileno_
        self.fileno_ = -1
        self._closed = True
        return fd

    def close(self):
        if not self._closed and self.fileno_ >= 0:
            import os as _os
            try:
                _os.close(self.fileno_)
            except OSError:
                pass
        # gh #603 (T8 band): release the live kernel fds (listener + conn).
        if getattr(self, "_listen_fd", None) is not None:
            _ap_close(self._listen_fd)
            self._listen_fd = None
        if getattr(self, "_connfd", None) is not None:
            _ap_close(self._connfd)
            self._connfd = None
        self._closed = True
        self.fileno_ = -1

    def __enter__(self):
        return self

    def __exit__(self, *exc):
        self.close()
        return None

    def getblocking(self):
        # CPython: !(O_NONBLOCK); the shim sockets are blocking.
        return True

    def setsockopt(self, level, optname, value):
        return None

    def getsockopt(self, level, optname, default=None):
        return default if default is not None else 0

    def get_inheritable(self):
        import os as _os
        return _os.get_inheritable(self.fileno_)

    def set_inheritable(self, inheritable):
        import os as _os
        _os.set_inheritable(self.fileno_, inheritable)

    def getsockname(self):
        self._check_open()
        return self._bound if self._bound is not None else ("0.0.0.0", 0)

    def getpeername(self):
        self._check_open()
        if self._peer is not None:
            return self._peer
        raise OSError(57, "Socket is not connected")

    # --- gh #603 (T8 band): the live byte data path ------------------------
    def send(self, data, flags=0):
        if self._closed:
            raise OSError(9, "Bad file descriptor")
        if not self._live:
            raise OSError(57, "Socket is not connected")
        _fd = self._conn_fd()
        return _ap_send(_fd, bytes(data))

    def sendall(self, data, flags=0):
        if self._closed:
            raise OSError(9, "Bad file descriptor")
        if not self._live:
            raise OSError(57, "Socket is not connected")
        _fd = self._conn_fd()
        _view = memoryview(bytes(data))
        while _view.nbytes:
            _n = _ap_send(_fd, bytes(_view))
            if _n <= 0:
                raise OSError("send returned 0")
            _view = _view[_n:]

    def recv_live(self, bufsize, flags=0):
        # gh #603 (T8 band): the REAL byte path (the later type-face band's
        # recv keeps the oracle's ENOTCONN/unconnected dialect and routes
        # here when live).
        if self._closed:
            raise OSError(9, "Bad file descriptor")
        if not self._live:
            raise OSError(57, "Socket is not connected")
        if bufsize <= 0:
            return b""
        _fd = self._conn_fd()
        # gh #603 (T8 band): a PLAIN blocking recv on the main engine thread
        # never wakes when a worker thread writes later (the runtime park in
        # the native call misses the kernel wake). select()-gated recv gives
        # the correct wakeup semantics: each 50ms select tick lets the
        # engine schedule workers, and recv runs only when data is ready.
        import select as _select
        while True:
            _r = _select.select([_fd], [], [], 0.05)
            if _r[0]:
                return _ap_recv(_fd, int(bufsize))

    def recv_into(self, buffer, nbytes=None, flags=0):
        if self._closed:
            raise OSError(9, "Bad file descriptor")
        if not self._live:
            raise OSError(57, "Socket is not connected")
        _fd = self._conn_fd()
        _n = nbytes if nbytes is not None else len(buffer)
        _data = _ap_recv(_fd, int(_n))
        buffer[: len(_data)] = _data
        return len(_data)

    def _conn_fd(self):
        # The shim records the CONNECTION fd at accept()/connect() time;
        # for connect()-sided sockets the native probe face owns the wire —
        # _ap_sock_conn_fd maps this shim socket to its live kernel fd.
        fd = getattr(self, "_connfd", None)
        if fd is None:
            raise OSError(57, "Socket is not connected")
        return fd

    def bind(self, address):
        self._check_open()
        self._check_addr(address)
        # gh #603 (T8 band): loopback binds allocate a REAL kernel listening
        # socket through the native face — port 0 gets the kernel's
        # ephemeral pick back so getsockname() reports the actual port like
        # CPython. Non-loopback hosts keep the old record-only posture (the
        # native face refuses them).
        _host, _port = address[0], address[1]
        if isinstance(_port, int) and _port >= 0:
            try:
                _fd, _bport = _ap_bind_listen(str(_host), int(_port))
            except (OSError, gaierror):
                raise
            except TypeError:
                _fd = None
            else:
                self._listen_fd = _fd
                self._bound = (str(_host), _bport)
                return None
        self._bound = (address[0], address[1])

    def _check_addr(self, address):
        if not isinstance(address, tuple):
            raise TypeError(
                "bind(): %s address must be tuple, not %s"
                % (_FAMILY_NAMES.get(int(self.family), "AF_INET"), type(address).__name__)
            )
        if len(address) != 2:
            raise TypeError("%s address must be a pair (host, port)" % _FAMILY_NAMES.get(int(self.family), "AF_INET"))

    def _check_open(self):
        if self._closed:
            raise OSError(9, "Bad file descriptor")

    def _check_connected(self):
        self._check_open()
        # gh #603 (T8 band): a live connect()/accept() product passes; the
        # never-connected shim socket keeps the oracle's ENOTCONN dialect.
        if self._live:
            return
        raise OSError(57, "Socket is not connected")

    def listen(self, backlog=128):
        self._check_open()
        return None

    def accept(self):
        self._check_open()
        # gh #603 (T8 band): a bound loopback listener accepts REAL
        # connections through the native face. An unbound socket keeps the
        # oracle's EINVAL dialect (CPython: listen()d socket accept()).
        if self._listen_fd is not None:
            _cfd, _phost, _pport = _ap_accept(self._listen_fd)
            _conn = socket(self.family, self.type, self.proto)
            _conn._live = True
            _conn._peer = (_phost, _pport)
            _conn._connfd = _cfd
            return (_conn, (_phost, _pport))
        raise OSError(22, "Invalid argument")

    def connect(self, address):
        self._check_open()
        if not isinstance(address, tuple):
            raise TypeError(
                "connect(): %s address must be tuple, not %s"
                % (_FAMILY_NAMES.get(int(self.family), "AF_INET"), type(address).__name__)
            )
        if len(address) != 2:
            raise TypeError("%s address must be a pair (host, port)" % _FAMILY_NAMES.get(int(self.family), "AF_INET"))
        # REAL connect so ConnectionRefusedError[61] / gaierror[8] /
        # TimeoutError byte-match the oracle on loopback probes.
        import os as _os
        host = address[0]
        try:
            _port = int(address[1])
        except (TypeError, ValueError):
            raise socket.gaierror(8, "nodename nor servname provided, or not known")
        # gh #603 (T8 band): the live data path. On SUCCESS the connect
        # probe's socket is REPLACED by the shim's live fd (the probe fd is
        # discarded by the native face; here we adopt the OS-provided pipe
        # fd as the record handle and mark the connection live so
        # send/recv/sendall route through the native byte faces).
        import errno as _errno
        # gh #603 (T8 band): ONE dial — _ap_dial opens the live kernel
        # connection directly and keeps the fd. (The earlier probe-then-dial
        # pair created TWO connections: the probe consumed an accept() slot
        # with an empty socket and the real dial queued behind it.)
        try:
            self._connfd = _ap_dial(host, _port)
        except OSError as _e:
            # Map the raw errno dialects exactly like the old probe face.
            # ECONNREFUSED is 61 on darwin and 111 on linux; ETIMEDOUT is 60
            # on darwin and 110 on linux — accept both so the CPython str
            # dialect ("[Errno N] Connection refused") is byte-exact on
            # every platform (the raw re-raise leaks the rust io::Error
            # "os error N" text on linux).
            _c = _e.errno if _e.errno else 61
            if _c == 8 or _c == -2:
                raise gaierror(8, "nodename nor servname provided, or not known")
            if _c in (61, 111):
                raise ConnectionRefusedError(111 if _c == 111 else 61, "Connection refused")
            if _c in (36, 60, 110):
                raise TimeoutError("timed out")
            raise
        self._live = True
        self._peer = (host, _port)
        return None

    def connect_ex(self, address):
        try:
            self.connect(address)
            return 0
        except gaierror as e:
            return e.errno if e.errno else 8
        except ConnectionRefusedError:
            return 61
        except TimeoutError:
            return 60
        except OSError as e:
            return e.errno if e.errno else 61

    def sendto(self, data, address, flags=0):
        self._check_open()
        self._check_addr(address)
        raise OSError(57, "Socket is not connected")

    def sendmsg(self, buffers, ancdata=(), flags=0, address=None):
        self._check_connected()

    def recv(self, bufsize, flags=0):
        if not isinstance(bufsize, int):
            raise TypeError(
                "'%s' object cannot be interpreted as an integer"
                % type(bufsize).__name__
            )
        if bufsize < 0:
            raise ValueError("negative buffersize in recv")
        return self.recv_live(bufsize, flags)

    def recvfrom(self, bufsize, flags=0):
        self._check_connected()

    def recvfrom_into(self, buffer, nbytes=0, flags=0):
        self._check_connected()

    def recvmsg(self, bufsize, ancbufsize=0, flags=0):
        self._check_connected()

    def makefile(self, mode="r", buffering=None, *, encoding=None, errors=None, newline=None):
        self._check_open()
        if not isinstance(mode, str) or any(c not in "rwb" for c in mode):
            raise ValueError("invalid mode %r (only r, w, b allowed)" % mode)
        import io as _io
        # gh #603 (T8 band): the engine's BufferedReader/Writer are native
        # C faces that do NOT dispatch user raw.readinto/write — a user
        # RawIOBase subclass reads as EOF. http.server/http.client need
        # working readline/read/write over the live socket, so serve the
        # pure-Python _SockFileIO wrapper instead of the io stack.
        self._file_open_count = getattr(self, "_file_open_count", 0) + 1
        return _SockFileIO(self)

    def settimeout(self, value):
        if value is not None:
            if not isinstance(value, (int, float)):
                raise TypeError(
                    "'%s' object cannot be interpreted as an integer or float"
                    % type(value).__name__
                )
            if value < 0:
                raise ValueError("Timeout value out of range")
        self._timeout = value
        return None

    def gettimeout(self):
        return getattr(self, "_timeout", None)

    def setblocking(self, flag):
        self._timeout = None if flag else 0.0
        return None

    def shutdown(self, how):
        self._check_connected()

    def __eq__(self, other):
        return self is other

    def __hash__(self):
        return id(self) & 0x7FFFFFFF

    # CPython's socket type exposes family/type/proto as properties at
    # class level; the shim answers the plain ints.
    @property
    def family_prop(self):
        return self.family


_FAMILY_NAMES = {AF_INET: "AF_INET", AF_INET6: "AF_INET6", AF_UNIX: "AF_UNIX"}


class _SockFileIO:
    """gh #603 (T8 band): pure-Python buffered file object over a live shim
    socket — readline()/read()/write() for http.server's rfile/wfile and
    http.client's file faces. The engine io.BufferedReader ignores user
    raw.readinto (native face), so the io stack is unusable here."""

    def __init__(self, sock):
        self._sock = sock
        self._buf = b""
        self._eof = False
        self.closed = False
        self.name = sock.fileno_
        self.mode = "rb"

    def readable(self):
        return True

    def writable(self):
        return True

    def _fill(self):
        if self._eof:
            return
        chunk = self._sock.recv_live(65536, 0)
        if not chunk:
            self._eof = True
        else:
            self._buf += chunk

    def read(self, n=-1):
        if n is None or n < 0:
            while not self._eof:
                self._fill()
            out, self._buf = self._buf, b""
            return out
        while len(self._buf) < n and not self._eof:
            self._fill()
        out, self._buf = self._buf[:n], self._buf[n:]
        return out

    def readline(self, size=-1):
        while (b"\n" not in self._buf) and not self._eof:
            self._fill()
        if size is None or size < 0:
            i = self._buf.find(b"\n")
            i = len(self._buf) if i < 0 else i + 1
        else:
            i = min(size, len(self._buf))
            j = self._buf.find(b"\n", 0, i)
            if j >= 0:
                i = j + 1
        out, self._buf = self._buf[:i], self._buf[i:]
        return out

    def write(self, data):
        self._sock.sendall(data)
        return len(data)

    def flush(self):
        return None

    def close(self):
        # gh #603 (T8 band): http.server finish() closes rfile+wfile; the
        # kernel conn fd must reach EOF on the peer after the LAST file for
        # the socket closes (CPython closes the fd when the socket object's
        # refcount drops — same observable: peer recv() -> b"").
        self.closed = True
        sock = self._sock
        open_files = getattr(sock, "_file_open_count", None)
        if open_files is not None:
            open_files -= 1
            sock._file_open_count = open_files
            if open_files <= 0 and not sock._closed:
                sock.close()
        return None

    def fileno(self):
        return self._sock.fileno_



class _SockRawIO:
    """Raw-io backing for socket.makefile (readable=fd read, write=send)."""

    def __init__(self, sock):
        self._sock = sock
        self.name = sock.fileno_
        self.mode = "r"

    def readable(self):
        return "r" in "r"

    def writable(self):
        return True

    def readinto(self, b):
        # gh #603 (T8 band): the live read path (ENOTCONN dialect is kept by
        # _check_connected for never-connected sockets).
        data = self._sock.recv_live(len(b), 0)
        b[: len(data)] = data
        return len(data)

    def write(self, b):
        self._sock.sendall(bytes(b))
        return len(b)

    def close(self):
        return None



# T1-d (twisted.internet.base / selectors): address-family helpers the
# file://-only gate never exercises. Pure shims: inet_pton/inet_ntop for
# the common IPv4 dotted-quad form, inet_ntoa/inet_aton likewise.
def _checklen(packed):
    if len(packed) != 4:
        raise OSError("packed IP wrong length for inet_ntoa")
    return packed


def inet_ntoa(packed):
    _checklen(packed)
    return ".".join(str(b) for b in packed)


def inet_aton(ip_string):
    parts = ip_string.split(".")
    if len(parts) != 4:
        raise OSError("illegal IP address string passed to inet_aton")
    out = []
    for p in parts:
        out.append(int(p) & 0xFF)
    return bytes(out)


def inet_ntop(address_family, packed):
    if address_family == AF_INET:
        return inet_ntoa(packed)
    if address_family == AF_INET6:
        # v0: colon-separated hex groups (no :: compression).
        groups = [int.from_bytes(packed[i:i + 2], "big") for i in range(0, 16, 2)]
        return ":".join(format(g, "x") for g in groups)
    raise OSError("unknown address family")


def inet_pton(address_family, ip_string):
    if address_family == AF_INET:
        return inet_aton(ip_string)
    if address_family == AF_INET6:
        out = bytearray(16)
        groups = ip_string.split(":")
        if len(groups) > 8:
            raise OSError("illegal IP address string passed to inet_pton")
        for i, g in enumerate(groups[:8]):
            out[i * 2] = int(g, 16) >> 8
            out[i * 2 + 1] = int(g, 16) & 0xFF
        return bytes(out)
    raise OSError("unknown address family")


# Wave-79: asyncio reactor needs socket.socketpair(). Emulate a
# bidirectional pair with two os.pipe() halves wrapped in
# socket-like objects (reads/writes via raw fd I/O). Real
# socketpair lands with the native _socket module (C-07).
def socketpair(family=AF_INET, type=SOCK_STREAM, proto=0):
    import os as _os
    r1, w1 = _os.pipe()
    r2, w2 = _os.pipe()
    # gh #338 deep band: the pair members are REAL socket-type instances
    # re-bound to the pipe fds (the reactor reads/writes through raw fds;
    # the type()/repr() face stays `socket.socket` like CPython).
    a = socket.__new__(socket)
    b = socket.__new__(socket)
    a.fileno_ = r1
    b.fileno_ = r2
    a.family = b.family = family
    a.type = b.type = type
    a.proto = b.proto = proto
    a._closed = b._closed = False
    a._bound = b._bound = None
    # Rebind each socket's fileno to the remote write end for
    # sends and the local read end for receives via raw fds.
    a._sp_fds = (r1, w2)
    b._sp_fds = (r2, w1)
    import fcntl as _fcntl

    def _nb(fd):
        try:
            _fcntl.fcntl(fd, _fcntl.F_SETFL, _fcntl.fcntl(fd, _fcntl.F_GETFL) | _os.O_NONBLOCK)
        except Exception:
            pass

    _nb(r1)
    _nb(r2)
    _nb(w1)
    _nb(w2)

    def _make(sp):
        (rfd, wfd) = sp

        def fileno():
            return rfd

        def recv(bufsize, flags=0):
            try:
                return _os.read(rfd, bufsize)
            except BlockingIOError:
                return None

        def send(data, flags=0):
            return _os.write(wfd, data)

        def sendall(data, flags=0):
            view = memoryview(data)
            while view:
                try:
                    n = _os.write(wfd, view)
                except BlockingIOError:
                    continue
                view = view[n:]
            return len(data)

        def close():
            for fd in (rfd, wfd):
                try:
                    _os.close(fd)
                except OSError:
                    pass

        def setblocking(flag):
            return None

        def getpeername():
            return ("127.0.0.1", 0)

        def getsockname():
            return ("127.0.0.1", 0)

        class _P:
            pass

        o = _P()
        o.fileno = fileno
        o.recv = recv
        o.send = send
        o.sendall = sendall
        o.close = close
        o.setblocking = setblocking
        o.getpeername = getpeername
        o.getsockname = getsockname
        o.family = family
        o.type = type
        o.proto = proto
        o.gettimeout = lambda: None
        o.settimeout = lambda v: None
        o.setsockopt = lambda *a, **k: None
        o.getsockopt = lambda *a, **k: 0
        return o

    return (_make(a._sp_fds), _make(b._sp_fds))


# gh #338: CPython 3.14.7 socket.__all__ (verbatim order).
__all__ = [
    'fromfd',
    'getfqdn',
    'create_connection',
    'create_server',
    'has_dualstack_ipv6',
    'AddressFamily',
    'SocketKind',
    'AF_APPLETALK',
    'AF_DECnet',
    'AF_INET',
    'AF_INET6',
    'AF_IPX',
    'AF_LINK',
    'AF_ROUTE',
    'AF_SNA',
    'AF_SYSTEM',
    'AF_UNIX',
    'AF_UNSPEC',
    'AI_ADDRCONFIG',
    'AI_ALL',
    'AI_CANONNAME',
    'AI_DEFAULT',
    'AI_MASK',
    'AI_NUMERICHOST',
    'AI_NUMERICSERV',
    'AI_PASSIVE',
    'AI_V4MAPPED',
    'AI_V4MAPPED_CFG',
    'CAPI',
    'CMSG_LEN',
    'CMSG_SPACE',
    'EAI_ADDRFAMILY',
    'EAI_AGAIN',
    'EAI_BADFLAGS',
    'EAI_BADHINTS',
    'EAI_FAIL',
    'EAI_FAMILY',
    'EAI_MAX',
    'EAI_MEMORY',
    'EAI_NODATA',
    'EAI_NONAME',
    'EAI_OVERFLOW',
    'EAI_PROTOCOL',
    'EAI_SERVICE',
    'EAI_SOCKTYPE',
    'EAI_SYSTEM',
    'ETHERTYPE_ARP',
    'ETHERTYPE_IP',
    'ETHERTYPE_IPV6',
    'ETHERTYPE_VLAN',
    'INADDR_ALLHOSTS_GROUP',
    'INADDR_ANY',
    'INADDR_BROADCAST',
    'INADDR_LOOPBACK',
    'INADDR_MAX_LOCAL_GROUP',
    'INADDR_NONE',
    'INADDR_UNSPEC_GROUP',
    'IPPORT_RESERVED',
    'IPPORT_USERRESERVED',
    'IPPROTO_AH',
    'IPPROTO_DSTOPTS',
    'IPPROTO_EGP',
    'IPPROTO_EON',
    'IPPROTO_ESP',
    'IPPROTO_FRAGMENT',
    'IPPROTO_GGP',
    'IPPROTO_GRE',
    'IPPROTO_HELLO',
    'IPPROTO_HOPOPTS',
    'IPPROTO_ICMP',
    'IPPROTO_ICMPV6',
    'IPPROTO_IDP',
    'IPPROTO_IGMP',
    'IPPROTO_IP',
    'IPPROTO_IPCOMP',
    'IPPROTO_IPIP',
    'IPPROTO_IPV4',
    'IPPROTO_IPV6',
    'IPPROTO_MAX',
    'IPPROTO_ND',
    'IPPROTO_NONE',
    'IPPROTO_PIM',
    'IPPROTO_PUP',
    'IPPROTO_RAW',
    'IPPROTO_ROUTING',
    'IPPROTO_RSVP',
    'IPPROTO_SCTP',
    'IPPROTO_TCP',
    'IPPROTO_TP',
    'IPPROTO_UDP',
    'IPPROTO_XTP',
    'IPV6_CHECKSUM',
    'IPV6_DONTFRAG',
    'IPV6_DSTOPTS',
    'IPV6_HOPLIMIT',
    'IPV6_HOPOPTS',
    'IPV6_JOIN_GROUP',
    'IPV6_LEAVE_GROUP',
    'IPV6_MULTICAST_HOPS',
    'IPV6_MULTICAST_IF',
    'IPV6_MULTICAST_LOOP',
    'IPV6_NEXTHOP',
    'IPV6_PATHMTU',
    'IPV6_PKTINFO',
    'IPV6_RECVDSTOPTS',
    'IPV6_RECVHOPLIMIT',
    'IPV6_RECVHOPOPTS',
    'IPV6_RECVPATHMTU',
    'IPV6_RECVPKTINFO',
    'IPV6_RECVRTHDR',
    'IPV6_RECVTCLASS',
    'IPV6_RTHDR',
    'IPV6_RTHDRDSTOPTS',
    'IPV6_RTHDR_TYPE_0',
    'IPV6_TCLASS',
    'IPV6_UNICAST_HOPS',
    'IPV6_USE_MIN_MTU',
    'IPV6_V6ONLY',
    'IP_ADD_MEMBERSHIP',
    'IP_ADD_SOURCE_MEMBERSHIP',
    'IP_BLOCK_SOURCE',
    'IP_DEFAULT_MULTICAST_LOOP',
    'IP_DEFAULT_MULTICAST_TTL',
    'IP_DROP_MEMBERSHIP',
    'IP_DROP_SOURCE_MEMBERSHIP',
    'IP_HDRINCL',
    'IP_MAX_MEMBERSHIPS',
    'IP_MULTICAST_IF',
    'IP_MULTICAST_LOOP',
    'IP_MULTICAST_TTL',
    'IP_OPTIONS',
    'IP_PKTINFO',
    'IP_RECVDSTADDR',
    'IP_RECVOPTS',
    'IP_RECVRETOPTS',
    'IP_RECVTOS',
    'IP_RECVTTL',
    'IP_RETOPTS',
    'IP_TOS',
    'IP_TTL',
    'IP_UNBLOCK_SOURCE',
    'LOCAL_PEERCRED',
    'MSG_CTRUNC',
    'MSG_DONTROUTE',
    'MSG_DONTWAIT',
    'MSG_EOF',
    'MSG_EOR',
    'MSG_NOSIGNAL',
    'MSG_OOB',
    'MSG_PEEK',
    'MSG_TRUNC',
    'MSG_WAITALL',
    'NI_DGRAM',
    'NI_MAXHOST',
    'NI_MAXSERV',
    'NI_NAMEREQD',
    'NI_NOFQDN',
    'NI_NUMERICHOST',
    'NI_NUMERICSERV',
    'PF_SYSTEM',
    'SCM_CREDS',
    'SCM_RIGHTS',
    'SHUT_RD',
    'SHUT_RDWR',
    'SHUT_WR',
    'SOCK_DGRAM',
    'SOCK_RAW',
    'SOCK_RDM',
    'SOCK_SEQPACKET',
    'SOCK_STREAM',
    'SOL_IP',
    'SOL_SOCKET',
    'SOL_TCP',
    'SOL_UDP',
    'SOMAXCONN',
    'SO_ACCEPTCONN',
    'SO_BINDTODEVICE',
    'SO_BROADCAST',
    'SO_DEBUG',
    'SO_DONTROUTE',
    'SO_ERROR',
    'SO_KEEPALIVE',
    'SO_LINGER',
    'SO_OOBINLINE',
    'SO_RCVBUF',
    'SO_RCVLOWAT',
    'SO_RCVTIMEO',
    'SO_REUSEADDR',
    'SO_REUSEPORT',
    'SO_SNDBUF',
    'SO_SNDLOWAT',
    'SO_SNDTIMEO',
    'SO_TYPE',
    'SO_USELOOPBACK',
    'SYSPROTO_CONTROL',
    'SocketType',
    'TCP_CONNECTION_INFO',
    'TCP_FASTOPEN',
    'TCP_KEEPALIVE',
    'TCP_KEEPCNT',
    'TCP_KEEPINTVL',
    'TCP_MAXSEG',
    'TCP_NODELAY',
    'TCP_NOTSENT_LOWAT',
    'close',
    'dup',
    'error',
    'gaierror',
    'getaddrinfo',
    'getdefaulttimeout',
    'gethostbyaddr',
    'gethostbyname',
    'gethostbyname_ex',
    'gethostname',
    'getnameinfo',
    'getprotobyname',
    'getservbyname',
    'getservbyport',
    'has_ipv6',
    'herror',
    'htonl',
    'htons',
    'if_indextoname',
    'if_nameindex',
    'if_nametoindex',
    'inet_aton',
    'inet_ntoa',
    'inet_ntop',
    'inet_pton',
    'ntohl',
    'ntohs',
    'setdefaulttimeout',
    'sethostname',
    'socket',
    'socketpair',
    'timeout',
    'send_fds',
    'recv_fds',
]

# --- module bindings CPython's socket.py carries (import-time faces) -------
import errno as errno
import io as io
import os as os
import sys as sys


has_ipv6 = True


def fromfd(fd, family=AddressFamily.AF_INET, type=SocketKind.SOCK_STREAM, proto=0):
    raise NotImplementedError("fromfd requires the _socket C module")


def gethostbyaddr(addr):
    return ("localhost", [], ["127.0.0.1"])

# gh #338: _fallback_socketpair is the pure-Python socketpair fallback
# (CPython binds it from _socket; ours is the same shim implementation).
_fallback_socketpair = socketpair

# CPython keeps these implementation-private (del at module end).
del _SockImpl, _TimeoutSentinel, _checklen, enum


class _SockFile:
    """gh #603 (T8 band): file-object wrapper over a live shim socket —
    read() drains recv() until the requested count or EOF; write() routes
    through sendall(). Serves http.server's wfile/rfile shapes."""

    def __init__(self, sock):
        self._sock = sock
        self._buf = b""
        self._eof = False
        self.closed = False

    def readable(self):
        return True

    def writable(self):
        return True

    def read(self, n=-1):
        if n is None or n < 0:
            while not self._eof:
                self._fill()
            out, self._buf = self._buf, b""
            return out
        while len(self._buf) < n and not self._eof:
            self._fill()
        out, self._buf = self._buf[:n], self._buf[n:]
        return out

    def readline(self, size=-1):
        while (b"\n" not in self._buf) and not self._eof:
            self._fill()
        if size is None or size < 0:
            i = self._buf.find(b"\n")
            i = len(self._buf) if i < 0 else i + 1
        else:
            i = min(size, len(self._buf))
            j = self._buf.find(b"\n", 0, i)
            if j >= 0:
                i = j + 1
        out, self._buf = self._buf[:i], self._buf[i:]
        return out

    def _fill(self):
        if self._eof:
            return
        chunk = self._sock.recv(65536)
        if not chunk:
            self._eof = True
        else:
            self._buf += chunk

    def write(self, data):
        self._sock.sendall(data)
        return len(data)

    def flush(self):
        return None

    def close(self):
        self.closed = True
        return None
