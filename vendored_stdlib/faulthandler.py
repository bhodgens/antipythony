"""faulthandler stub (antipythony v0): the stdlib module dumps native
tracebacks; under our runtime that surface is inert. pytest imports it for
its faulthandler plugin; provide the names it uses as no-ops. Face rows
mirror oracle dir(faulthandler) (gh #346): the 7 private rows are presence
kind (call-time behavior stays inert), __all__ is NOT carried (CPython's
C module has none). Kind flips (function -> builtin_function_or_method)
ride the gh #303 delegating-marker rebind in the vendored-import path.
"""


_enabled = False


def enable(file=None):
    global _enabled
    _enabled = True
    return None


def disable():
    global _enabled
    _enabled = False
    return None


def is_enabled():
    return _enabled


def dump_traceback_later(timeout, repeat=False, file=None, exit=False):
    return None


def cancel_dump_traceback_later():
    return None


def dump_traceback(file=None, all_threads=True):
    return None


def register(file, all_threads=True, chain=False):
    return None


def unregister(file):
    return None


def _fatal_error_c_thread():
    return None


def _read_null():
    return None


def _sigabrt():
    return None


def _sigfpe():
    return None


def _sigsegv():
    return None


def _stack_overflow():
    return None


def dump_c_stack():
    return None
