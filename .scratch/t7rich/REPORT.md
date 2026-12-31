# T7 rich render-band differential gate (gh #602) — FINAL

- Binary: /Users/caimlas/git/antipythony/target-r20/release/antipythony
  sha256 8651b8d55580573184ca8796e59e9aed34861ff277ae027c92cd499a001ce8d7
  (Mach-O, mtime 2026-12-22 23:06:40 = pushed tip 50aee682; NO-BUILD lane, no cargo)
- Oracle: /opt/homebrew/bin/python3.14 → Python 3.14.7 (version confirmed in logs)
- rich 14.3.3 staged from /Users/caimlas/.venv/lib/python3.14/site-packages on BOTH arms
  (sys.path.insert at the top of every case; pygments 2.21.0 in same venv for case 10)
- Fence: ~/.hermes/skills/software-development/antipythany/scripts/fence-run.sh (8 GB / 3600 s)
- Determinism pin: Console(width=80, force_terminal=False, legacy_windows=False, _environ={})
- Corpus: 16 fixed cases under /Volumes/tmp/t7rich/cases/ (no Live/animation frames;
  progress bars rendered only at explicit ticks via pr.refresh() per advance)
- Both arms byte-compared: stdout bytes + exit rc. Reference bytes: /Volumes/tmp/t7rich/out/{py,apt}/

## VERDICT: RED — 3/16 GREEN

| case | py_rc | apt_rc | py_bytes | apt_bytes | verdict |
|---|---|---|---|---|---|
| 01_plain_text | 0 | 0 | 28 | 28 | GREEN |
| 02_text_object_no_spans | 0 | 1 | 52 | 31 | RED (1st print ok, styled Text dies) |
| 03_markup_basic | 0 | 1 | 16 | 0 | RED |
| 04_markup_styles | 0 | 1 | 36 | 0 | RED |
| 05_table_basic | 0 | 1 | 181 | 0 | RED |
| 06_table_justify | 0 | 1 | 343 | 0 | RED |
| 07_panel_basic | 0 | 0 | 543 | 543 | GREEN |
| 08_panel_boxstyle | 0 | 0 | 804 | 804 | GREEN |
| 09_rule | 0 | 1 | 691 | 0 | RED |
| 10_syntax_pygments | 0 | 1 | 243 | 0 | RED (different wall) |
| 11_pretty_dataclass | 0 | 0 | 36 | 0 | RED — SILENT byte loss |
| 12_pretty_nested | 0 | 0 | 47 | 0 | RED — SILENT byte loss |
| 13_tree | 0 | 1 | 83 | 0 | RED |
| 14_progress_fixed_ticks | 0 | 1 | 135 | 0 | RED (different wall: mmap) |
| 15_traceback_fixed | 0 | 1 | 2067 | 0 | RED |
| 16_columns_align | 0 | 1 | 144 | 0 | RED |

GREEN = all 16 byte-identical → NOT MET. Gate verdict: RED.

## Root-cause wall A (13/16 cases): tuple-subclass unpack yields empty sequence

Every RED except 10 and 14 dies with the same final exception:
  TypeError: cannot unpack non-iterable object
at rich/text.py:811 `_Span(offset+start, offset+end, style) for start, end, style
in text._spans` (a genexpr unpacking a list of NamedTuple spans), or the
equivalent loop_last unpack at text.py:792. Minimal repro needs NO rich —
5 lines (/Volumes/tmp/t7rich/repro24.py):

```python
class T(tuple):
    def __new__(cls, a, b, c):
        return super().__new__(cls, (a, b, c))
ts = [T(1, 2, "a")]
print([(x, y, z) for x, y, z in ts])   # CPython 3.14: [(1, 2, 'a')]
```

antipythony arm (fenced, rc=1):
  genexpr unpack → TypeError: cannot unpack non-iterable object
  listcomp unpack → TypeError: cannot unpack non-iterable object
  for-loop unpack → ValueError: not enough values to unpack (expected 3, got 0)
CPython 3.14.7: all three unpack correctly.

