# NEXT-CLASSX-SMALL — Class-X byte-divergence closure batch (issues #3/#5/#6/#8/#9)

Branch: fix-classx-small (base main @ f886fdb). Worktree: ~/.git/worktrees/leaf-classx-small.

## Re-verify RED vs main (premises age discipline)
Probes on a fresh release build of main @f886fdb (own CARGO_TARGET_DIR):
- #8 module delattr: `del module.missing` error text was
  `'module' object has no attribute 'x' (module 'json')` — CPython 3.14.7
  says `module 'json' has no attribute 'x'`. RED. The issue's literal claim
  ("no user-visible divergence found") had AGED: the module-miss wording
  gained a parenthesized suffix in a later wave.
- #6 bytearray.fromhex/repr: already byte-exact on main (A-4 item 1 landed
  an Opaque bytearray with repr override after the issue was filed).
  Verified MATCH, closed with probe evidence.
- #5 hashlib: `type(md5(b''))` = `<class 'object'>`, hexdigest/digest were
  marker-name hacks (`<class 'method'>`), update/copy absent (AttributeError),
  no live state. RED.
- #3 enum: `format(Col.RED)` rendered the default object repr (address-laden);
  FlagBoundary variants OK except EJECT/KEEP probes unpinned. RED (format).
- #9 str-subclass: `repr(include('comments'))` address form, eq False,
  len() TypeError, join missing. RED.

## Fixes (concern: object-model value semantics)
- #5: real hasher model — data rides `<data>`/`<alg>` attrs; digest/hexdigest/
  update/copy are live bound markers (`<hashlib.hasher.<op>>`) computing per
  call; blake2 keyed/parameterized state parked (`<blake_ds/key/salt/person>`);
  type(h) = `_hashlib.HASH` (bare `__name__` HASH, qualified repr);
  update() error texts byte-exact vs live CPython (str/buffer/arity).
  shake XOF marker shape preserved (alg_is_shake discriminator).
- #8: module attribute-miss wording at all three sites (interp Expr::Attribute,
  bytecode_interp x2, builtins_modules attr_lookup_value) = CPython text.
- #3: format() empty-spec routes Obj through full str() semantics (py_str_of),
  so int-mixin/IntEnum/StrEnum members format like CPython; EJECT boundary
  returns plain int (pinned).
- #9: str-subclass instances park `__ap_str__`; MRO-gated payload helpers
  (`classes::str_derived_payload`); repr/str/len/contains/method-surface
  (join/split/...)/eq/hash/dict-key paths answer from the payload;
  custom `__new__` + `super().__new__(cls, v)` parks the payload;
  values_eq handles Obj-first and Obj/Obj payload orders.

## RED-first corpus pins (generated from live CPython 3.14.7; corpus only grows)
- tests/corpus/values/V069-bytearray-fromhex-repr.py (#6 verify pin)
- tests/corpus/values/V070-module-delattr-error.py (#8)
- tests/corpus/values/V071-str-subclass-construction.py (#9)
- tests/corpus/stdlib/s049_hashlib_hashers.py (#5)
- tests/corpus/stdlib/s024_enum_subset.py extended with format/FlagBoundary
  edges (#3); expected regen from live CPython.
- int_wasm INT01/03/04/07/08 .meta provenance metas recorded (missing on
  main; golden-provenance gate was red there pre-existing).

## Differential tests (RED-first, live CPython assert_differential)
crates/ap-run/tests/fix_pass_differential.rs: classx5_hashlib_hasher_methods,
classx3_enum_format_str_edges, classx6_bytearray_fromhex_repr,
classx8_module_delattr_error_text, classx9_str_subclass_construction.

## Gates (first-hand, this worktree)
- fix_pass_differential: 12 passed / 0 failed / 1 ignored (all 5 new classx
  tests green).
- ap-obj: 72 passed / 0 failed (all suites).
- ap-run: all suites green EXCEPT tier_seam_differential (3 FAILED) —
  PRE-EXISTING host-load refusal: the memory-pressure preflight rejects on
  the BASE tree identically (external llama-server load, machine at
  critical pressure per its own gate). Not a regression from this leaf.
- ap-cli stdlib_modules_differential: 48/48 x2 runs.
- ast_getattr_fence: 2/2 green (needed the release ap-run-probe bin built —
  documented GOTCHA; debug fallback misses its 600s deadline under load).
- pytest tests/t05_values + tests/corpus_traceability: 871 passed / 0 failed
  / 9 skipped (includes new V069/V070/V071/s049 pins + provenance gate).
- rustfmt --edition 2021 clean; clippy -p ap-obj -p ap-run clean;
  zero `unsafe` on added lines.

## RED verification (pre-fix build from stashed base)
Pre-fix binary (crates stashed, fresh target): V070/V071/s024/s049 pins FAIL
byte-compare vs CPython; V069 passes (pre-verified #6).

## Not done (explicitly out of scope per assignment)
- #2 traceback frames, #4 error-message umbrella: left OPEN for the later
  leaf.
