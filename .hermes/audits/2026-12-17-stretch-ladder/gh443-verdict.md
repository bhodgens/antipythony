# gh #443 — t3chat stage re-score vs current trunk (measurement leaf, 2026-12-17)

Binary: `/Volumes/tmp/aptarget/docsperf/release/antipythony` (built 2026-12-17,
trunk `ce85c1ef`, `antipythony 0.1.0`).
Driver: `t3chat/t3chat.py` (unmodified), invoked per NEXT-T3.md:
`cd /Volumes/tmp/apwt/stretch-ladder && APX_EXT_DIR=t3chat/deps antipythony run t3chat/t3chat.py`.

Staging note (environment prep, not a trunk finding): the 2026-11-23 manual
staging under the old cache dir was gone (`~/.cache/antipythony/` has only
`build/`). I re-staged the same pure-py set into
`.scratch/gh443/cache/site-packages` via
`uv pip install --target ... --no-deps pydantic==2.14.1 httpx==0.28.1 rich==15.0.0`
(+ lock-pinned pure siblings: annotated-types, typing-extensions 4.16.0,
typing-inspection, httpcore, h11, anyio, certifi, idna, sniffio,
markdown-it-py, mdurl, Pygments) and ran with
`ANTIPTYHONY_CACHE=/Volumes/tmp/apwt/stretch-ladder/.scratch/gh443/cache`.
The vendored_stdlib the binary resolves is `/Users/caimlas/.git/worktrees/leaf-docsperf/vendored_stdlib`
(build-machine path baked into the release binary; content == trunk tree,
verified `diff -rq` clean vs `stretch-ladder/vendored_stdlib`).

## Stage table (previous state = header record 2026-11-23, NEXT-T3.md)

| Stage | Description                     | 2026-11-23 | 2026-12-17 (ce85c1ef) | Evidence |
|-------|---------------------------------|------------|------------------------|----------|
| S0    | `import pydantic_core` (ce path)| GREEN      | **GREEN**              | `S0 OK type` |
| S1    | `import pydantic` (2.14.1)      | GREEN      | **GREEN**              | `S1 OK 2.14.1` |
| S2    | `from pydantic import BaseModel`| BLOCKED    | **BLOCKED** (F-STRUCT-1 unchanged) | `ImportError: cannot import name 'BaseModel' from 'pydantic'` |
| S3    | `import httpx` + `Client(...)`  | BLOCKED    | **GREEN** (F-VENDORED-1 closed) | `S3 OK Client`, RC=0, stderr 0 bytes |
| S4    | build_request offline + read    | (behind S3)| **GREEN**              | `S4 OK POST ParseResult(...)`, `S4B OK 30 bytes`, RC=0 |
| S5    | `rich.panel` render to StringIO | BLOCKED    | **BLOCKED** (new wall) | `AttributeError: 'ConsoleOptions' object has no attribute 'max_width'` |

Full-driver run (`run1`): RC=1, stops at S2 exactly as before — stdout
119 B / stderr 3268 B (sha256 prefixes `453c3649271a7aab` / `7bcefbb422a9e066`);
S3–S5 therefore scored via per-stage t3chat-style copies under `.scratch/gh443/`.
No hangs anywhere; all runs completed well under 120 s.

## Exact failure bytes

### S2 (driver run1; inner chain identical to 2026-11-23 record)
stdout (119 B, exact):
```
STAGE S0 import pydantic_core
S0 OK type
STAGE S1 import pydantic
S1 OK 2.14.1
STAGE S2 from pydantic import BaseModel
```
stderr (3268 B) — head/tail (full in `.scratch/gh443/run1.err`). Note the
frames are now much cleaner than the 11-23 record (attribution partly fixed,
F-INTERP-2 narrowed): the chain shows
`pydantic/__init__.py:451 __getattr__ -> import_module` then scrambled
`typing.py:3082 NamedTupleMeta.__new__` / `functools.py:61 update_wrapper` /
`dataclasses.py:1316 _update_func_cell_for__class__` repeats, terminating:
```
  File "/Volumes/tmp/apwt/stretch-ladder/.scratch/gh443/cache/site-packages/pydantic/__init__.py", line 451, in __getattr__
    module = import_module(module_name, package=package)
  ...
  File "/Users/caimlas/.git/worktrees/leaf-docsperf/vendored_stdlib/dataclasses.py", line 532, in _FuncBuilder.add_fns_to_class
    annotation_fields, return_type = self.method_annotations[name]
  File "/Users/caimlas/.git/worktrees/leaf-docsperf/vendored_stdlib/_collections_abc.py", line 801, in Mapping.get
    return self[key]
ImportError: cannot import name 'BaseModel' from 'pydantic' (/Volumes/tmp/apwt/stretch-ladder/.scratch/gh443/cache/site-packages/pydantic/__init__.py)
```
Same terminal exception + same dataclasses/`_update_func_cell_for__class__`
inner chain as 2026-11-23 → F-STRUCT-1 is NOT fixed on ce85c1ef.

