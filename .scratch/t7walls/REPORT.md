# T7 rich walls (gh #602) — fixer report (FINAL)

Branch: `fix/602-rich-walls` @ 614836f6 (worktree `/Volumes/tmp/apwt/t7walls`, base origin/main 61ee8b6a).
Target dir: `/Volumes/tmp/aptarget/t7walls` (RELEASE binary, mtime > newest source edit, sha-verified by gate run).
Oracle: `/opt/homebrew/bin/python3.14` (3.14.7), absolute path in every differential. All runs fenced.

## Verdict: 3 of 4 walls fixed solid GREEN. Corpus 15/16 byte-identical (case 15 priced, not fixed).

| case | before | after |
|---|---|---|
| 10_syntax_pygments | AttributeError type.__call__ | **BYTE-IDENTICAL** |
| 11_pretty_dataclass | truncated rc=0 | **BYTE-IDENTICAL** |
| 14_progress_fixed_ticks | No module named mmap | **BYTE-IDENTICAL** |
| 15_traceback_fixed | AttributeError type.__call__ | renders CORRECT bytes but **HANGS** — priced to gh #538 band |

## Root causes + fixes (commit 614836f6)

### Wall A — type.__call__ face (cases 10 + 15)
- **Root cause** (live-repro'd, isolated): pygments `RegexLexerMeta.__call__` executes an EXPLICIT
  `return type.__call__(cls, *args, **kwds)`. The interned type-class payload (classes.rs `type_class`)
  carried only `__new__`/`__instancecheck__`/`__subclasscheck__`, so the plain attr read raised
  `AttributeError: type object 'type' has no attribute '__call__'` (fired at rich/syntax.py:495 AND inside
  pygments/lexer.py:664). The existing `type.__call__` virtual only fired in the metaclass super()-chain
  (parked marker), never on a bare attr read.
- **Fix**: (1) seed `"__call__"` → `type.__call__` BuiltinFn marker in the type-class dict;
  (2) dispatch arm (interp.rs) now accepts the UNPARKED marker — subject class = args[0], remaining args are
  the ctor args (`type.__call__(cls, *a) == cls(*a)`).
- **Two regression traps found and fixed during bring-up** (each caught by live probe before landing):
  - instantiate's metaclass consult (classes.rs) now resolves `type` as the metaclass and hits the new
    marker via the static-builtin arm → called with bare ctor args → `SystemError: class without payload`
    on EVERY plain class construction (vendored os augment AUGFAIL). Fix: consult skips the
    `type.__call__` marker — in that position it IS the default allocation path, fall through.
  - the dict route originally set the supercall flag before its fallible steps; the os-augment failure left
    a STALE flag that silently suppressed the next class call's metaclass-__call__ consult (repro: any
    script importing os then instantiating a Meta(type) subclass skipped Meta.__call__). Fix: dict route
    sets the flag only after type_of succeeds, immediately before instantiate (which consumes it); parked
    route keeps flag-before semantics.
