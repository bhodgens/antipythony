# RD-REDS report — fix/re-datetime-residual

Branch: `fix/re-datetime-residual` @ origin/main `1d2c04d59` (tip satisfies >= 1d2c04d59).
Worktree: `/Volumes/tmp/apwt/rd-reds`; `CARGO_TARGET_DIR=/Volumes/tmp/aptarget/rd-reds`.
Binary: `/Volumes/tmp/aptarget/rd-reds/release/antipythony` (mtime-verified 12:48, post-fix).
Oracle: `/opt/homebrew/bin/python3.14` (3.14.7). APX_CE_* scrubbed on every product run.

## Baseline finding (before any edit)

The `.scratch/probe-re.out` and `.scratch/stdlib-datetime-findings.md` artifacts were built
from a STALE binary: `target-r20` @ `5b063e4a9` (Dec 30 morning). Tip has since merged
`ae8290064` (re17 SyntaxWarning, js23), `dbcdd7645` (gh#671/#672: re18/re24 flags+defaults;
dt03/08/10/12/13/15/24) and `e5204b799` (_strptime.py restored into the tree AND the embedded
store row). Re-running both probes against a fresh tip build:

- re: 24/24 GREEN (re17/re18/re24 all already fixed at tip — nothing to do)
- datetime: 23/24 GREEN, dt14 RED (the tb_caret caret band: `~~~~^` on the OUTER
  `print(...)` call instead of the INNER `datetime.strptime(...)` call)

## What I fixed

### 1. dt14 caret band — nested-callee anchor (crates/ap-run/src/tb_caret.rs + interp.rs)

Oracle 3.14.7 (probed live): for `print(datetime.strptime('100%', '%%d%%'))` with the
next traceback frame `datetime.strptime`, the band anchors on the DEEPER frame's callee —
`          ~~~~~~~~~~~~~~~~~^^^^^^^^^^^^^^^^^` (17 `~` over the dotted callee, `^` from its
`(` through its matching `)`) — not the outer statement call (`    ~~~~~^...`).

- `tb_caret.rs`: `caret_band_for_frame` split into a public wrapper +
  `caret_band_for_frame_with_next(..., next_frame_fn)` + `caret_band_for_frame_inner`;
  new `next_frame_callee_band(ded, next_fn)` — locates the deeper frame's (possibly
  dotted) callee text on the frame line followed by an unmasked `(` (string-masked,
  no longer-identifier/dotted-chain-to-the-left guard), bands `~` over the callee and
  `^` from `(` through `match_paren` close. Runs BEFORE the outer call-anchor arm;
  `None` next-frame keeps the plain outer anchor byte-identical (g()/top() shapes
  re-verified by a guard test).
- `interp.rs` `render_exc_section`: passes `frames[idx+1]`'s qualname as `next_frame_fn`.

### 2. dt03 face — `_IsoRangeError` sentinel leak (vendored_stdlib/_pydatetime.py)

At tip, `date.fromisoformat('2024-13-01')` answered `type(e).__name__ == '_IsoRangeError'`
and a 5-hop MRO `[... 'ValueError', 'ValueError' ...]` where the oracle answers plain
`ValueError` (4-hop MRO). Fix: the three fromisoformat wrappers (date @~1084,
time @~1664, datetime @~1992) now CONVERT a caught sentinel to a plain ValueError with the
same args — `raise ValueError(*_ire.args) from None` — instead of re-raising the subclass;
structural parse errors stay wrapped by the blanket arm (oracle-verified:
`'2024-7-15'` still wraps to `Invalid isoformat string: ...`). The sentinel class itself
keeps its doc-marked role. DEVIATIONS.toml `_pydatetime.py` row re-declared
(sha `934613582258c0848d600666b45d68fe69ea088635b994d2b28a2e4d6422e166`).

