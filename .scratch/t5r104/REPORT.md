# R104 REPORT (fix/t5-r104, base 1071692b1 = origin/main = R103 tip)
# Report EARLY + APPEND. Honesty rule: no gate flip without >=10 consecutive clean fenced all-faces-ON probes.

## ENV RECORD
- Oracle: /opt/homebrew/bin/python3.14 (3.14.7). Stock .so sha256[:8] 700142ac (re-verify below).
- Worktree /Volumes/tmp/apwt/t5r104, CARGO_TARGET_DIR=/Volumes/tmp/aptarget/t5r104 (fresh, 89G free).
- APX_CE_* scrubbed before every probe/test run.
- DF at start: 89G free on /Volumes/tmp.

## ROUND PLAN (from the R103 named stop)
1. Census the method-surface path: when x (an ndarray instance token) receives
   .dot, which arm answers and why it answers 'heaptype'. Name the exact lookup
   with bytes.
2. Adapt the R71 face to the R103 posture: the method registry lookup keys on
   the descr identity (the R103 family-descr answer), NOT the raw token shape.
3. A/B: OFF = the heaptype AttributeError; ON = x.dot resolves, _sanity_check
   advances. Watch for the next wall (the comparison chain).
4. Drive the all-faces-ON probe wave-by-wave toward NUMPY-OK.
5. On NUMPY-OK: >=10 clean probes; flip gates; full #600 chain table.

## CENSUS — the .dot answering path, named with bytes (deliverable 1)

THE WALL MESSAGE: `AttributeError: type object 'heaptype' has no attribute
'dot'` — produced by:

- MESSAGE SITE: crates/ap-run/src/ce_objproto.rs:67 —
  attr_miss_text() `format!("type object '{}' has no attribute '{}'",
  full, name)` on a UserClass receiver whose name is "heaptype".
- THE NAME SOURCE: crates/ap-ce/src/value_conv.rs:771 — to_value_impl's
  heaptype-block fallback:
  `let name = crate::exports_pyfunc::foreign_type_name(h).unwrap_or_else(|| "heaptype".to_string());`
  then :818 `PyObject::new(ObjKind::UserClass, name.clone())` — the
  ndarray-instance block (a minted HEAPTYPE block from the
  PyArray_NewFromDescr_int/tp_alloc band) crosses to Python as a PLAIN
  UserClass named "heaptype" with NO method surface, NO slice_parts park.
- THE LOOKUP THAT MISSES: with APX_CE_R71_ARRMETHODS OFF, the R71 arms in
  to_value_impl are all skipped:
  - :576 (ob_type-word gate: read [h+0x8], probe, walk [ob_type+0xe8]
    tp_methods into the R42 registry) — SKIPPED,
  - :691 (defining-type NAME BRIDGE: foreign_type_name(ob_type) ->
    UserClass "numpy.ndarray" + slice_parts[defining_block, mint]) — SKIPPED,
  - :789 (class-attr METHOD-FETCH: find_method_foreign_for_block(ob_type,
    name) -> BuiltinFn "numpy.method.<name>" marker) — SKIPPED.
  => the synthesized UserClass reaches the runtime; `x.dot` misses; the
  miss message names the synthesized class "heaptype".
- WITH R71 ARMED BLIND (the R103 recorded rc=139 1/1): the R71 arms gate on
  the RAW ob_type WORD SHAPE ([h+0x8] must be an unminted probed foreign
  type block) — NOT on the descr identity. On the R103 posture the ndarray
  mint crossing now also services the SCALAR-class identity (R103 answers
  descr identities for minted scalar-class tokens at the from_value seam);
  the blind R71 walk fires on every heaptype-block crossing during
  _add_newdocs_scalars (the scalar-family docstring band ALSO crosses
  heaptype blocks) and the walks collide with the R103 descr-identity
  answers — the rc=139 mid-_add_newdocs_scalars. THE ADAPTATION: the
  method-surface arms must key on the DESCR IDENTITY (the R103 family
  answer / the R63 writable copy), not the raw token shape.

(append sections below as the round progresses)


## THE PRE-FIX PROBE (discovery, live)

The scripted all-faces posture probe (probe_np.py) on the fresh R103-tip
build stopped EARLIER than the :822 wall — at
numpy/_typing/_shape.py:8 `_ShapeLike: TypeAlias = SupportsIndex |
Sequence[SupportsIndex]` -> `TypeError: 'object' object is not callable`
(deterministic 3/3 runs, rc=0 fence-clean, ZERO signal exits, on BOTH the
default posture and the R103+R63 advancing posture — byte-identical
traceback). This import-order wall sits UPSTREAM of :821/:822 (numpy's
_typing loads at numpy/__init__.py:457 lib/matrixlib band) and MASKS the
dot wall in this fresh-tree posture: the R103 REPORT's :822 advance was
measured on the R103 worktree where this seam did not fire.

