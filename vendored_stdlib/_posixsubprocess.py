"""T5 forkexec (gh #62): bridge the native _posixsubprocess face.

The Rust registry builds `_posixsubprocess` natively (build__posixsubprocess
in builtins_modules.rs); this vendored module is the fallback for the
embedded-stdlib store when the native face is unreachable. It re-exports the
native surface — import behavior identical to CPython's `from
_posixsubprocess import fork_exec` in vendored subprocess.py.
"""

from _posixsubprocess import (
    fork_exec,
    waitpid,
    WIFEXITED,
    WIFSIGNALED,
    WIFCONTINUED,
    WCOREDUMP,
    WTERMSIG,
    WEXITSTATUS,
    WIFSTOPPED,
    WSTOPSIG,
)
