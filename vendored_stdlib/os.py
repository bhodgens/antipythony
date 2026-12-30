"""gh #301: the os module's private helper face (CPython 3.14 os.py subset).

Exec'd INTO the native os module by the importer's name-gated augment; only
the names the native stub lacks (plus the environ/environb rebinds on the
VENDORED_WINS list) land on the visible face. Byte-exact targets:
dir(os) rows _Environ/_check_methods/_create_environ/_execvpe/_exists/
_fspath/_fwalk/_fwalk_close/_fwalk_walk/_fwalk_yield/_get_exports_list/
_spawnvef/_wrap_close (kinds ABCMeta/function/bfm/function/function/int/int/
int/int/function/function/type), environ/environb kind _Environ, and
_walk_symlinks_as_files kind object.

The vendored body is executed with __name__ == "os"; module-level imports
are deleted at the end so dir(os) sees exactly the wanted rows.
"""

import os as _os_mod
import sys as _sys_mod
from _collections_abc import Mapping as _Mapping, MutableMapping as _MutableMapping
from _collections_abc import _check_methods


class _Environ(_MutableMapping):
    def __init__(self, data, encodekey, decodekey, encodevalue, decodevalue):
        self.encodekey = encodekey
        self.decodekey = decodekey
        self.encodevalue = encodevalue
        self.decodevalue = decodevalue
        self._data = data

    def __getitem__(self, key):
        try:
            value = self._data[self.encodekey(key)]
        except KeyError:
            # gh #669: the engine can hold MORE THAN ONE os module face (the
            # vendored os.py augment exec's `import os as _os_mod` resolves
            # through a context whose sys.modules lacks the user's insert),
            # each snapshotting the env at its own build time. A key written
            # through another face's __setitem__ (which DID hit the process
            # env via putenv) misses THIS face's stale snapshot — consult the
            # live process env before declaring the key missing, so every
            # face reads the same environment (CPython semantics: os.environ
            # is THE environment).
            try:
                import os as _live_os
                if _live_os.getenv(key) is not None:
                    return _live_os.getenv(key)
            except Exception:
                pass
            # raise KeyError with the original key value
            raise KeyError(key) from None
        return self.decodevalue(value)

    def __setitem__(self, key, value):
        key = self.encodekey(key)
        value = self.encodevalue(value)
        import os
        os.putenv(key, value)
        self._data[key] = value

    def __delitem__(self, key):
        encodedkey = self.encodekey(key)
        import os
        os.unsetenv(encodedkey)
        try:
            del self._data[encodedkey]
        except KeyError:
            # raise KeyError with the original key value
            raise KeyError(key) from None

    def __iter__(self):
        # list() from dict object is an atomic operation
        keys = list(self._data)
        for key in keys:
            yield self.decodekey(key)

    def __len__(self):
        return len(self._data)

    def __repr__(self):
        formatted_items = ", ".join(
            f"{self.decodekey(key)!r}: {self.decodevalue(value)!r}"
            for key, value in self._data.items()
        )
        return f"environ({{{formatted_items}}})"

    def copy(self):
        return dict(self)

    def setdefault(self, key, value):
        if key not in self:
            self[key] = value
        return self[key]

    def __ior__(self, other):
        self.update(other)
        return self

    def __or__(self, other):
        if not isinstance(other, Mapping):
            return NotImplemented
        new = dict(self)
        new.update(other)
        return new

    def __ror__(self, other):
        if not isinstance(other, Mapping):
            return NotImplemented
        new = dict(other)
        new.update(self)
        return new


def _exists(name):
    return name in globals()


def _get_exports_list(module):
    try:
        return list(module.__all__)
    except AttributeError:
        return [n for n in dir(module) if n[0] != '_']


# gh #301: the gh #230 walk-seam sentinel — CPython 3.14 binds a plain
# object() here (kind `object`), not a string.
_walk_symlinks_as_files = object()

# dir_fd readlink is off on darwin (the native face's _readlink_flags row
# was an extra — removed from the native builder).


def _create_environ():
    """posix._create_environ face (bytes-keyed raw env mapping)."""
    return {k.encode('utf-8'): v.encode('utf-8')
            for k, v in _os_mod.environb.items()} \
        if hasattr(_os_mod, "environb") \
        else {k.encode('utf-8'): v.encode('utf-8')
              for k, v in dict(_os_mod.environ).items()}


class _wrap_close:
    # Helper for popen() -- a proxy for a file whose close waits for the
    # process (CPython os.py verbatim shape).
    def __init__(self, stream, proc):
        self._stream = stream
        self._proc = proc

    def close(self):
        self._stream.close()
        returncode = self._proc.wait()
        if returncode == 0:
            return None
        return returncode << 8  # Shift left to match old behavior

    def __enter__(self):
        return self

    def __exit__(self, *args):
        self.close()

    def __getattr__(self, name):
        return getattr(self._stream, name)

    def __iter__(self):
        return iter(self._stream)


