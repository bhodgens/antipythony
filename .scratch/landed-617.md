## LANDED: tuple-subclass unpack + container payload faces (2026-12-23, main @ 49528345)

**gh #617 fixed and on trunk** (cherry-picked 4d9bce20 as 49528345, linear,
fmt-clean, pushed 8e578591..49528345). Orchestrator verified first-hand on
a fresh build of the pushed tip: unpack/repr/set-len probe byte-identical
vs CPython 3.14.7; pin suite 13/13; stdlib_modules_differential 60/60.

What the fix covers:
- tuple/list subclass instance unpack (incl. NamedTuple) - the wall behind
  13/16 rich gate cases
- gh #615 tuple-derived instance repr (fixed in the same payload-read arm)
- set/frozenset subclass payload faces (len/contains/iter) - found RED in
  the sibling sweep, fixed in the same commit
- dict/bytearray verified already-green on main

**T7 rich gate impact: 12/16 cases now byte-identical GREEN** (9 previously-
red cases re-verified + 3 originals). Remaining 4 reds are unrelated walls:
10 pygments lexer-call face, 14 progress mmap, 15 traceback caret (gh #538
band), 11 pretty dataclass truncation (separate pretty-repr face).

Verification lesson recorded: my session shell carried
CARGO_TARGET_DIR=/Volumes/tmp/aptarget/t617 (inherited from a leaf command
pattern), silently redirecting main-tree builds to the leaf's target dir -
the "main binary" I first probed was a 07:42 stale build. Unset + rebuild +
mtime check resolved it; both binaries now verified green.