### S3/S4 — now GREEN (F-VENDORED-1 closed on trunk)
`urllib/request.py` (vendored) now has `parse_http_list` at line 1408.
probe_s3 stdout (exact, 35 B): `STAGE S3 import httpx\nS3 OK Client\n`, stderr 0 B.
probe_s4 stdout (exact, 205 B):
```
STAGE S3 import httpx
S3 OK Client
STAGE S4 build request (offline)
S4 OK POST ParseResult(scheme='http', userinfo='', host='127.0.0.1', port=1, path='/v1/chat', query=None, fragment=None)
S4B OK 30 bytes
```
Differential vs CPython oracle (`/opt/homebrew/bin/python3.14`, same staged
site-packages via PYTHONPATH): identical except `req.url` **repr shape** —
CPython prints `S4 OK POST http://127.0.0.1:1/v1/chat`; antipythony prints the
full `ParseResult(...)` fields. URL str/repr divergence, minor (F-URL-REPR).
Body bytes identical (30 B).

### S5 — still BLOCKED, at a NEW wall (F-VENDORED-2 closed; F-INTERP-1 morphed)
colorsys now vendored (`vendored_stdlib/colorsys.py` exists, 186 entries) —
the 11-23 `ModuleNotFoundError: No module named 'colorsys'` is gone. The
11-23 `io.UnsupportedOperation: fileno` wall is also gone at import/init time:
probe_s5a shows `from rich.console import Console` / `from rich.panel import
Panel` / `Console(file=..., width=40, force_terminal=False, no_color=True)`
all succeed (`S5a Console init OK 40`). The new failure is at first render
(`con.print(Panel(...))`):
stdout (56 B, probe_s5a): `STAGE S5 import rich + render` +
`S5a imports OK` + `S5a Console init OK 40`.
stderr (13887 B, head/tail; full in `.scratch/gh443/s5a.err`; the s5 full-stage
variant is 13935 B with the same terminal exception):
```
Traceback (most recent call last):
  ...
  File ".../rich/console.py", line 1024, in Console.size
    width, height = os.get_terminal_size(file_descriptor)     [repeated frames]
  File "/Users/caimlas/.git/worktrees/leaf-docsperf/vendored_stdlib/os.py", line 35, in _Environ.__getitem__
    raise KeyError(key) from None                             [KeyError: b'LINES' / KeyError: 'LINES' intermediate]
  File ".../rich/console.py", line 508, in _is_jupyter
    get_ipython  # type: ignore[name-defined]
  File "/Users/caimlas/.git/worktrees/leaf-docsperf/vendored_stdlib/dataclasses.py", line 532, in _FuncBuilder.add_fns_to_class
    annotation_fields, return_type = self.method_annotations[name]
AttributeError: 'ConsoleOptions' object has no attribute 'max_width'
```
Frame attribution is still scrambled (F-INTERP-2 persists: os.py/_collections_abc
frames interleaved with rich frames, repeated `Console.size` lines), but the
terminal exception is a real one: rich's `ConsoleOptions` dataclass instance
lacks `max_width` — the dataclass-field machinery (same `dataclasses.py:532
_FuncBuilder.add_fns_to_class` / `1316 _update_func_cell_for__class__` complex
 implicated in S2) is dropping or mis-registering fields, so `Console.width`
read of `self.options.max_width` fails. This is an **interp/dataclasses-surface
wall, not a vendored gap**: CPython 3.14 renders the same probe fine
(`S5 OK 123`, DONE True).

## Verdict summary

- **GREEN now: S0, S1, S3, S4** (S3/S4 flipped from BLOCKED — F-VENDORED-1
  closed on trunk; `parse_http_list` restored in vendored urllib.request).
- **Still BLOCKED: S2 (F-STRUCT-1, unchanged repro), S5 (new wall:
  rich ConsoleOptions dataclass field loss → `max_width` AttributeError;
  F-VENDORED-2 colorsys CLOSED).**
- Remaining gates for a full chat-turn reach: (1) S2 re-entrant lazy-import
  chain (interp-owned, F-STRUCT-1), (2) S5 dataclass field machinery
  (`ConsoleOptions.max_width`; likely the same `_FuncBuilder`/`add_fns_to_class`
  family S2 implicates), (3) minor: `req.url` repr divergence vs CPython.
- No hangs; driver extension seam (`APX_EXT_DIR=t3chat/deps`) needed nothing
  beyond the committed deps.

Artifacts: `.scratch/gh443/{run1,s3,s4,s5,s5a}.{out,err}`, probes
`.scratch/gh443/probe_s{3,4,5,5a}.py`, staged cache
`.scratch/gh443/cache/site-packages/`. `t3chat/t3chat.py` untouched; no git
writes.