- Also fixed en route: `RegexLexerMeta.__call__` was never being CALLED for classes defined in IMPORTED
  modules (main-script classes consulted the metaclass, imported-module classes didn't) — same stale-flag
  mechanism; both now consult.

### Wall B — instance-side `__new__` read (case 11's silent truncation)
- **Root cause**: rich `Style._add` (style.py:734) runs `self.__new__(Style)` — an INSTANCE attr read of
  `__new__`. Instance attr miss raised AttributeError → rich's render generator died mid-line → `pprint`
  truncated at `P(name='alpha', n=` with rc=0 (silent drop).
- **Fix**: instance_attr final-miss region answers the cached `__object_new2__` virtual (same marker the
  class-side arms serve) when no MRO dict carries `__new__`; dispatch parks nothing (target class arrives
  as args[0], matching the `self.__new__(Style)` call shape).

### Wall C — mmap module face (case 14)
- **Root cause**: rich/progress.py:12 `from mmap import mmap`; no mmap face registered.
- **Fix**: `mmap_stub_module()` registered at the native-module dispatch in importer.rs: the mmap type
  token (`interned_type_pub("mmap.mmap")`), `error` riding a new EXC_TREE row
  `("mmap_error", Some("OSError"))` with `__module__ = "mmap"` (CPython: `mmap.error.__mro__[0] is OSError`),
  `__loader__` = BuiltinImporter, `__package__` = '', and the darwin-oracle constant table (ACCESS_DEFAULT 0/
  READ 1/WRITE 2/COPY 3, PROT_READ 1/WRITE 2/EXEC 4, MAP_SHARED 1/PRIVATE 2/ANON 4096/FIXED 16/HASSEMAPHORE
  512/JIT 2048/NOCACHE 1024/NORESERVE 64, MADV_* 0-5, PAGESIZE/ALLOCATIONGRANULARITY 16384).
- **Priced not fixed**: real mmap() CONSTRUCTION is not wired (calls would need fd mapping); rich only uses
  the name as a type annotation, so the corpus passes. Linux MAP_* constant values differ from darwin —
  platform-constant band priced for the linux CI leg.

### Wall C2 (discovered under case 14) — str.format PEP 3101 attribute/index path
- **Root cause**: after mmap import, progress advanced to `TaskProgressColumn.render`:
  `"{task.percentage:3.0f}%".format(task=task)` raised `KeyError: 'task.percentage'` — pystr format
  resolved ONLY exact kwargs keys (no dotted/indexed field paths).
- **Fix**: on kwargs miss with a dotted/bracketed field, walk the path from the kwarg root:
  `.attr` via `attr_get_public`, `[idx]` via `methods::subscript_get` (int keys parse as Int, else Str).
  Plain-name miss keeps the exact `KeyError(<raw name>)` semantics (byte-exact per the existing pin).

### Wall D — traceback caret (case 15): gh #538 overlap, DOCUMENTED AND SKIPPED
- After wall A, case 15 renders CORRECT bytes but the plain run **hangs forever**. Sampled live
  (sample, 3x repeats): hot path is `interp::gen_pull → generators::resume_live → … →
  methods::subscript_get` inside a rich render generator collected by a builtin (`collect`) — an infinite
  loop in rich's segment/text indexing driven by our traceback/caret data.
- **Content-line sensitivity** (3 deterministic A/B pairs): inserting ONE extra statement ANYWHERE before
  the `try` block (e.g. `print("start")` at top) makes the identical render complete in 6.1s with
  **byte-identical output** (verified vs oracle); changes AFTER `c.print(tb)` (signal arm, faulthandler
  dumps) also complete; renaming within the same line length still hangs. The loop depends on the exact
  (line-number, source-text) pair of the code frames rich renders from our traceback data — the gh #538
  caret band (PR #560 landed lane 2 there).
- **Not re-fixed** per brief instruction. Exact repro bytes: `/Volumes/tmp/t7rich/cases/15_traceback_fixed.py`
  (READ-ONLY corpus) = copy at `/Volumes/tmp/t7walls-probe/c15copy.py`. Sample traces:
  `/tmp/t15_sample*.txt` (transient). Zombie interpreters from aborted probes were killed.

## Gates (all on the committed tip's release build)
- Rich corpus: **15/15** of the non-hanging cases byte-identical vs oracle (full 16-case run, case 15 excluded).
- `stdlib_modules_differential`: **60/60** passed.
- New pins `crates/ap-cli/tests/gh602_rich_walls_differential.rs`: **6/6 passed**
  (type-call attr face, instance-new read face, pygments lexer callable end-to-end, mmap module face,
  pretty dataclass pprint byte-exact, rich Syntax render byte-exact). Case 15 hang intentionally NOT pinned
  (would hang CI); documented in the test header.
- `cargo fmt --all --check` clean at HEAD.
- RED-first note: pins were written against the wall symptoms (live-fenced RED traces captured pre-fix in
  this report's history: type.__call__ AttributeError, mmap ModuleNotFoundError, KeyError 'task.percentage',
  instance __new__ AttributeError, truncation at `P(name='alpha', n=`); all pins verify byte-exact GREEN on
  the fixed build.

## Deliverables
- Branch `fix/602-rich-walls` @ 614836f6 (worktree `/Volumes/tmp/apwt/t7walls`; NOT merged to main).
- Files: `crates/ap-run/src/classes.rs`, `crates/ap-run/src/interp.rs`, `crates/ap-run/src/importer.rs`,
  `crates/ap-run/src/builtins_modules.rs`, NEW `crates/ap-cli/tests/gh602_rich_walls_differential.rs`.
- This report.

## Follow-ups priced (for the orchestrator / later leaves)
1. Case 15 hang → gh #538 caret band: render-loop hang on exact (line, text) shape; suspect tb_caret.rs
   line-extraction feeding rich, or a rich while-loop over segments whose exit depends on our string data.
2. mmap real construction (native fd mapping) — rich only annotates today; stdlib ecosystem probes will hit it.
3. Linux MAP_* constant values (darwin table pinned; linux CI leg needs its own values or a cfg split).