An earlier variant (set the sentinel's `__name__ = "ValueError"`) was tried and REVERTED:
it fixed `__name__` but the MRO introspection still showed the extra subclass hop.

## Pin tests (RED→differential)

`crates/ap-cli/tests/rd_reds_residuals_differential.rs` — 12 tests, all GREEN on the fixed
binary:
- dt03 class face (type name/str/except-as/MRO over 4 date strings + time hour)
- dt03 malformed-wrapper guards (`2024-7-15`, `'x'*11`, `'2:0'` keep the wrapper text)
- dt14 nested-callee caret band (byte-exact band equality vs oracle + shape asserts:
  17 tildes, column 10)
- plain outer-call band guard (`def g/top()` shapes unchanged)

RED-verified: `dt03_iso_range_error_class_face` failed against the pre-fix binary
(`_IsoRangeError` tname + MRO hop), and `dt14_nested_callee_caret_band` failed pre-fix
(5-tilde outer band).

## Probe results (post-fix, fresh binary)

- re: **24/24 GREEN** (`.scratch/rd-reds/re-post.out`)
- datetime: **23/24 GREEN** (`.scratch/rd-reds/dt-post.out`); the single RED (dt14) is now
  the PRICED artifact pair only: (a) our extra pure-Python `_pydatetime.strptime` wrapper
  frame (CPython's datetime.strptime is C — no such frame), (b) the oracle echoes BOTH
  physical lines of the multi-line `raise ValueError(...)` statement at `_strptime.py:555-556`
  while our renderer echoes one line per frame. The caret BAND itself is byte-exact
  (divergence byte moved from 217 = the band, to 288 = the checkout path prefix).
  dt14 was already priced as "tb_caret caret-band artifact" by stdfix5; the band half is
  now CLOSED by this lane.

## Gates (all on my built binary, APX_CE-scrubbed, serialized)

- fmt clean (`cargo fmt --all -- --check`)
- stdlib-provenance OK (606 files, 165 deviated declared, refreshed row)
- strdtype differential 11/11 (the pinned gate)
- gh650 15/0, gh655 20/0, npband 10/0 (the stdfix5 gate set)
- rd_reds pins 12/12; stdlib_modules_differential 60/0; stdres_stdlib_red_pins 14/0+1 ignored
- ap-run: re_fuzz 12/12; gh538_tb_caret 18/0; gh451_bc_tb_band 13/0;
  bc_tb_propagation 9/0; traceback_lifecycle 15/0
- zero signal exits; no rc=139 in any run

## Residuals (NOT mine, listed per task discipline)

1. **re18/re24 at tip are GREEN** — no residual there. But `crates/ap-run/tests/
   re_differential.rs::types_and_names` is a PRE-EXISTING tip RED (49/50): gh#671 made the
   long flag names Opaque `re.<NAME>` markers while the short aliases (`re.S` etc.) stayed
   plain ints (`builtins_modules.rs:2140` `ns_const(&ns, "S", i(16))`), so
   `re.DOTALL is re.S` answers False (oracle True, same IntFlag member). Cause site =
   `builtins_modules.rs` (re-engine face, another lane's file). Deterministic from source,
   verified on origin/main's bytes; re_fuzz + the other 49 pins green.
2. **dt14 priced artifacts** (above): extra pure-Py wrapper frame + multi-line raise-statement
   source echo — renderer faces outside this lane's scope.
3. **dt10/dt15/dt24 cause sites** (`builtins_modules.rs` gmtime/%U/tm_gmtoff) were already
   fixed by dbcdd7645 — probes confirm GREEN; no work needed.
4. **Embedded-store staleness**: `embedded_stdlib/data.rs` still carries pre-gh#672
   `_pydatetime.py` bytes (dbcdd7645 also did not regen; store regen is the dedicated
   chore-commit pattern, cf. 34f3db134/d630bed0c). On-disk vendored wins in dev runs;
   AoT/standalone would serve the stale bytes until the next regen chore.

## Files changed (this branch only)

- `crates/ap-run/src/tb_caret.rs` (+98: nested-callee anchor band)
- `crates/ap-run/src/interp.rs` (+6: pass next-frame qualname)
- `vendored_stdlib/_pydatetime.py` (+12/-4: sentinel→plain ValueError conversion at the
  three fromisoformat wrappers)
- `vendored_stdlib/DEVIATIONS.toml` (sha + note refresh)
- `crates/ap-cli/tests/rd_reds_residuals_differential.rs` (new, 12 pins)

Nothing to main. **Committed: `7a49b5779` on `fix/re-datetime-residual`** (single commit on
top of origin/main `1d2c04d59`; tree clean post-commit).