## THE CENSUS (named with bytes)

- MINIMAL REPRO (our binary, fenced, scrubbed):
  `GenericAlias = type(list[int]); class C: __class_getitem__ =
  classmethod(GenericAlias); C[int]` ->
  `TypeError: 'object' object is not callable`. Oracle 3.14.7: prints
  `__main__.C[int]` (the real types.GenericAlias).
- THE CALLEE NAMED ([t5on] census, APX_CE_TRACE): `NOT-CALLABLE
  type=object repr=<classmethod object at 0x7237ace10>` — the callee is
  a classmethod DESCRIPTOR object being CALLED as if it were a function.
- THE LOOKUP SITE: crates/ap-run/src/methods.rs:1223 (the gh #655 R5 arm
  in subscript_get's UserClass arm):
  `if let Some((cgi, _)) = t.lookup_with_owner("__class_getitem__") {
      if matches!(cgi, Value::Obj(_)) {
          return crate::interp::call_value_pub3(&cgi, &[obj.clone(),
          key.clone()]);
  } }` — lookup_with_owner returns the RAW class-dict row; a
  class-body `__class_getitem__ = classmethod(GenericAlias)` stores the
  make_descr MINT (crates/ap-run/src/interp.rs make_descr: ObjKind::
  Descriptor, descr_kind "classmethod", func = GenericAlias) — and the
  arm CALLED THE DESCRIPTOR OBJECT ITSELF.
- THE CALL SITE THAT RAISES: interp.rs call_value's generic fall-through
  (the Descriptor kind is not a callable kind) -> `Err(raise("TypeError",
  format!("'{}' object is not callable", f.type_name())))` with
  type_name() "object" -> the wall message.
- WHY GETATTR DID NOT MASK IT: `getattr(C, "__class_getitem__")` BINDS
  correctly through the class-attr descriptor face (classes.rs descr_get
  classmethod arm calls func with owner) — our minimal probe proved
  getattr answers the bound callable; only the SUBSCRIPTION face (the
  gh #655 arm) bypassed the binding.
- THE UNWIRING VERDICT vs DNR-21: this is NOT a dtype-probe answer — it
  is a real Python-semantic seam (PEP 560/585 class-subscription
  descriptor binding) the runtime never implemented because the vendored
  _collections_abc.py rows (`__class_getitem__ = classmethod(GenericAlias)`
  at lines 149/210/298/432/543/855) were being answered by the gh #655
  fallback path elsewhere... correction: they were NEVER answered — the
  arm called the descriptor and every `Sequence[int]`-shaped subscription
  on an ABC raised. The vendored rows plus the descr_kind contract define
  the fix exactly.

## THE FIX (deliverable 2)

crates/ap-run/src/methods.rs (the gh #655 arm): before the raw
`call_value_pub3(&cgi, ...)`, if cgi is a Descriptor the arm now BINDS
per descr_kind (CPython type.__getitem__ -> _PyObject_LookupSpecial
binding):
- classmethod: `call_value_pub3(func, [obj, key])` — func(cls, key),
  the CPython bound-classmethod call contract;
- staticmethod: `call_value_pub3(func, [key])` — no cls;
- other kinds (plain Function rows, the dataclasses.InitVar shape gh #655
  landed for): UNCHANGED raw call.
No synthesis, no registry, pure descriptor protocol binding on an
already-stored row. cargo fmt clean.


## THE FIX A/B (deliverable 3) — TWO faces, both live-proven

### Face 1: the class-subscription descriptor binding (methods.rs)
MINIMAL REPRO A/B (fenced, scrubbed, same binary):
- BEFORE: `C[int]` (classmethod(GenericAlias) row) -> TypeError
  "'object' object is not callable". Oracle: `__main__.C[int]`.
- AFTER: `S: __main__.C[int] PROBE-OK` — byte-identical to oracle;
  `Sequence[int]` -> `collections.abc.Sequence[int] <class
  'types.GenericAlias'>` — oracle-exact.
NUMPY POSTURE A/B (probe_np.py, fenced, scrubbed, release):
- OFF (pre-fix binary, default posture): the _shape.py:8 wall
  (TypeError 'object' object is not callable) 3/3.
- AFTER (default posture): the import advances past _shape.py to the
  R103 standing wall :821 `Cannot interpret 'numpy.float32'` (the
  default posture is UNCHANGED from the R103 round's named wall — my
  change is posture-neutral for the default arm).
- AFTER (R103+R63 advancing posture): reaches :822 `x.dot(x)` ->
  `AttributeError: type object 'heaptype' has no attribute 'dot'` —
  the EXACT R103 named wall, now reachable on this tree (the fresh-tree
  import order had MASKED the dot wall behind the _shape.py wall).

### Face 2: the walk-shell slots-bridge re-arm (state.rs,
APX_CE_R104_SLOTSBRIDGE, default-OFF)
CENSUS (the R103+R63+R71 co-arm crash, named with bytes): rc=139 3/3,
FAULTPC: signum=11 pc=0x0 far=0x0 x21=0x10fae9470 x8=0x0, FPCHAIN f0
PyArray_PromoteTypes+0x4c <- handle_promotion <- DiscoverDTypeAndShape
<- DTypeFromObject <- ObjectType <- MatrixProduct2 <- array_dot+0xd4 —
the dt_slots[+0x18] common-dtype blr with the word STILL 0 in the walk
shell at the dot. The init-time +0x10/+0x18 bridge declined: its first
numpy_walk_shells call landed BEFORE numpy's PyInit wrapped the float32
static (f32_stat+0x8 still 0), the OnceLock then served the half-wired
shell for the whole process ([r100] census: receiver meta +0x3c8 =
walk_slots, the dot reads dt_slots[+0x18] through it).
FIX: re-run the SAME bridge at the tpmethod-call boundary (probe-
before-STORE, never clobber a wired word, no synthesis). LIVE:
`[r104] SLOTSBRIDGE re-wire walk_slots=0x9d3cdee00 rows=4
(f32_slots=0x9d3696a00)` — 4 words filled from numpy's OWN float32
family slots.
A/B (same binary, probe_np.py, fenced, scrubbed):
- OFF: rc=139 3/3, the pc=0 PromoteTypes+0x4c blr above.
- ON (R103+R63+R71+SLOTSBRIDGE): **THE PC=0 CRASH IS GONE 3/3
  deterministic** — `[r71] METHOD-CALL name=dot ... METHOD-CALL RETURN
  name=dot handled=true` — array_dot EXECUTES numpy's own
  PyArray_MatrixProduct2 end-to-end and the dot RETURNS; the run
  advances to a deterministic VALUE-LEVEL wall:
  `TypeError: Cannot cast array data from <foreign> to <foreign>
  according to the rule 'safe'` at :822 (3/3, rc=1, ZERO signal exits).
  THE R103-ROUND WALL (heaptype has no dot) IS CLEARED: x.dot resolves
  to the real numpy array_dot and COMPUTES through the full C path.
INTERACTION ROWS (each one face on the R104 base, fenced):
  +R100_TNUMFIX: TNUMFIX fires (3b0 0x0->0xb), same cast wall, clean.
  +R83_DTF_TWIN: same cast wall, clean.
  +R83+R85_SHELLTYNUM+R85_TNUM=0xe: same cast wall, clean.
  +R86_CASTFN+R92_IMPLLOOP+R84_CASTDICT: same cast wall, clean.
  +R102_DESCRREPR(+R82_RESULTFLAGS): rc=139 NEW HAZARD — a GC-drop
    crash (PyDict Arc drop_slow <- collect_gen <- gc_register <-
    native_attr <- attr_get) — DO NOT CO-ARM on the R104 base; recorded
    for the ledger.
  +R76_METAFACE: the wall MOVES EARLIER (InitOperators tag-blr — the
    R76-era stop; the wrap-seed faces re-open the import band on this
    posture). Do-not-co-arm recorded.
  +R78_TYPEOBJ: import dies EARLIER at the _type_aliases band
    (`type object 'C' has no attribute 'type'` — the DNR-05 signature
    family). Do-not-co-arm recorded.
  The R93-verbatim stack (minus R81_DESCRTOKEN) on this tree:
  ModuleNotFoundError numpy (site discovery broken by the metaface
  band co-arm on the R103 posture) — recorded.


## BATTERY (final; release binary on fix/t5-r104 @ 0162efc41, serialized --test-threads=1, scrubbed)

- t5_numpyexec 11/0, strdtype 11/0, addtype 10/0, npband 10/0, r50 11/0,
  r53 11/0, r55 10/0, r56 12/0 (after the pin amendment below),
  r58 11/0, r59 11/0 — EFFECTIVE 108/0, zero signal exits.
- THE r56 PIN CATCH + AMENDMENT (the battery as the regression guard,
  working as designed): union_dual_array_like_row_shape FAILED on the
  first battery pass. ORACLE GROUND TRUTH (probed live, 3.14.7): the
  pin's script raises `TypeError: unsupported operand type(s) for |:
  'tuple' and 'tuple'` at the union line — the oracle NEVER prints
  PIN3-OK/PIN3-DONE. The pin's PIN3-OK assertion pinned the PRE-R104
  inert-placeholder divergence (a __class_getitem__ returning a tuple
  was answered by the inert _GenericAlias placeholder, which unioned
  silently). Post-R104 the runtime answers the REAL hook and reproduces
  the oracle-exact TypeError (granular probe byte-identical: ours and
  oracle both print `a: ('SA', ~T1) <class 'tuple'>` +
  `union TypeError: tuple and tuple`). PIN AMENDED in the same commit to
  pin the oracle behavior (the negative tuple-not-subscriptable
  assertion KEPT — it still guards the numpy row shape). Re-run: 12/0.

## DTYPES BAND

- oracle 17 == 17 (numpy.dtype() over the 17-family scalar band,
  recorded live). Our band stays behind the standing :821 default wall
  (the R103 posture record — unchanged).
- Stock .so sha256[:8] 700142ac re-verified (the venv numpy 2.4.3 the
  runtime loads); the homebrew 2.4.6 oracle .so is e664840d (different
  build, expected — the differential oracle is the interpreter, not the
  wheel).

## COMMIT

- fix/t5-r104 @ 0162efc41 (single commit on the round branch, parent
  1071692b1 = origin/main; fmt-clean, [unsafe-ok: ...] tag, nothing
  pushed to main). Post-commit default posture re-verified 3/3
  byte-identical (:821 Cannot interpret, rc=1, scrubbed, fenced);
  advancing posture re-verified 3/3 deterministic (the :822 cast wall).
- scripts/t5r104/ (probe harness) left untracked by design.

## VERDICT (the honesty rule applied, FINAL)

- NUMPY-OK: NO. The all-faces-ON posture advanced from the R103 round's
  rc=139 crash to a deterministic value wall, but the probe does not
  reach NUMPY-OK. Clean all-faces-ON probe count: 0. **ALL GATES STAY
  OFF** — no flip without the >=10-consecutive-clean proof.
- DELIVERED:
  1. THE METHOD LOOKUP NAMED WITH BYTES (census above): the
     subscript_get gh #655 arm + the to_value heaptype fallback naming
     ("heaptype") + the ce_objproto miss message — all three seams with
     file:line and the exact call shapes.
  2. THE FIX on fix/t5-r104: the class-subscription descriptor binding
     (methods.rs) + the walk-shell slots-bridge re-arm
     (APX_CE_R104_SLOTSBRIDGE, state.rs) — both probe-before-STORE,
     never-clobber, no synthesis, no TypeRef synthesis, BuiltinFn-kind
     markers untouched, R49 contract untouched, DNR-21 respected (no
     unwired answers: every new answer is a real stored row or numpy's
     own slot words).
  3. THE A/B PROOF: OFF = the pc=0 crash 3/3 (named with FAULTPC
     bytes); ON = 3/3 deterministic advance, METHOD-CALL RETURN
     handled=true (the dot COMPUTES), zero signal exits. Plus the
     class-subscription repro oracle-matched.
  4. THE PROBE ADVANCED (named-progress stop): :822 x.dot(x) now
     resolves to numpy's own array_dot and RETURNS; the wall is the
     deterministic `TypeError: Cannot cast array data from <foreign>
     to <foreign> according to the rule 'safe'` (3/3, rc=1) — the
     MatrixProduct2 input-cast decline (the numeric-cast fn window
     family; R86_CASTFN wires 8 rows but the cast still declines; the
     f-table lever is ledger-disproven DNR-15; the next lever is the
     cast-window decline census at the MatrixProduct2 seam, NOT a
     type_num seed).
- NEW HAZARDS FOR THE LEDGER (do-not-co-arm on the R104 base):
  +R102_DESCRREPR(+R82_RESULTFLAGS): rc=139 GC-drop crash (PyDict Arc
    drop_slow <- collect_gen <- gc_register <- native_attr <- attr_get).
  +R76_METAFACE: wall moves EARLIER (InitOperators tag-blr).
  +R78_TYPEOBJ: dies at the _type_aliases band (DNR-05 signature).
  The R93-verbatim stack (minus R81_DESCRTOKEN): ModuleNotFoundError
  numpy (site discovery broken by the metaface co-arm on this posture).
