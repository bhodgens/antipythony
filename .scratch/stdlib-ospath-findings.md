# stdlib differential probe findings: os.path + pathlib (gh #655 cause-class format)

Probe: `.scratch/probe-ospath.py` — 12 byte-exact cases (stdout+stderr+rc),
oracle `/opt/homebrew/bin/python3.14` (3.14.7) vs antipythony
`target-r20/release/antipythony` built from main @ a9753ce9f (origin tip
verified). Fence-run via fence-run.sh, APX_CE_* scrubbed per run. Raw
transcript: `.scratch/probe-ospath.out`.

## Verdict table

| case | verdict | divergence |
|---|---|---|
| op01_join_split (join/split/splitext/base/dirname) | **RED** | stdout byte 18 + missing rc=1 |
| op02_splitext_base_dir | GREEN | — |
| op03_normpath_abspath (normpath/abspath + caret band) | **RED** | stderr caret band |
| op04_relpath_commonprefix | GREEN | — |
| op05_exists_isfile (exists/isfile/isdir/mkdir-rmdir) | **RED** | stderr caret band |
| op06_expanduser_misc (expanduser/expandvars/getsize) | **RED** | stdout byte 16 |
| op07_pathlib_construction (Path//, name/suffix) | GREEN | — |
| op08_pathlib_name_stem (stem/suffixes/parents/.hidden) | GREEN | — |
| op09_pathlib_fs_checks (is_dir/is_file/exists) | GREEN | — |
| op10_pathlib_glob (glob/*/iterdir/read_text on real tree) | GREEN | — |
| op11_pathlib_read_write (write_text/read_bytes/resolve) | GREEN | — |
| op12_pathlib_errors (FileNotFoundError/FileExistsError texts) | GREEN | — |

**TOTAL: 12 cases — GREEN 8, RED 4.**

pathlib is fully GREEN (construction, name/suffix/stem/parents, fs checks,
glob over a real tree, read/write/resolve, exception texts). Every RED is an
os.path-layer defect; three of the four share one root cause class.

## RED details

### op06_expanduser_misc — `os.path.expandvars` is the identity function

Byte diff (stdout, byte 16): `True\nTrue\nplain\nTrue\nTrue\n` vs
`True\nTrue\nplain\nFalse\nTrue\n` — the False line is
`p.expandvars('$HOME/x') == p.expanduser('~') + '/x'`.

Minimal repro (verified both sides):
```python
import os; os.environ['PXV'] = '/tmp'
import os.path as p
p.expandvars('/a$PXV/b')   # oracle '/a/tmp/b', apx '/a$PXV/b'
p.expandvars('${PXV}/x')   # oracle '/tmp/x',    apx '${PXV}/x'
p.expandvars('$HOME/x')    # oracle expanded,    apx unchanged
```

**Suspected cause file:** `crates/ap-run/src/builtins_modules.rs:18266`
```rust
"expandvars" => Ok(s(str_arg(required(args, "expandvars")?, "expandvars")?)),
```
Missing arm: the native `call_posixpath` dispatch implements expandvars as an
identity over the string arg. The vendored pristine body
(`vendored_stdlib/posixpath.py:291` `def expandvars`) IS present and DOES run
to completion under this engine (verified: manual `exec` of the vendored file
in a user ns expands correctly, and `_varpattern`/`__all__` copied onto the
module face), but the augment copy-loop
(`crates/ap-run/src/importer.rs:4022`, `wins || cns.get(&k).is_none()`) keeps
the NATIVE marker for every namesake not on `VENDORED_WINS` — and posixpath
is not in the `wholesale` list (importer.rs:3975-4012). Same name-gated
copy-loop keeps the native `defpath = ':'` where the vendored/CPython value is
`'/bin:/usr/bin'`. Fix shape: add `expandvars` (+ `defpath`) to a
posixpath-scoped VENDORED_WINS band, or flip the `wholesale` predicate for
`posixpath`/`os.path` — the vendored body already runs clean under this
engine.

### op03_normpath_abspath + op05_exists_isfile — module-attr AttributeError misses the traceback caret band

Both cases diverge ONLY in stderr caret geometry (stdout + rc identical):
```
oracle:   p.abspath('') == p.getcwd())
                             ^^^^^^^^
apx:      p.abspath('') == p.getcwd())
          ~~~~~^^^^^^^^^^^^^^^^^^^^^^^^^^^^^
```
and likewise for `p.join(p.getcwd(), ...)`. The message line
(`AttributeError: module 'posixpath' has no attribute 'getcwd'`) is
byte-identical.

Minimal repro (verified):
```python
import os.path as p
x = p.getcwd + 1        # oracle bands ^^^^^^^^ under p.getcwd; apx bands nothing
y = 2
```
Object-attribute misses (`c.attrmissing + 1` on a class instance) band
correctly; ONLY module-qualified misses lose the band.

**Suspected cause file:** `crates/ap-run/src/tb_caret.rs:1415-1425`
(the ATTRIBUTE family arm) with the message parser at
`crates/ap-run/src/tb_caret.rs:1500-1508`:
```rust
fn attr_error_name(msg: &str) -> Option<&str> {
    const SEP: &str = "' object has no attribute '";
    let rest = msg.strip_prefix('\'')?;   // <- module misses never match
```
Missing arm: interp.rs emits the module-qualified wording
`module '{name}' has no attribute '{attr}'`
(`crates/ap-run/src/interp.rs:6204-6206`, the gh issue-#8 family, pinned
byte-exact in tests/corpus/values/V070) — `attr_error_name` only parses the
`'Type' object has no attribute 'x'` shape, so the AttributeError arm returns
None and `render_exc_section` (crates/ap-run/src/interp.rs:630) prints no
band, while the ~~~~~ call-anchor band CPython would NOT show still fires
upstream. Fix shape: teach `attr_error_name` the
`module '<name>' has no attribute '<attr>'` form (then the existing
`attr_occurrence` dotted-base walk at tb_caret.rs:1053 handles the span).

### op01_join_split — `os.path.join()` with zero args returns `b''` instead of raising

Byte diff: oracle raises at the 5th print
`TypeError: join() missing 1 required positional argument: 'a'`, rc=1; apx
prints `b''` and continues through split/splitext rows, rc=0.

Minimal repro (verified):
```python
import os.path as p
p.join()          # oracle TypeError; apx returns b'' silently
p.split()         # both raise, but apx text: 'split() missing required argument'
                  # oracle: "split() missing 1 required positional argument: 'p'"
```

**Suspected cause files (two arms):**
1. `crates/ap-run/src/builtins_modules.rs:18012-18040` — the native
   `call_posixpath` "join" arm accumulates over `args` with no arity check:
   zero args falls through to the empty accumulator and, with `any_str ==
   false`, returns `Value::Bytes(b'')`. Missing arm: an
   `args.is_empty()` guard raising CPython's
   `join() missing 1 required positional argument: 'a'`.
2. `crates/ap-run/src/builtins_modules.rs:5899-5901` — the shared
   `required()` helper produces `"{fname}() missing required argument"`;
   CPython's arity wording is
   `"{fn}() missing 1 required positional argument: '{param}'"`. Every
   os.path fn that routes through it (split/splitext/getsize/...)
   diverges on the no-arg TypeError text (split text verified divergent;
   join never even reaches it).

## Non-RED observations (disclosed, no verdict impact)

- `sys.modules` lacks os/os.path/posixpath/genericpath at startup and after
  `import os.path` (oracle seeds all five). No probe case observed this;
  flagged for a future sys.modules-surface probe.
- `p.join('a', 1)` TypeError text: apx `join() argument must be str, not int`
  vs oracle `join() argument must be str, bytes, or os.PathLike object,
  not 'int'` (same site as RED 3 above, wording arm).
- One probe-authoring flake was fixed in-place: st13 originally carried an
  escaped `\\n` inside an f-string literal (SyntaxError both sides, but
  caret columns differed); corrected to a real newline, case now GREEN.
