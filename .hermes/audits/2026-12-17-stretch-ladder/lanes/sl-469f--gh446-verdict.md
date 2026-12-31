# sl-small leaf verdict — gh #446 / #452 / #449 (2026-12-17)

Worktree `/Volumes/tmp/apwt/sl-small` (branch `sl/small-fixes` @ 1ab88652).
No git writes. vendored_stdlib untouched.

## Task 1 — gh #446 (httpx req.url prints ParseResult repr) — FIXED

**Root cause** (probed, not guessed): NOT a str-mixin posture issue.
CPython 3.14 namedtuples are tuple subclasses whose `str()` is the
NT-repr (verified: `str(urlsplit(...))` == "SplitResult(...)" on the live
3.14.7 oracle). httpx ships its OWN pure-Python
`httpx._urlparse.ParseResult(typing.NamedTuple)` that **defines
`__str__` rendering the URL**; `URL.__str__` delegates to it. Our engine
ignored user `__str__` on `ObjKind::NamedTuple` instances across every
conversion seam (str/print/f-string/%s/format) — and `%s` was broken even
for plain UserInstances (value-layer `to_str` = repr).

**Fixes (5 seams):**
1. `builtins.rs py_str_of`: NamedTuple-kind user-`__str__` dispatch arm
   BEFORE the repr_text short-circuit (native markers + object-owned
   virtuals excluded, so struct_time/version_info ride unchanged).
2. `interp.rs str_of_value`: NamedTuple arm routes through py_str_of
   (f-string `{nt}` base text).
3. `format.rs format_value`: NamedTuple added to the cls_defined kind
   list (empty-spec and explicit `format()` / user `__format__`).
4. `format.rs` strict-TypeError band: receiver-class name now resolves
   for NamedTuple-kind (was `object.__format__` text vs CPython
   `B.__format__`).
5. `%s` (gh443-adjacent, found via probe6): new `STR_HOOK` seam in
   `ap-obj/str_repr.rs` `'s'` arm, installed in `bytesfmt_hooks.rs`
   (same OnceLock pattern as BYTES_LIKE_HOOK) → CPython str() semantics.
6. `%r` + stash: interp.rs `stash_recursive` arm extended to NamedTuple
   (class `__repr__` wins in `%r`/`%s` value-layer route).
7. Bonus (surfaced by the pin): `__ap_namedtuple_repr__` now renders
   `self.__class__.__name__` — namedtuple SUBCLASSES repr under their own
   name (CPython `C(a=3)` was `NT(a=3)`).

**Evidence:** t3chat probe_s4 E2E vs staged httpx: byte-identical
stdout to CPython 3.14.7 both tiers (`S4 OK POST
http://127.0.0.1:1/v1/chat`), was the ParseResult field tuple pre-fix.
New differential `crates/ap-run/tests/namedtuple_strmixin_differential.rs`
(live-spawn 3.14.7 oracle, tier 0 + bytecode): **14/14 green**.

## Task 2 — gh #452 (fw2 posix pin) — FIXED (engine-side, NOT pin-row)

The issue's suggested "add the name to the pin list" is the WRONG fix,
proven: CPython 3.14.7 (brew darwin AND stock) has NO
`posix._readlink_flags` (dir-diff exactly one row; posixmodule.c defines
no such attr; python3.15 `NODEV` accounts for its 257 vs 3.14's 256).
The row is an ENGINE EXTRA: gh #301 (80f6373c) deliberately removed it
("extra row — oracle darwin dir(os) has no such name, no vendored file
reads it"); merge 52193da2 resurrected it by taking the wrong side of a
conflict hunk in builtins_modules.rs (blame: acd990fa line survived the
merge's comment rewrite). The fw2 pin is RIGHT (256 + live reference).

**Fix:** deleted the re-added row (`builtins_modules.rs` ~13456), with a
gh #452 comment citing provenance. `fw2_misc_faces` **9/9 green** incl.
the live-drift check (`posix_ospath_faces` passes against both recorded
bytes AND live 3.14.7).

## Task 3 — gh #449 (inspect.getargs TypeError) — REPRODUCED + FIXED

Standalone repro (`.scratch/gh446/probe_np.py`, no numpy): `inspect.getargs(f.__code__)`
raised "'...' is not a code object". Two seams:
1. `inspect.iscode` = `isinstance(co, types.CodeType)`; CodeType is the
   interned "code" Type but our code carriers are `Namespace("<code>")` —
   `type_matches` exact-name compare missed them (gh #275's `type()` arm
   already spells this pair). Fixed in builtins.rs type_matches:
   `<code>` Namespace satisfies "code"/"CodeType".
2. co_varnames was DECLARATION order (`a,b,args,c,kw`); CPython layout is
   positional, kwonly, varargs, varkw (`a,b,c,args,kw`) — getargs slices
   by count, so even a passing iscode returned varargs='c'. Fixed in
   interp.rs `__code__` mint.
Pinned in the new differential (`inspect_getargs_on_code_objects`):
green, byte-exact vs oracle incl. posonly + functools.wraps shapes.

## Gates (final binaries)

- ap-run `--lib`: 37/0 ✓
- ap-cli `stdlib_modules_differential`: 60/0 ✓ (release, AP_REQUIRE_REFERENCE=1)
- fw2_misc_faces 9/0 ✓; namedtuple_strmixin_differential 14/0 ✓;
  gh260_format_obj 21/0 ✓; gh429_bytes_format 10/0 ✓; join_fastpath 16/0 ✓;
  split_fuse 11/0 ✓; gh228_platform 20/0 ✓; metaclass_enum 14/0 ✓;
  fix_pass 20/0+1ign ✓; gh212_os_posix 15/0 ✓; gh422_stdlib_faces 13/0 ✓;
  gh236_codeop 8/12 — **identical 12-name failure set on clean base tip
  (A/B with fresh binaries)**: pre-existing red at 1ab88652, not leaf-caused;
  facenames_small 8F — same set base vs mine (pre-existing, A/B'd).
- cargo fmt: my hunks clean; only PRE-EXISTING drift remains
  (interp.rs ~17468 hunk, present on base at ~17444).
- Disk never hit Errno-28; peak /Volumes/tmp 91%.

## Residual divergences recorded (out of scope, probed)

- NamedTuple `__bytes__` not wired (bytes(nt) → b'\x01' value-layer);
  pre-existing, no httpx dependency.
- NamedTuple subclass `+` tuple (`C(1,2)+(5,)`) TypeError — subclass
  binop inheritance gap; pre-existing.
- join TypeError text says `object found` (CPython names the class) —
  deliberately NOT changed (join_fastpath pins parity; the comment at
  tests/join_fastpath_differential.rs:151 documents it as a known gap).
- co_flags stub = 67 vs CPython 3 (NEWLOCALS bit + NOFREE); no oracle
  pin found; left alone.

## Files

Modified: crates/ap-run/src/{builtins.rs, format.rs, interp.rs,
builtins_modules.rs, bytesfmt_hooks.rs}, crates/ap-obj/src/str_repr.rs.
Added: crates/ap-run/tests/namedtuple_strmixin_differential.rs;
.scratch/gh446/ (probes, httpx lock+cache refs).