Isolation data points (all on the antipythony arm):
- `isinstance(p, tuple)` → True; `iter(p)` → correct values; direct
  `a, b, c = p` unpack → WORKS (repro23)
- genexpr/listcomp/for unpack of a plain tuple → WORKS (repro22)
- unpack of a USER TUPLE SUBCLASS instance → FAILS in all three statement
  forms; the for-loop variant reports the instance as length-0
- collections.namedtuple and typing.NamedTuple instances fail identically
  (repro20/repro21), so this is the generic tuple-subclass face, not rich

Classification: CLASS S (semantic, not just exactness) — any namedtuple in
an unpack position silently corrupts. This blocks rich markup (every
styled Text goes through the spans genexpr), tables, rules, trees, tracebacks,
columns, and Pretty indent guides. It likely blocks far more of the ecosystem
ladder (pydantic uses NamedTuple heavily).

Panel GREEN is consistent with this: Panel with plain-str bodies renders
box borders via Segment paths that never unpack spans on this arm; the two
GREEN cases are exactly the ones whose render path never touches span unpacking.

## Wall B (case 10, syntax highlighting): `type` object has no `__call__`

rich.syntax.py:495 `lexer = self.lexer or self.default_lexer` →
AttributeError: type object 'type' has no attribute '__call__' (pygments
lexer resolution calls get_lexer_by_name → class instantiation through a
stored class reference). Distinct engine face: a class object stored in an
instance attribute loses its callable-class face on attr call. NOT the
tuple-subclass wall.

## Wall C (case 14, progress bars): missing `mmap` module

rich/progress.py:12 `from mmap import mmap` → ModuleNotFoundError: No module
named 'mmap' on the antipythony arm. The corpus case itself is deterministic
(explicit pr.refresh() per tick; CPython prints the 100% bar byte-stable).
This is a stdlib coverage wall, not a rendering face.

## Wall D (cases 11/12, pretty-print): silent byte loss under soft_wrap

`rich.pretty.pprint(obj, console=c)` = `c.print(Pretty(obj), soft_wrap=True)`.
On the antipythony arm this RETURNS rc=0 with ZERO bytes on stdout (CPython
emits the pretty repr). Plain-text `c.print("x", soft_wrap=True)` works on
both arms, so the silent drop is the soft_wrap/crop=False path interacting
with the same span-unpack corruption inside Pretty's indent-guide Text.join —
the exception is swallowed and the buffer never fills. Exact observable:
`c.print(Pretty({"a": 1}), soft_wrap=True)` → apt: rc=0, b'' ; CPython:
b"{'a': 1}\n" (repro28). This is the worst failure class for gate purposes:
RED without any traceback. rich's own repr fallback would print
"<repr-error>" on CPython, so byte-comparison catches it — but only via
byte diff, not via rc.

## Single next wall

Land the tuple-subclass unpack face: instances of user `tuple` subclasses
(incl. namedtuple) must unpack by their tuple payload in FOR_ITER + unpack
(genexpr, listcomp, for-statement) — currently seen as length-0/empty.
Fix shape: the UNPACK_SEQUENCE fast path (and the iterable protocol for
tuple subclasses) must consult the instance's tuple storage, not a fresh
zero-length view. One engine fix unblocks 13/16 corpus cases; Wall B/C/D
are separate, smaller faces (pygments class-call attr face; mmap module;
soft_wrap exception swallowing) to pin after A lands.

## Repro/corpus artifacts (all preserved)

- /Volumes/tmp/t7rich/cases/ — 16 corpus cases (deterministic, pinned console)
- /Volumes/tmp/t7rich/out/py/ and out/apt/ — reference vs product stdout bytes
- /Volumes/tmp/t7rich/results.pkl — rc + bytes + stderr tails for both arms
- /Volumes/tmp/t7rich/repro24.py — minimal tuple-subclass repro (no rich)
- /Volumes/tmp/t7rich/repro28.py — silent soft_wrap byte-loss repro
- Nothing committed; no tracked files touched (scratch + /Volumes/tmp only).
