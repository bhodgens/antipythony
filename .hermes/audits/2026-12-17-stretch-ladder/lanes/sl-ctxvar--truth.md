# gh #482 truth — live CPython 3.14.7 (/opt/homebrew/bin/python3.14) ContextVar semantics

Probe run 2026-12-18 via .scratch/cv/probe.py (raw output: .scratch/cv/truth_raw.txt).

| Case | CPython 3.14.7 behavior |
|---|---|
| `ContextVar('n')` then `get()` (unset, NO default arg) | `LookupError`; str(e) = `"<ContextVar name='n' at 0xADDR>"` (repr-based) |
| `ContextVar('n2', default=None).get()` | `None` — explicit default=None is a REAL default, must NOT raise |
| `cvd.get(None)` | `None` (returned) |
| `cvd.get(d)` with `d={'x':1}` | returns `d` **verbatim, identity** (`is d` True), incl. None |
| `ContextVar('n3', default='D').get()` | `'D'` |
| `cvm.get(None)` | `None` (call arg beats stored default) |
| unset var, `get(None)` | `None`; `get(sentinel)` returns sentinel identity |
| `set(v)` then `get()` | `v` |
| `reset(token)` then `get()` (no-default var) | LookupError again (unset restored) |
| `vs = ContextVar('vs', default='DEF'); t=vs.set('X'); vs.reset(t); vs.get()` | `'DEF'` (reset restores default-visible state) |
| `repr(cv)` no-default | `<ContextVar name='n' at 0x…>` (no `default=` part) |
| `repr(cvd)` with default | `<ContextVar name='n2' default=None at 0x…>` |
| double `reset(token)` | `RuntimeError: <Token used …> has already been used once` |
| reset token on wrong var | `ValueError: … was created by a different ContextVar` |

## Gap in the repo-authored stub (vendored_stdlib/_contextvars.py)
`__init__(self, name, default=None)` stores None for the no-default case, so
get() cannot distinguish 'no default supplied' (LookupError) from
'default=None' (return None). `self._default is not None` guard conflates them:
`ContextVar('x', default=None).get()` wrongly raises LookupError.

Fastapi trigger: routing.py:916 `_effective_route_context_var =
ContextVar("fastapi_effective_route_context", default=None)`;
routing.py:1326 `.get()` inside `get_route_handler` (reached via
`APIRoute.__init__ -> request_response(self.get_route_handler())`) raised
LookupError pre-fix — the exact T4 S4 stop (sl-super ours-ladder.err).

## Fix shape (per issue; gh #248 pins stay green)
- `_MISSING` sentinel: `__init__(self, name, default=_MISSING)`, `_default` stored.
- get(): set -> value; caller arg -> returned verbatim (identity);
  unset + `_default is not _MISSING` -> default (incl None);
  unset + `_MISSING` -> `LookupError(f"no context value set for {self._name!r}")`
  byte-exact as the stub's documented gh #248 message (CPython's own message is
  repr-based; the stub's deviation message is pinned by the header + the
  _py_warnings/_pydecimal LookupError consumers — kept).
- set/reset/token: unchanged (tuple token, documented v0 single-global-slot gap).
- NOT in scope: contextvars-accurate __repr__, token used/wrong-var errors,
  real context isolation (v0 posture documented in header).
