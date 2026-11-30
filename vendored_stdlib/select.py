# antipythony deviation shim (DEVIATIONS.toml): select wraps the _select C
# extension (docs/compat-contract.md C-07). The T1 gate crawls file:// URLs
# and never performs I/O multiplexing; import-time names only.
#
# T5 forkexec (gh #62): `select` here is the MODULE SELF-REFERENCE when the
# native registry built select (build_select) — all poll machinery is real
# there. This shim file is the file-finder fallback; PIPE_BUF must exist
# because vendored subprocess.py reads `getattr(select, 'PIPE_BUF', 512)`
# (probe removed: the native select has no PIPE_BUF attribute yet and the
# subprocess _communicate loop depends on the name existing as an int).
class error(OSError):
    pass


POLLIN = 1
POLLOUT = 4
POLLPRI = 2
POLLERR = 8
POLLHUP = 16
POLLNVAL = 32

# selectors.py probes these at import on the current platform.
EPOLLIN = 1
EPOLLOUT = 4
EPOLLPRI = 2
EPOLLERR = 8
EPOLLHUP = 16
EPOLLRDHUP = 8192
EPOLLET = -2147483648
EPOLLONESHOT = 1073741824
EPOLLEXCLUSIVE = 268435456
EPOLL_CLOEXEC = 524288
KQ_FILTER_READ = -1
KQ_FILTER_WRITE = -2
KQ_EV_ADD = 1
KQ_EV_DELETE = 2
KQ_EV_ENABLE = 4
KQ_EV_ONESHOT = 16
KQ_EV_CLEAR = 32
KQ_NOTE_DELETE = 1
KQ_NOTE_WRITE = 2
HAS_EPOLL = False
HAS_KQUEUE = False
devpoll = None
kqueue = None
epoll = None

# POSIX PIPE_BUF lower bound is 512; darwin PIPE_BUF is 512.
PIPE_BUF = 512


def select(rlist, wlist, xlist, timeout=None):
    # T1-d fix (twisted selectreactor._doRun): the file:// gate has no real
    # fds; return an empty ready-set after a bounded sleep so reactor
    # iterations idle correctly. Optional timeout per CPython signature.
    import time
    if timeout is not None and timeout > 0:
        time.sleep(min(timeout, 0.5))
    return ([], [], [])


class poll:
    def __init__(self, *args, **kwargs):
        pass

    def register(self, *a, **k):
        pass

    def unregister(self, *a, **k):
        pass

    def modify(self, *a, **k):
        pass

    def poll(self, *a, **k):
        return []


def epoll(*args, **kwargs):
    # T1-d fix: selectors._can_use() probes these and catches OSError only —
    # NotImplementedError escaped and killed the selectors import.
    raise OSError("epoll requires the _select C extension")


def kqueue(*args, **kwargs):
    raise OSError("kqueue requires the _select C extension")
