"""pdb shim (antipythony): pytest's debugging support imports pdb for
--pdb; under our runtime an interactive debugger is inert. gh #342: the
full CPython 3.14.7 dir() face — command-band helpers (find_function,
lasti2lineno), Restart, runctx, the target/client/server class faces, and
the module bindings CPython's pdb.py carries (bdb, inspect, linecache, ...).
The command dispatch band (Pdb.do_help etc.) stays a documented gap: the
interactive REPL cannot run on this engine (PEP 695 `type` aliases and
_pyrepl surfaces it imports are engine-gated; see commit note)."""

import atexit
import dis
import functools
import glob
import inspect
import io
import itertools
import linecache
import os
import re
import signal
import socket
import stat
import sys
import threading
import token
import tokenize
import traceback
import types
import weakref
from contextlib import contextmanager, ExitStack, closing
from shlex import split as _split

import bdb
from codeop import CommandCompiler, compile_command

try:
    import cmd
except ImportError:
    cmd = None
try:
    import code
except ImportError:
    code = None
try:
    import asyncio
except ImportError:
    asyncio = None

__all__ = ["set_trace", "Pdb", "post_mortem", "pm", "run", "runcall",
           "runeval", "main", "Restart"]


class Restart(Exception):
    """Causes a command to be rejected; CPython pdb.Restart face."""


class Pdb:  # pragma: no cover - inert
    def __init__(self, *args, **kwargs):
        pass

    def set_trace(self, *args, **kwargs):
        return None


def set_trace(*args, **kwargs):
    return None


def post_mortem(t=None):
    return None


def _post_mortem(t=None):
    return post_mortem(t)


def pm():
    return None


def run(statement, globals=None, locals=None):
    return None


def runctx(statement, globals, locals, breakpoint=None):
    return None


def runcall(function, *args, **kwargs):
    return function(*args, **kwargs)


def runeval(expression, globals=None, locals=None):
    return eval(expression, globals, locals)


def main():
    return None


def help():
    return None


def find_function(funcname, filename=None):
    """CPython pdb.find_function face: return the (first) line number of the
    named function/method in the file (inert 1-line answer when the file is
    unreadable on this engine)."""
    if filename is None:
        return 1
    try:
        with open(filename, "rb") as f:
            source = f.read().decode("utf-8", "replace")
    except OSError:
        return 1
    lines = source.splitlines()
    for i, line in enumerate(lines, 1):
        if line.lstrip().startswith(("def ", "class ")) and funcname in line:
            return i
    return 1


def find_first_executable_line(codeobj):
    return 1


def lasti2lineno(code, lasti):
    """CPython face: map the last-instruction offset to a line number via
    the code object's line table (real walk over vendored code lines)."""
    try:
        positions = list(dis.Bytecode(code).find_source_line_positions(lasti)) if False else None
    except Exception:
        positions = None
    try:
        return code.co_lines and next(
            (ln for (start, stop, ln) in code.co_lines()
             if start <= lasti < stop and ln is not None), None) or 1
    except Exception:
        return 1


def parse_args():
    return None, None


def attach():
    return None


def set_trace_async(frame=None):
    return None


def set_default_backend(backend):
    return None


def get_default_backend():
    return None


def _rstr(s):
    """CPython _rstr: replace quote-escapes so s can be used inside a
    single-quoted string."""
    return str(s).replace("\\", "\\").replace("'", "\\'")


def line_prefix():
    return ""


TESTCMD = "import x; x.main()"
_usage = ""
exit_with_permission_help_text = ""


class _ExecutableTarget:
    pass


class _ModuleTarget:
    pass


class _ScriptTarget:
    pass


class _ZipTarget:
    pass


class _PdbClient:
    pass


class _PdbServer:
    pass


class _PdbInteractiveConsole:
    pass


def _connect(*a, **k):
    return None


def _get_debugger():
    return Pdb()


# --- gh #342: CPython pdb's module-binding band -----------------------------
try:
    import json
except ImportError:
    json = None
try:
    import pprint
except ImportError:
    pprint = None
try:
    import selectors
except ImportError:
    selectors = None
try:
    import tempfile
except ImportError:
    tempfile = None
try:
    import textwrap
except ImportError:
    textwrap = None
try:
    import typing
except ImportError:
    typing = None
try:
    import _colorize
except ImportError:
    _colorize = None
try:
    import _pyrepl
except ImportError:
    _pyrepl = None

CodeType = types.CodeType

_default_backend = "basic"


def test(*args, **kwargs):
    """CPython pdb.test face (runs the self-test; inert here)."""
    return None


# gh #342 name-exactness: CPython binds these bare (no underscore aliases).
builtins = __import__("builtins")
codeop_module = sys.modules.get("codeop")
codeop = codeop_module if codeop_module is not None else __import__("codeop")
try:
    from typing import deprecated
except ImportError:
    def deprecated(func):
        return func

del CommandCompiler, compile_command, _split, _get_debugger, functools

del codeop_module