def _fspath(path):
    """Return the path representation of a path-like object."""
    if isinstance(path, (str, bytes)):
        return path

    # Work from the object's type to match method resolution of other magic
    # methods.
    path_type = type(path)
    try:
        path_repr = path_type.__fspath__(path)
    except AttributeError:
        if hasattr(path_type, '__fspath__'):
            raise
        else:
            raise TypeError("expected str, bytes or os.PathLike object, "
                            "not " + path_type.__name__)
    if isinstance(path_repr, (str, bytes)):
        return path_repr
    else:
        raise TypeError(
            "expected path.__fspath__() to return str or bytes, "
            "not " + type(path_repr).__name__)


def _execvpe(file, args, env=None):
    import os
    if env is not None:
        exec_func = os.execve
        argrest = (args, env)
    else:
        exec_func = os.execv
        argrest = (args,)
        env = environ

    if os.path.dirname(file):
        exec_func(file, *argrest)
        return
    saved_exc = None
    path_list = os.get_exec_path(env)
    file = os.fsencode(file)
    path_list = map(os.fsencode, path_list)
    for dir in path_list:
        fullname = os.path.join(dir, file)
        try:
            exec_func(fullname, *argrest)
        except (FileNotFoundError, NotADirectoryError) as e:
            last_exc = e
        except OSError as e:
            last_exc = e
            if saved_exc is None:
                saved_exc = e
    if saved_exc is not None:
        raise saved_exc
    raise last_exc


def _spawnvef(mode, file, args, env, func):
    # Internal helper; func is the exec*() function to use
    import os
    if not isinstance(args, (tuple, list)):
        raise TypeError('argv must be a tuple or a list')
    if not args or not args[0]:
        raise ValueError('argv first element cannot be empty')
    pid = os.fork()
    if not pid:
        # Child
        try:
            if env is None:
                func(file, args)
            else:
                func(file, args, env)
        except:
            os._exit(127)
    else:
        # Parent
        if mode == os.P_NOWAIT:
            return pid  # Caller is responsible for waiting!
        while 1:
            wpid, sts = os.waitpid(pid, 0)
            if os.WIFSTOPPED(sts):
                continue
            elif os.WIFSIGNALED(sts):
                return -os.WTERMSIG(sts)
            elif os.WIFEXITED(sts):
                return os.WEXITSTATUS(sts)
            else:
                raise OSError("Not stopped, signaled or exited???")


# Each item in the _fwalk() stack is a pair (action, args).
_fwalk_walk = 0  # args: (isroot, dirfd, toppath, topname, entry)
_fwalk_yield = 1  # args: (toppath, dirnames, filenames, topfd)
_fwalk_close = 2  # args: dirfd


def _fwalk(stack, isbytes, topdown, onerror, follow_symlinks):
    # Note: This uses O(depth of the directory tree) file descriptors; see
    # CPython os.py (bpo-23605 adjacency) for the dir_fd-safe traversal the
    # native os.fwalk implements. The face row is what the corpus pins.
    action, value = stack.pop()
    if action == _fwalk_close:
        import os
        os.close(value)
        return
    elif action == _fwalk_yield:
        yield value
        return
    assert action == _fwalk_walk
    yield from _fwalk(stack, isbytes, topdown, onerror, follow_symlinks)


# ---------------------------------------------------------------------------
# environ / environb (gh #301 kind rows: _Environ, not dict)
# ---------------------------------------------------------------------------
# CPython: os.environ wraps posix's raw BYTES mapping; environb shares the
# same _data with identity bytes codecs. Mirror that: a bytes-keyed dict is
# the shared store; str codecs encode through the filesystem encoding.

def _apx_encode(value):
    if not isinstance(value, str):
        raise TypeError("str expected, not %s" % type(value).__name__)
    return value.encode('utf-8')


def _apx_decode(value):
    return value.decode('utf-8')


def _apx_check_bytes(value):
    if not isinstance(value, bytes):
        raise TypeError("bytes expected, not %s" % type(value).__name__)
    return value


_apx_data = {}
for _apx_k, _apx_v in _os_mod.environ.items():
    _apx_data[_apx_k.encode('utf-8')] = _apx_v.encode('utf-8')

environ = _Environ(_apx_data,
                   _apx_encode, _apx_decode,
                   _apx_encode, _apx_decode)

# bytes environ
environb = _Environ(environ._data,
                    _apx_check_bytes, bytes,
                    _apx_check_bytes, bytes)

# ---------------------------------------------------------------------------
# scrub the module face: every name below must NOT land on dir(os)
# ---------------------------------------------------------------------------
del _os_mod
del _sys_mod
del _Mapping
del _MutableMapping
# NOTE: _check_methods STAYS on the face (CPython os.py re-exports it from
# _collections_abc; the del here would strip the dir(os) row).
del _apx_encode
del _apx_decode
del _apx_check_bytes
del _apx_data
del _apx_k
del _apx_v
# gh #301: the exec'd-module face machinery adds __cached__/__loader__ rows
# to the vendored body's namespace; CPython FROZEN os carries neither.
del __cached__
try:
    del __loader__
except NameError:
    pass
