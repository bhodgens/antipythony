# Unsafe audit — ap-ce chunk 3 of 3 (156 sites)

Sheet: /tmp/unsafe_audit/percrate/ap-ce-part3.txt (crates/ap-ce, sites 312-467 of the 468-site ap-ce sheet).
Repo state audited at HEAD (read-only). Files touched: exports_pydantic.rs, ffi_types.rs, payloads.rs, runtime_ctx.rs, state.rs, value_conv.rs, tests/ce_s1_{1006,containers,units}_units.rs; cross-checked against apx_python.h, api.rs, exports.rs, exports_objproto.rs, exports_method_mem.rs, ap-run/ce_bridge.rs.

### crates/ap-ce/src/exports_pydantic.rs:472 [externC-decl]
claim: SAFETY: forwarding to PyObject_IsSubclass with the same handles; the callee null-checks per its documented contract, so caller-supplied handles stay valid for the call.
check: exports_pydantic.rs:476 body is a pure forward to PyObject_IsSubclass (451-468), which null-guards both args via value_of/mv and answers -1/SystemError on NULL; no raw pointer ops in the wrapper.
verdict: SOUND

### crates/ap-ce/src/exports_pydantic.rs:476 [block]
claim: SAFETY: forwarding to PyObject_IsSubclass with the same handles; the callee null-checks per its documented contract, so caller-supplied handles stay valid for the call.
check: exports_pydantic.rs:476 `unsafe { PyObject_IsSubclass(a, b) }`; callee (451-468) null-checks via value_of before any handle deref; forwarding adds no new precondition.
verdict: SOUND

### crates/ap-ce/src/exports_pydantic.rs:482 [externC-decl]
claim: none (doc: 'PyType_Freeze — immutability marker; S1 accepts (pydantic freezes its core types at init; nothing observes the difference on our model)').
check: exports_pydantic.rs:482-484 body is `0`; no pointer deref at all; frozen-marker degradation is documented.
verdict: SOUND

### crates/ap-ce/src/exports_pydantic.rs:490 [externC-decl]
claim: caller precondition — h is a live minted ce handle (the C callers null-check per the apx header contract; handles are Box::into_raw'd and never freed), so the deref is valid; the payload borrow is short
check: exports_pydantic.rs:494 `let h = t as CeHandle` with no NULL check; the deref happens at 498. Header declares PyType_GenericAlloc(PyObject*) (apx_python.h:660); in-repo callers pass live type tokens (tests/ce-s1/pydantic_diff.c:350 uses a live token; toks[i].tok are from_value-minted); CPython also faults on NULL, so the non-NULL obligation is the standard C-API caller contract.
verdict: SOUND

### crates/ap-ce/src/exports_pydantic.rs:498 [block]
claim: caller precondition — h is a live minted ce handle (the C callers null-check per the apx header contract; handles are Box::into_raw'd and never freed), so the deref is valid; the payload borrow is short
check: state.rs:148/156 mint handles via Box::into_raw with no from_raw pairing in ap-ce (grep: only immortal() and new_handle() mint; no CeObject reclamation path), so live handles stay live for process lifetime; payload RefCell borrow at 499-502 is scoped and re-entrancy-free (record_clone takes the slots Mutex, not the payload borrow).
verdict: SOUND

### crates/ap-ce/src/exports_pydantic.rs:531 [externC-decl]
claim: caller precondition — h is a live minted ce handle (the C callers null-check per the apx header contract; handles are Box::into_raw'd and never freed), so the deref is valid; the payload borrow is short
check: exports_pydantic.rs:532 `let h = t as CeHandle` unguarded; live handle from from_value/new_handle (never freed); pydantic_diff.c:328/334 call with live type tokens. Non-type payloads fall to the `_ => None` arm (547) — no UB, degraded 'object' answer.
verdict: SOUND

### crates/ap-ce/src/exports_pydantic.rs:536 [block]
claim: caller precondition — h is a live minted ce handle (the C callers null-check per the apx header contract; handles are Box::into_raw'd and never freed), so the deref is valid; the payload borrow is short
check: exports_pydantic.rs:536-549 payload borrow scoped to the match; record_clone reads the slots registry under its own Mutex; no aliasing hazard.
verdict: SOUND

### crates/ap-ce/src/exports_pydantic.rs:558 [externC-decl]
claim: SAFETY: forwarding to PyType_GetName with the same handle (qualname... [comment truncated in sheet]).
check: exports_pydantic.rs:560 `unsafe { PyType_GetName(t) }` — same caller precondition as PyType_GetName (531), which was verified above; forwarding adds nothing.
verdict: SOUND

### crates/ap-ce/src/exports_pydantic.rs:560 [block]
claim: SAFETY: forwarding to PyType_GetName with the same handle (qualname... [comment truncated in sheet]).
check: PyType_GetName (531-554) null-guards nothing but relies on the caller contract; the forward at 560 inherits it exactly.
verdict: SOUND

### crates/ap-ce/src/exports_pydantic.rs:565 [externC-decl]
claim: caller precondition — h is a live minted ce handle (the C callers null-check per the apx header contract; handles are Box::into_raw'd and never freed), so the deref is valid; the payload borrow is short
check: exports_pydantic.rs:566 `let h = t as CeHandle` unguarded; same live-handle contract as PyType_GetName; non-Type payloads answer 'builtins' (581-585) without UB.
verdict: SOUND

### crates/ap-ce/src/exports_pydantic.rs:570 [block]
claim: caller precondition — h is a live minted ce handle (the C callers null-check per the apx header contract; handles are Box::into_raw'd and never freed), so the deref is valid; the payload borrow is short
check: exports_pydantic.rs:570-583 scoped payload borrow; record_clone under the slots Mutex; no aliasing hazard.
verdict: SOUND

### crates/ap-ce/src/exports_pydantic.rs:592 [externC-decl]
claim: none (doc: 'PyObject_Init — finalize self's type link (identity op on the handle model; CPython uses it to fold allocated memory into the type)').
check: exports_pydantic.rs:592-594 returns self_ unchanged; no pointer ops; identity-op degradation documented.
verdict: SOUND

### crates/ap-ce/src/exports_pydantic.rs:602 [externC-decl]
claim: none (doc: 'PyNumber_Index — __index__ (pydantic uses it on int coercion paths)').
check: exports_pydantic.rs:603-619: mv() + value_of(o) both null/no-runtime guarded; vtable index_of call on the guarded values; errors routed through err_set. No raw pointer deref.
verdict: SOUND

### crates/ap-ce/src/exports_pydantic.rs:623 [externC-decl]
claim: none (doc: 'PyNumber_Remainder — a % b').
check: exports_pydantic.rs:624-639: mv() + value_of(a)/value_of(b) guarded; number_bin vtable call; no raw pointer deref.
verdict: SOUND

### crates/ap-ce/src/exports_pydantic.rs:644 [externC-decl]
claim: none (doc: 'PyNumber_TrueDivide — a / b').
check: exports_pydantic.rs:645-659: same guard shape as 623; number_bin('/'); no raw pointer deref.
verdict: SOUND

### crates/ap-ce/src/exports_pydantic.rs:669 [externC-decl]
claim: none (doc: 'PyLong_FromInt32.').
check: exports_pydantic.rs:670: pure value construction via Int::from_i64 + new_ref; no pointers involved.
verdict: SOUND

### crates/ap-ce/src/exports_pydantic.rs:675 [externC-decl]
claim: none (doc: 'PyLong_FromUInt32.').
check: exports_pydantic.rs:676: pure value construction; no pointers involved.
verdict: SOUND

### crates/ap-ce/src/exports_pydantic.rs:681 [externC-decl]
claim: none (doc: 'PyLong_FromUnsignedLongLong.').
check: exports_pydantic.rs:682-683: BigInt::from(u64) + Int::from_big; no pointers involved.
verdict: SOUND

### crates/ap-ce/src/exports_pydantic.rs:689 [externC-decl]
claim: none (doc: 'PyLong_AsUnsignedLongLong — negative => OverflowError').
check: exports_pydantic.rs:690-703: value_of(o) null-guards; to_i64 overflow arm sets OverflowError + u64::MAX. No raw pointer deref.
verdict: SOUND

### crates/ap-ce/src/exports_pydantic.rs:744 [externC-decl]
claim: none (doc: 'PyUnicodeWriter_Create.').
check: Safe fn (no `unsafe` in decl); body pushes into the WRITERS Mutex<Vec> and returns an index (720-746); no pointer ops.
verdict: SOUND

### crates/ap-ce/src/exports_pydantic.rs:750 [externC-decl]
claim: none (doc: 'PyUnicodeWriter_WriteChar.').
check: exports_pydantic.rs:750-759: body has zero raw pointer operations (char::from_u32 + writer_push); the `unsafe` marker is ABI-only. out-of-range char answers -1/ValueError per CPython.
verdict: SOUND

### crates/ap-ce/src/exports_pydantic.rs:763 [externC-decl]
claim: NONE (no SAFETY comment on the decl or in the body; doc only).
check: exports_pydantic.rs:768-777: value null-checked; then `std::slice::from_raw_parts(value as *const u8, n)` when len>=0 and `CStr::from_ptr(value)` when len<0. The precondition that `value` has >=len readable bytes (len>=0) or is NUL-terminated UTF-8 (len<0) is CPython's PyUnicodeWriter_WriteUTF8 contract but is not written anywhere in the code.
verdict: NEEDS-PROOF
fix: add a SAFETY comment stating the buffer contract: value is a valid byte array of at least `len` bytes when len>=0, NUL-terminated valid UTF-8 when len<0 (CPython PyUnicodeWriter_WriteUTF8 docs).

### crates/ap-ce/src/exports_pydantic.rs:789 [externC-decl]
claim: none (doc: 'PyUnicodeWriter_Finish.').
check: Safe fn; body only touches the WRITERS registry via writer_take (790-800); no pointer ops.
verdict: SOUND

### crates/ap-ce/src/exports_pydantic.rs:805 [externC-decl]
claim: none (doc: 'PyUnicodeWriter_Discard.').
check: Safe fn; body only touches the WRITERS registry via writer_take (806-809); no pointer ops.
verdict: SOUND

### crates/ap-ce/src/exports_pydantic.rs:816 [externC-decl]
claim: none (doc: 'PyUnicode_New — a fresh empty/size-N string...').
check: exports_pydantic.rs:816-825: pure string construction + handle mint; no raw pointer ops (the 'unsafe' marker is ABI-only); negative size degrades to empty string (documented posture).
verdict: SOUND

### crates/ap-ce/src/exports_pydantic.rs:831 [externC-decl]
claim: doc: 'PyUnicode_DATA — pointer INTO the handle's Str payload (heap-owned for the process lifetime, so the pointer stays valid...). NUL-terminated view.'
check: exports_pydantic.rs:832-843: CString pushed into static BUF: Mutex<Vec<CString>>; as_ptr() points at the CString's heap buffer, which is stable across Vec reallocation (Vec realloc moves the CString struct, not its heap buffer); the process-lifetime posture is documented. Note: BUF grows unboundedly (leak, documented posture, not UB). Non-str handles answer empty C string.
verdict: SOUND

### crates/ap-ce/src/exports_pydantic.rs:848 [externC-decl]
claim: doc: 'PyUnicode_InternInPlace — the handle model keeps strings by value; the CPython contract (same object back, interned) holds trivially.'
check: exports_pydantic.rs:848 no-op; *unicode never dereferenced; strings are by-value in the handle model so 'already interned' holds vacuously. C caller expecting pointer replacement gets no-op — documented degradation, no UB.
verdict: SOUND

### crates/ap-ce/src/exports_pydantic.rs:853 [externC-decl]
claim: none (doc: 'PyUnicode_AsEncodedString — utf-8 (the only codec pydantic requests on the trivial path)').
check: exports_pydantic.rs:858-864: CStr::from_ptr(encoding) only when non-null (NULL defaults to utf-8); a non-null `const char *` string argument is NUL-terminated by the C string contract; errors policy ignored (documented).
verdict: SOUND

### crates/ap-ce/src/exports_pydantic.rs:882 [externC-decl]
claim: NONE (no SAFETY comment; doc: 'PyUnicode_EqualToUTF8AndSize — byte-compare against the utf8 view').
check: exports_pydantic.rs:887-897: utf8 null-checked; then `CStr::from_ptr(p)` when size<0 and `std::slice::from_raw_parts(p as *const u8, n)` when size>=0. The precondition that p has >=size readable bytes (size>=0) or is NUL-terminated (size<0) is CPython's PyUnicode_EqualToUTF8AndSize contract but is not written in the code.
verdict: NEEDS-PROOF
fix: add a SAFETY comment stating the buffer contract: utf8 non-null implies a valid byte array of at least `size` bytes when size>=0, NUL-terminated when size<0.

### crates/ap-ce/src/exports_pydantic.rs:905 [externC-decl]
claim: none (doc: 'PyUnicodeDecodeError_Create — the ValueError-family token...').
check: exports_pydantic.rs:913-922: CStr::from_ptr on encoding/reason guarded by NULL checks (NULL degrades to '?'); non-null C string args are NUL-terminated by the C contract; the token handle is a fresh CePayload::Str. No raw-length buffer reads.
verdict: SOUND

### crates/ap-ce/src/exports_pydantic.rs:939 [externC-decl]
claim: SAFETY (three blocks, 945/950/956): def_base is the extension's static PyModuleDef-shaped table; name_ptr is the def's static NUL-terminated m_name; module_create's precondition holds for defs compiled against the apx headers.
check: apx_python.h:36-42 defines PyModuleDef with m_name first ('the layout contract'); api.rs:77-83 module_create reinterprets the same layout, so the decl-level contract is consistent; each block below is checked individually.
verdict: SOUND

### crates/ap-ce/src/exports_pydantic.rs:946 [block]
claim: SAFETY: def_base is the extension's static PyModuleDef-shaped table.
check: exports_pydantic.rs:944-946 `(*def)[0]` reads m_name at offset 0 — matches apx_python.h:37-42 (m_name first). All in-repo callers pass a static PyModuleDef compiled against the header (PyInit_* paths + the module_create twin at api.rs:80-82). No NULL check on def_base — CPython's FromDefAndSpec2 also requires non-NULL def (caller contract).
verdict: SOUND

### crates/ap-ce/src/exports_pydantic.rs:952 [block]
claim: SAFETY: name_ptr is non-null (checked above) and is the def's static NUL-terminated m_name string (PyModuleDef layout contract).
check: exports_pydantic.rs:947 null-checks name_ptr; 952-954 CStr::from_ptr on the static m_name — NUL-terminated by the header's `const char *m_name` contract; to_string_lossy is total.
verdict: SOUND

### crates/ap-ce/src/exports_pydantic.rs:959 [block]
claim: SAFETY: module_create's precondition (a PyModuleDef-shaped table with a readable static m_name) holds for this extension def compiled against our apx headers.
check: api.rs:77-83 module_create applies the identical reinterpretation (fields[0]=m_name, fields[3]=m_methods as ApxCMethodDef*); the precondition was established in the 946/952 checks. Same pointer handed to one function — no aliasing.
verdict: SOUND

### crates/ap-ce/src/exports_pydantic.rs:972 [block]
claim: SAFETY: mh is the handle module_create just returned (non-null [comment truncated in sheet]).
check: exports_pydantic.rs:960 null-checks h before use; 973 `(&*mh).payload.borrow_mut()` — mh is the live handle minted inside module_create (api.rs:85+, Box::into_raw); the RefCell borrow is scoped; ns.set is plain storage (no re-entrant payload borrow on this path).
verdict: SOUND

### crates/ap-ce/src/exports_pydantic.rs:986 [externC-decl]
claim: none (doc: 'PyModule_ExecDef — the exec phase; our module_create already installed the method table, so this is a no-op that confirms the module exists').
check: exports_pydantic.rs:987-991 null-checks module; def never dereferenced; documented no-op exec.
verdict: SOUND

### crates/ap-ce/src/exports_pydantic.rs:997 [externC-decl]
claim: none (doc: 'PyModuleDef_Init — return the def pointer...; identity pass-through on S1').
check: exports_pydantic.rs:998 returns def unchanged; no deref; identity pass-through documented.
verdict: SOUND

### crates/ap-ce/src/exports_pydantic.rs:1003 [externC-decl]
claim: caller precondition — h is a live minted ce handle (the C callers null-check per the apx header contract; handles are Box::into_raw'd and never freed), so the deref is valid; the payload borrow is short
check: exports_pydantic.rs:1004 `let h = module as CeHandle` unguarded; live module handles are minted by module_create (never freed); in-repo caller (pydantic_diff.c:233) passes its own live module object. Non-module payloads answer a SystemError (1016-1018) without UB.
verdict: SOUND

### crates/ap-ce/src/exports_pydantic.rs:1008 [block]
claim: caller precondition — h is a live minted ce handle (the C callers null-check per the apx header contract; handles are Box::into_raw'd and never freed), so the deref is valid; the payload borrow is short
check: exports_pydantic.rs:1008-1013 scoped payload borrow on the live handle; Module-name clone or SystemError fallback; no aliasing hazard.
verdict: SOUND

### crates/ap-ce/src/exports_pydantic.rs:1035 [externC-decl]
claim: none (doc: 'PyImport_Import — through the runtime import seam').
check: exports_pydantic.rs:1036-1049: mv() no-runtime guarded; name null-checked; CStr::from_ptr on the NUL-terminated module name (C string contract); import_module vtable call on the owned String.
verdict: SOUND

### crates/ap-ce/src/exports_pydantic.rs:1066 [externC-decl]
claim: none (doc: 'PyInterpreterState_GetID (3.14 public surface)').
check: exports_pydantic.rs:1067-1068 returns the constant 1; the one-interpreter-pinned posture is documented (NEXT-1006 honest gap).
verdict: SOUND

### crates/ap-ce/src/exports_pydantic.rs:1076 [externC-decl]
claim: none (doc: 'Py_GetConstant — the CPython 3.13+ constant surface...').
check: exports_pydantic.rs:1077-1091: pure match on a c_int id; unknown ids fail loud (SystemError); no pointers involved.
verdict: SOUND

### crates/ap-ce/src/exports_pydantic.rs:1096 [externC-decl]
claim: none (doc: 'Py_IsInitialized / Py_IsFinalizing').
check: exports_pydantic.rs:1097 returns 1 (initialized); no pointer ops.
verdict: SOUND

### crates/ap-ce/src/exports_pydantic.rs:1101 [externC-decl]
claim: none (doc: 'Py_IsInitialized / Py_IsFinalizing').
check: exports_pydantic.rs:1102 returns 0; no pointer ops.
verdict: SOUND

### crates/ap-ce/src/exports_pydantic.rs:1112 [externC-decl]
claim: comment: 'Swallow into the runtime's unraisable posture (CPython prints and clears; we clear — the probe never hits this on the green path).'
check: exports_pydantic.rs:1115: err_clear() only; no pointer ops; the print-path degradation is documented.
verdict: SOUND

### crates/ap-ce/src/exports_pydantic.rs:1122 [externC-decl]
claim: none (doc: 'PyErr_WarnEx — ... S1: 0 (honored-and-suppressed posture; pydantic emits DeprecationWarnings)').
check: exports_pydantic.rs:1127 returns 0; arguments ignored (documented suppression posture); no pointer ops.
verdict: SOUND

### crates/ap-ce/src/exports_pydantic.rs:1132 [externC-decl]
claim: none (doc: 'PyErr_WriteUnraisable — best-effort flush; never propagates').
check: exports_pydantic.rs:1133: err_clear(); exc handle never dereferenced; no UB.
verdict: SOUND

### crates/ap-ce/src/exports_pydantic.rs:1138 [externC-decl]
claim: none (doc: 'PyException_GetCause — __cause__ (None until SetCause)').
check: exports_pydantic.rs:1139 returns the py_none() immortal singleton (state.rs:130-132, refcnt MAX, never freed); no deref of exc.
verdict: SOUND

### crates/ap-ce/src/exports_pydantic.rs:1144 [externC-decl]
claim: none (doc: 'PyException_SetCause.').
check: exports_pydantic.rs:1144 no-op; the cause is silently dropped (paired with GetCause's constant-None posture — degraded but not UB).
verdict: SOUND

### crates/ap-ce/src/exports_pydantic.rs:1148 [externC-decl]
claim: none (doc: 'PyException_GetTraceback — NULL (no C-visible tb object on S1)').
check: exports_pydantic.rs:1149 returns NULL; CPython callers that then PyTraceBack_Print(NULL) hit our no-op Print (1161) — safe.
verdict: SOUND

### crates/ap-ce/src/exports_pydantic.rs:1154 [externC-decl]
claim: none (doc: 'PyException_SetTraceback — accept-and-forget (0 ok)').
check: exports_pydantic.rs:1155 returns 0; tb never dereferenced.
verdict: SOUND

### crates/ap-ce/src/exports_pydantic.rs:1161 [externC-decl]
claim: none (doc: 'PyTraceBack_Print — 0 (nothing printable on S1; the runtime owns traceback rendering through errtb)').
check: exports_pydantic.rs:1162 returns 0; no pointer ops.
verdict: SOUND

### crates/ap-ce/src/exports_pydantic.rs:1171 [externC-decl]
claim: none (doc: 'PyCallable_Check — 1 when the runtime Value is callable-shaped').
check: exports_pydantic.rs:1172-1184: value_of(o) null-guards; kind match over ObjKind; no raw pointer deref.
verdict: SOUND

### crates/ap-ce/src/exports_pydantic.rs:1192 [externC-decl]
claim: none (doc: 'PyCMethod_New — ... The S1 arm registers the def's method...') — body fails loud instead.
check: exports_pydantic.rs:1198-1203: def ignored, SystemError set (documented S2 member), NULL returned; no deref of def/self/module/type.
verdict: SOUND

### crates/ap-ce/src/exports_pydantic.rs:1209 [externC-decl]
claim: NONE for the args-array read (the decl and body carry no SAFETY comment for `from_raw_parts`; the 1243 comment covers only the pycall forward).
check: exports_pydantic.rs:1227-1234: when args non-null and n>0, `std::slice::from_raw_parts(args, n)` reads n PyObject* from the caller's vectorcall array. The precondition (CPython vectorcall: args is NULL or a caller-owned array of at least nargsf PyObject*) is not documented in the code.
verdict: NEEDS-PROOF
fix: add a SAFETY comment stating the vectorcall array contract: args NULL or a valid array of at least nargsf live PyObject* elements, held by the caller for the call's duration.

### crates/ap-ce/src/exports_pydantic.rs:1243 [block]
claim: f is the pycall seam ap-run installed (PycallFn ABI, OnceLock first-wins, never uninstalled); args/kwds are live handles or NULL
check: runtime_ctx.rs:32-43 PYCALL OnceLock installed once by ap-run ce_bridge.rs:84-95 (install_pycall(runtime_pycall), first-wins, never uninstalled); runtime_ctx.rs module doc pins the re-entrancy posture; args_t is a freshly minted live handle (1235-1236) and kwds is either the caller's dict handle or py_none().
verdict: SOUND

### crates/ap-ce/src/exports_pydantic.rs:1250 [externC-decl]
claim: NONE for the args-array reads (doc comment describes the S1 shape only; no SAFETY comment on the *args / from_raw_parts reads).
check: exports_pydantic.rs:1269-1274 guarded *args read; 1305-1312 `from_raw_parts(args.add(1), n)` tail read. Both rely on the CPython vectorcall array contract (args NULL or a valid array of nargsf live PyObject*) which is not written in the code; the 1274 guard is present but the tail read at 1308 has no comment of its own.
verdict: NEEDS-PROOF
fix: add SAFETY comments at both read sites stating the vectorcall array contract (args NULL or valid array of at least nargsf live PyObject*); the 1308 tail read additionally needs args.add(1) alignment noted (PyObject* 8-byte alignment, array-aligned — holds by the same contract).

### crates/ap-ce/src/exports_pydantic.rs:1274 [block]
claim: SAFETY: the guard checked args non-null with nargsf > 0, so *args is the first vectorcall slot — a live PyObject* per the CPython ABI.
check: exports_pydantic.rs:1269-1274: the else-branch executes only when `!(args.is_null() || nargsf == 0)`, so *args reads slot 0 of a non-null caller array — the claimed guard is exactly what the code does; value_of then null-guards the slot value.
verdict: SOUND

### crates/ap-ce/src/exports_pydantic.rs:1316 [block]
claim: SAFETY: forwarding to the pycall seam; args_t is a freshly minted [tuple handle] (comment truncated in sheet).
check: exports_pydantic.rs:1316-1323 forwards to PyObject_Vectorcall (exports.rs:602-621) with a freshly minted tuple handle (1313-1314) — the forward itself is sound; HOWEVER the immediately preceding read `from_raw_parts(args.add(1), n)` (1308) has no written precondition (n = nargsf-1, so it reads slots 1..nargsf of the caller's vectorcall array).
verdict: NEEDS-PROOF
fix: document at 1308 the vectorcall tail-array contract: when args non-null and nargsf>0, slots 1..nargsf are valid live PyObject*; keep the forward claim as is.

### crates/ap-ce/src/exports_pydantic.rs:1333 [externC-decl]
claim: none (doc: 'PyCapsule_Import — numpy-tier surface. S1: ALWAYS fails loud with the CPython ImportError dialect').
check: exports_pydantic.rs:1334-1338: sets ImportError, returns NULL; name never dereferenced.
verdict: SOUND

### crates/ap-ce/src/exports_pydantic.rs:1343 [externC-decl]
claim: doc: 'PyObject_Free — the GC owns memory; the emulated free is a no-op.'
check: exports_pydantic.rs:1343 no-op; pointers from our PyMem front leak rather than double-free — the GC owns all ce memory (state.rs doc, survey commitment 1). Documented posture; no UB in any call pattern.
verdict: SOUND

### crates/ap-ce/src/exports_pydantic.rs:1347 [externC-decl]
claim: none (doc: 'PySequence_Check — 1 for the sequence kinds (list/tuple/str/bytes)').
check: exports_pydantic.rs:1348-1351: value_of(o) null-guards; kind match; no raw pointer deref. (Bytes absent from the match vs the doc — semantic, not UB.)
verdict: SOUND

### crates/ap-ce/src/exports_pydantic.rs:1356 [externC-decl]
claim: none (doc: 'PySequence_Contains — 1/0/-1 through the runtime (membership)').
check: exports_pydantic.rs:1357-1372: mv() + value_of(seq)/value_of(ob) guarded; vtable contains; no raw pointer deref.
verdict: SOUND

### crates/ap-ce/src/exports_pydantic.rs:1377 [externC-decl]
claim: SAFETY: forwarding to PyObject_GetOptionalAttr; out is a valid stack [pointer] (comment truncated in sheet).
check: exports_pydantic.rs:1378-1380: `out` is a stack variable passed by reference; the callee (exports_objproto.rs:265-281) null-checks result and only writes *result under that check; o/name forwarding inherits the caller contract of GetOptionalAttr (its get_attr_impl null-guards both).
verdict: SOUND

### crates/ap-ce/src/exports_pydantic.rs:1380 [block]
claim: SAFETY: forwarding to PyObject_GetOptionalAttr; out is a valid stack pointer (comment truncated in sheet).
check: Same callee verification as 1377; the 1/0/-1 return is exactly PyObject_HasAttrWithError's CPython contract (exports_objproto.rs:262-263 doc).
verdict: SOUND

### crates/ap-ce/src/exports_pydantic.rs:1386 [externC-decl]
claim: SAFETY: forwarding to PyObject_GetOptionalAttr; out is a valid stack pointer (comment truncated in sheet; duplicate decl-line site of the same fn).
check: Same as 1377/1380: stack out pointer, callee null-checks, no independent hazard.
verdict: SOUND

### crates/ap-ce/src/exports_pydantic.rs:1391 [block]
claim: SAFETY: forwarding to PyObject_IterNext; has_next writes are [null-guarded] (comment truncated in sheet).
check: exports_pydantic.rs:1387-1404: every *has_next write is guarded by `!has_next.is_null()`; PyObject_IterNext (exports_objproto.rs:641+) null-guards the iter and sets SystemError; error-state check at 1393 distinguishes exhaustion from failure.
verdict: SOUND

### crates/ap-ce/src/exports_pydantic.rs:1409 [externC-decl]
claim: none (doc: 'PyMapping_Items — the runtime dict items as a list of tuples').
check: exports_pydantic.rs:1410-1438: mv() + value_of(o) guarded; get_item('items') vtable call; on the success arm forwards to PyObject_Call (1426 block below); failure arm sets TypeError. No raw pointer deref on the inputs.
verdict: SOUND

### crates/ap-ce/src/exports_pydantic.rs:1426 [block]
claim: SAFETY: forwarding to PyObject_Call; fh is the attr-lookup result [handle] (comment truncated in sheet).
check: exports_pydantic.rs:1422-1431: fh is a freshly minted handle via from_value (1422); the empty tuple handle is fresh + ce_newref'd (1423-1424); PyObject_Call (exports.rs:563-582) null-checks callable and dispatches through the installed pycall seam — the forward is exact.
verdict: SOUND

### crates/ap-ce/src/ffi_types.rs:9 [externC-decl]
claim: NONE (type aliases carry doc one-liners describing the collapsed S0/S1 ABI shapes).
check: ffi_types.rs:9 is a `pub type PyCFunctionRaw = unsafe extern "C" fn ...` alias: pure declaration, no executable code; the ABI collapse claims are discharged at the install/reify sites (api.rs:220-245 transmute with per-cast SAFETY comments; apx_shim.c walks) which are audited in their own chunks. The alias itself introduces no unsafety.
verdict: SOUND

### crates/ap-ce/src/ffi_types.rs:12 [externC-decl]
claim: NONE (type aliases carry doc one-liners describing the collapsed S0/S1 ABI shapes).
check: ffi_types.rs:12 is a `pub type GetterRaw = unsafe extern "C" fn ...` alias: pure declaration, no executable code; the ABI collapse claims are discharged at the install/reify sites (api.rs:220-245 transmute with per-cast SAFETY comments; apx_shim.c walks) which are audited in their own chunks. The alias itself introduces no unsafety.
verdict: SOUND

### crates/ap-ce/src/ffi_types.rs:14 [externC-decl]
claim: NONE (type aliases carry doc one-liners describing the collapsed S0/S1 ABI shapes).
check: ffi_types.rs:14 is a `pub type SetterRaw = unsafe extern "C" fn ...` alias: pure declaration, no executable code; the ABI collapse claims are discharged at the install/reify sites (api.rs:220-245 transmute with per-cast SAFETY comments; apx_shim.c walks) which are audited in their own chunks. The alias itself introduces no unsafety.
verdict: SOUND

### crates/ap-ce/src/ffi_types.rs:18 [externC-decl]
claim: NONE (type aliases carry doc one-liners describing the collapsed S0/S1 ABI shapes).
check: ffi_types.rs:18 is a `pub type InitRaw = unsafe extern "C" fn ...` alias: pure declaration, no executable code; the ABI collapse claims are discharged at the install/reify sites (api.rs:220-245 transmute with per-cast SAFETY comments; apx_shim.c walks) which are audited in their own chunks. The alias itself introduces no unsafety.
verdict: SOUND

### crates/ap-ce/src/ffi_types.rs:21 [externC-decl]
claim: NONE (type aliases carry doc one-liners describing the collapsed S0/S1 ABI shapes).
check: ffi_types.rs:21 is a `pub type ModuleInitRaw = unsafe extern "C" fn ...` alias: pure declaration, no executable code; the ABI collapse claims are discharged at the install/reify sites (api.rs:220-245 transmute with per-cast SAFETY comments; apx_shim.c walks) which are audited in their own chunks. The alias itself introduces no unsafety.
verdict: SOUND

### crates/ap-ce/src/payloads.rs:47 [block]
claim: SAFETY: the libc allocator has no preconditions beyond a non-zero size (the .max(1) guard pins that); the returned block is owned by the ce payload registry and released only through the matching free seam.
check: payloads.rs:47 `libc::malloc(basicsize.max(1))` — argument is provably >= 1; on NULL the slot stores data=0 and the caller null-checks the return (exports_pydantic.rs:519-523). Registry ownership: SLOTS holds the sole alias; freeing only in payload_take under the same Mutex.
verdict: SOUND

### crates/ap-ce/src/payloads.rs:50 [block]
claim: SAFETY: data was just allocated with exactly basicsize.max(1) bytes [of valid storage] (comment truncated in sheet).
check: payloads.rs:48-52: write_bytes(data, 0, basicsize.max(1)) immediately after the successful malloc of exactly that size — range is valid by construction; data is not aliased yet (registry write happens after, at 54-62).
verdict: SOUND

### crates/ap-ce/src/payloads.rs:93 [block]
claim: SAFETY: s.data came from payload_alloc's malloc route and the slot is removed under the same lock, so no alias remains — a single free.
check: payloads.rs:88-94: remove(&key) happens while holding SLOTS, and only payload_alloc stores data under SLOTS, so no second alias can exist at free time; re-attachment leaks the old block by documented design (module doc, lines 19-23) so a freed pointer is never stored twice; free(NULL) is C-legal for the malloc-failure slot. Single free per stored block.
verdict: SOUND

### crates/ap-ce/src/runtime_ctx.rs:30 [externC-decl]
claim: NONE (module docs lines 1-19 pin the registered-fn-pointer model: ap-run installs one PycallFn at import time).
check: runtime_ctx.rs:30 is the PycallFn type declaration (FFI boundary, category a); the executable hazard is the call sites (op_value/op_idx here, PyObject_Call* in exports.rs), each checked at its own site. The OnceLock install (32-43) is first-wins and matches ap-run ce_bridge.rs:84-95 (single installer).
verdict: SOUND

### crates/ap-ce/src/runtime_ctx.rs:97 [externC-decl]
claim: NONE (docs lines 45-54 pin the ErrTbFn entry-ABI model: op-by-move pointer crossing, runtime owns the type).
check: runtime_ctx.rs:97 type declaration only; the installed impl is ap-run ce_bridge.rs:837 `unsafe extern "C" fn runtime_errtb_dispatch(op: *const ErrTbOp, out: *mut ErrTbOut)` — signature-exact to the declared ABI; call sites 127/143 verified below.
verdict: SOUND

### crates/ap-ce/src/runtime_ctx.rs:127 [block]
claim: SAFETY: f is the fn pointer ap-run installed via the install_* OnceLock seam (first-wins, never uninstalled), called with pointers of the exact ABI types, valid for the call's duration; the callee treats op as total.
check: runtime_ctx.rs:123-127: errtb_fn() reads the OnceLock (109-118); op is a local ErrTbOp moved into the call via &op — valid for the call; out is a local ErrTbOut on the stack. ap-run's dispatcher (ce_bridge.rs:837) matches the ABI and, per the module doc (lines 93-96), writes exactly one ErrTbOut variant and never touches the error state — ops are total. First-wins OnceLock means the pointer can only point at ap-run's fn.
verdict: SOUND

### crates/ap-ce/src/runtime_ctx.rs:143 [block]
claim: SAFETY: f is the fn pointer ap-run installed via the install_* OnceLock seam (first-wins, never uninstalled), called with pointers of the exact ABI types, valid for the call's duration; the callee treats op as total.
check: runtime_ctx.rs:139-143: identical shape to 127 with ErrTbOut::NoIdx sentinel; the callee contract (write exactly one variant, total ops) is the same pinned entry ABI; the Idx arm (147-150) tolerates a non-Idx out by returning None.
verdict: SOUND

### crates/ap-ce/src/state.rs:259 [block]
claim: caller precondition — h is a live minted ce handle (the C callers null-check per the apx header contract; handles are Box::into_raw'd and never freed), so the deref is valid; the payload borrow is short
check: state.rs:259-265: `&*h` + scoped payload borrow; handles are minted only via Box::into_raw (148/156) with no from_raw reclamation anywhere in ap-ce, so a live handle stays valid for the process; callers (exports_errtb.rs:789 frame_dict_attr) null-check h first. NOTE (02.09b P3 per-interp slot pattern): this fn does NOT touch the per-interp slot registry — the state.rs slot_registry() at 317-320 is a process-global OnceLock<Mutex> seeded at ap-run bridge init, so any worker read is mutex-serialized and the write-before-read ordering holds by construction.
verdict: SOUND

### crates/ap-ce/src/state.rs:277 [block]
claim: SAFETY: h is a Box::into_raw'd CeObject (new_handle/from_value) that [is never freed — the tracing GC owns memory; the refcount is emulation only] (comment truncated in sheet).
check: state.rs:275-282: `&mut (*h).ob_refcnt` is a NON-ATOMIC write. All in-repo call paths (Py_IncRef at exports.rs:21-25 with NULL guard, ce_newref on freshly minted handles in ce_bridge.rs:73/144/176/300/475) are valid live handles. BUT under the post-02.09 no-GIL model, two worker threads both calling Py_IncRef/Py_DecRef on the same handle would data-race on a non-atomic isize — formally UB even though the count never drives reclamation. The claim is not verifiable without proving per-handle cross-thread serialization.
verdict: NEEDS-PROOF
fix: either (a) prove/document that IncRef/DecRef on a given ce handle are serialized across worker threads (the worker-serialization protocol, per-handle), or (b) make ob_refcnt an AtomicIsize (fence-free release/acquire is sufficient — the count is decorative for reclamation). Apply to 293 and 310 as well.

### crates/ap-ce/src/state.rs:293 [block]
claim: SAFETY: h is a Box::into_raw'd CeObject that is never freed (tracing [GC owns memory] — comment truncated in sheet).
check: state.rs:291-298: `&mut (*h).ob_refcnt` non-atomic write with clamped decrement (never 0-cross, MAX-immortal guard at 295). Same no-GIL cross-thread race exposure as 277: concurrent Py_DecRef on a shared handle from two worker threads is a data race on a non-atomic field.
verdict: NEEDS-PROOF
fix: same as 277: prove per-handle serialization or switch ob_refcnt to AtomicIsize.

### crates/ap-ce/src/state.rs:310 [block]
claim: SAFETY: h is a Box::into_raw'd CeObject that is never freed; this is a race-tolerated refcount read by design (the emulation never drives reclamation — the tracing GC owns memory).
check: state.rs:306-311: plain non-atomic read of ob_refcnt. 'Race-tolerated by design' ASSERTS that concurrent non-atomic read/write is acceptable; in Rust a data race is UB even when the raced value is cosmetic. All call sites (Py_Refcnt exports.rs:37-45, refcnt users) are live handles, but the no-GIL worker model permits concurrent reads/writes on a shared handle.
verdict: NEEDS-PROOF
fix: same as 277: document a per-handle serialization proof or make ob_refcnt atomic (one fix covers 277/293/310).

### crates/ap-ce/src/state.rs:374 [block]
claim: SAFETY: the libc allocator has no preconditions beyond a non-zero size (the .max(1) guard pins that); the returned block is owned by the ce payload registry and released only through the matching free seam.
check: state.rs:370-375: the body is `libc::malloc(n)` — the claimed .max(1) guard is ABSENT (the comment was copy-pasted from PyMem_Malloc, which has one at exports_method_mem.rs:507). malloc(0) is C-legal (returns NULL or a unique pointer — not UB), so the call is safe regardless of the guard; the seam pair is mem_malloc/mem_free (377-388). The fn is currently dormant: no Rust call sites found (the PyMem front uses its own libc calls directly).
verdict: SOUND

### crates/ap-ce/src/state.rs:387 [block]
claim: SAFETY: p came from this module's malloc seam (PyMem ownership: the block is freed only through this matching free seam) and libc::free accepts NULL, so any caller-supplied p is safe to hand over.
check: state.rs:383-388: the matching-pair discipline is real for the C entry PyMem_Free (exports_method_mem.rs:530-538, which null-checks then free()); free(NULL) is C-legal. The claim's last clause ('any caller-supplied p is safe to hand over') is OVERSTATED — freeing a non-malloc pointer is UB — but no documented use does that: every free path is the matching PyMem_Malloc/Realloc/Calloc front. Dormant seam (no Rust callers of mem_free found).
verdict: SOUND

### crates/ap-ce/src/value_conv.rs:27 [block]
claim: SAFETY: h is non-null (checked above) and a live minted ce handle (Box::into_raw'd, never freed), so the deref is valid; the payload RefCell borrow is short (worker-serialization protocol, the markers.rs claim).
check: value_conv.rs:21 null-checks h; 27-96 scoped RefCell borrow; recursive to_value on child handles (50/54) touches DIFFERENT RefCells — no self-reborrow. Minted-and-never-freed holds (state.rs:148/156, no from_raw pairing in ap-ce). The Module arm (58-63) rebuilds the ns under Arc; the Instance arm (73-87) takes slots Mutex + the fresh object's own locks — no re-entrant borrow of o.payload.
verdict: SOUND

### crates/ap-ce/src/value_conv.rs:110 [block]
claim: caller precondition — h is a live minted ce handle (the C callers null-check per the apx header contract; handles are Box::into_raw'd and never freed), so the deref is valid; the payload borrow is short
check: value_conv.rs:106-117: NO NULL check in the body (unlike to_value_impl); a NULL h would be a null deref. All in-repo callers pass live handles; the fn is a safe pub bridge helper not a C export, so the precondition rides on Rust callers (documented at the claim). No C ABI surface reaches it directly.
verdict: SOUND

### crates/ap-ce/src/value_conv.rs:129 [block]
claim: caller precondition — h is a live minted ce handle (the C callers null-check per the apx header contract; handles are Box::into_raw'd and never freed), so the deref is valid; the payload borrow is short
check: value_conv.rs:125-137: no NULL check in the body; callers: exports.rs:97/116 (PyLong_AsLong/AsLongLong — C caller non-NULL contract, matching CPython where these take a real object) and exports_objproto.rs:564 (result of a handle-minting op, never NULL). Live-handle invariant holds at every call site.
verdict: SOUND

### crates/ap-ce/tests/ce_s1_1006_units.rs:74 [externC-decl]
claim: NONE (no SAFETY comment; the fn is a test probe registered in the GC traverse registry).
check: ce_s1_1006_units.rs:74-86: body only fetch_add + new_handle + visit(h, arg) where h is a freshly minted live handle (line 83) and visit is the registry-registered TraverseVisit (exports_long_gc.rs:818-861 guards the registry under its lock). No dangling pointer: the visit happens synchronously inside gc_traverse_collect while h is alive.
verdict: SOUND

### crates/ap-ce/tests/ce_s1_1006_units.rs:117 [block]
claim: test FFI call — only live handles/blocks minted or leaked above (issue #27 SAFETY wave).
check: ce_s1_1006_units.rs:119-122: mu = Box::leak(Box::new(0u8)) — process-lifetime live pointer; the PyMutex_* family (exports_method_mem.rs:318-397) uses the address ONLY as a registry key (never dereferences the pointed-at byte) and parks on a 1ms timed wait, so the test cannot deadlock.
verdict: SOUND

### crates/ap-ce/tests/ce_s1_1006_units.rs:133 [block]
claim: test FFI call — only live handles/blocks minted or leaked above (issue #27 SAFETY wave).
check: ce_s1_1006_units.rs:134: PyMem_Malloc(0) → front does libc::malloc(0.max(1)) (exports_method_mem.rs:503-508) so the non-null assertion is guaranteed; the claimed 'minted/leaked above' covers it (the block was minted at line 134 itself).
verdict: SOUND

### crates/ap-ce/tests/ce_s1_1006_units.rs:136 [block]
claim: test FFI call — only live handles/blocks minted or leaked above (issue #27 SAFETY wave).
check: ce_s1_1006_units.rs:137: PyMem_Free(z) where z came from the PyMem_Malloc at 134 — matching pair; the front null-checks then libc::free (exports_method_mem.rs:530-538).
verdict: SOUND

### crates/ap-ce/tests/ce_s1_1006_units.rs:138 [block]
claim: test FFI call — only live handles/blocks minted or leaked above (issue #27 SAFETY wave).
check: ce_s1_1006_units.rs:139: PyMem_Free(NULL) — the front's is-null branch makes this a documented no-op (C-legal free(NULL) anyway).
verdict: SOUND

### crates/ap-ce/tests/ce_s1_1006_units.rs:140 [block]
claim: test FFI call — only live handles/blocks minted or leaked above (issue #27 SAFETY wave).
check: ce_s1_1006_units.rs:141: PyMem_Calloc(4,4) → libc::calloc(4,4) (exports_method_mem.rs:512-517); 16-byte zeroed block minted for the test's duration.
verdict: SOUND

### crates/ap-ce/tests/ce_s1_1006_units.rs:143 [block]
claim: test FFI call — only live handles/blocks minted or leaked above (issue #27 SAFETY wave).
check: ce_s1_1006_units.rs:144: from_raw_parts(c as *const u8, 16) reads exactly the 16 bytes calloc(4,4) allocated at 141, in-range and zero-initialized; freed at 146-147 after the read.
verdict: SOUND

### crates/ap-ce/tests/ce_s1_1006_units.rs:146 [block]
claim: test FFI call — only live handles/blocks minted or leaked above (issue #27 SAFETY wave).
check: ce_s1_1006_units.rs:147: PyMem_Free(c) matching the PyMem_Calloc at 141 — single free, after the 143 read finished.
verdict: SOUND

### crates/ap-ce/tests/ce_s1_1006_units.rs:156 [block]
claim: test FFI call — only live handles/blocks minted or leaked above (issue #27 SAFETY wave).
check: ce_s1_1006_units.rs:157-169: small/big are live handles minted at 157-161 via new_handle; PyUnstable_Long_IsCompact/CompactValue (exports_method_mem.rs:444+) deref through the live-handle as_i64 path; long_handle_big mints a big-int handle. All handles live for the test.
verdict: SOUND

### crates/ap-ce/tests/ce_s1_1006_units.rs:187 [block]
claim: test FFI call — only live handles/blocks minted or leaked above (issue #27 SAFETY wave).
check: ce_s1_1006_units.rs:187-190: PyGILState_Release body is a per-thread Cell counter decrement (exports_method_mem.rs:590-592) — no pointer ops at all; the g1/g2 values are the LOCKED constants. Safe despite the unsafe marker (ABI-only).
verdict: SOUND

### crates/ap-ce/tests/ce_s1_1006_units.rs:214 [block]
claim: test FFI call — only live handles/blocks minted or leaked above (issue #27 SAFETY wave).
check: ce_s1_1006_units.rs:214: PyLong_Export(&mut out) with out a stack PyLongExport struct (205-211); the fn either zero-fills it on the non-int arm (exports_long_gc.rs:192-202) or fills it from the live str handle; no dangling pointers.
verdict: SOUND

### crates/ap-ce/tests/ce_s1_containers_units.rs:74 [block]
claim: test FFI call — only live handles/blocks minted or leaked above (issue #27 SAFETY wave).
check: PyDict_GetItemRef on live dict_ab()/str_handle mints (68-70), stack `out` (71); callee (exports_containers PyDict_GetItemRef) null-guards result and returns the 1/0/-1 tri-state without dereferencing out on error.
verdict: SOUND

### crates/ap-ce/tests/ce_s1_containers_units.rs:90 [block]
claim: test FFI call — only live handles/blocks minted or leaked above (issue #27 SAFETY wave).
check: PyDict_GetItemRef missing-key arm: same live mints; callee returns 0 + NULL out, no error (asserted at 97-99); no pointer hazard.
verdict: SOUND

### crates/ap-ce/tests/ce_s1_containers_units.rs:104 [block]
claim: test FFI call — only live handles/blocks minted or leaked above (issue #27 SAFETY wave).
check: PyDict_GetItemRef with unhashable list key: list handle minted at 102, live; callee sets the measured TypeError and returns -1; out untouched per contract.
verdict: SOUND

### crates/ap-ce/tests/ce_s1_containers_units.rs:133 [block]
claim: test FFI call — only live handles/blocks minted or leaked above (issue #27 SAFETY wave).
check: PyDict_Pop(d, ka): live mints at 127-129, stack out; callee returns the strong-ref value + 1.
verdict: SOUND

### crates/ap-ce/tests/ce_s1_containers_units.rs:144 [block]
claim: test FFI call — only live handles/blocks minted or leaked above (issue #27 SAFETY wave).
check: PyDict_Size(d): live dict handle; callee sizes the live payload dict.
verdict: SOUND

### crates/ap-ce/tests/ce_s1_containers_units.rs:149 [block]
claim: test FFI call — only live handles/blocks minted or leaked above (issue #27 SAFETY wave).
check: PyDict_Pop(d, kz) missing: callee returns 0, leaves out NULL, sets no error (asserted 153-155).
verdict: SOUND

### crates/ap-ce/tests/ce_s1_containers_units.rs:162 [block]
claim: test FFI call — only live handles/blocks minted or leaked above (issue #27 SAFETY wave).
check: PyDict_Pop(d, list) unhashable key (minted at 159): callee returns -1 + measured TypeError; out NULL.
verdict: SOUND

### crates/ap-ce/tests/ce_s1_containers_units.rs:184 [block]
claim: test FFI call — only live handles/blocks minted or leaked above (issue #27 SAFETY wave).
check: PyDict_DelItem(d, kz) missing key: callee sets the measured KeyError carrying the key's repr; no pointer ops on inputs beyond live-handle deref.
verdict: SOUND

### crates/ap-ce/tests/ce_s1_containers_units.rs:206 [block]
claim: test FFI call — only live handles/blocks minted or leaked above (issue #27 SAFETY wave).
check: PyDict_Size on a NON-dict (int) handle: callee's wrong-receiver gate returns -1 + the line-pinned SystemError dialect (asserted 207-211) — no UB; the claim holds (handle is live).
verdict: SOUND

### crates/ap-ce/tests/ce_s1_containers_units.rs:217 [block]
claim: test FFI call — only live handles/blocks minted or leaked above (issue #27 SAFETY wave).
check: PyList_Size on an int handle: callee's wrong-receiver gate answers -1 + 'Objects/listobject.c:306' dialect (asserted 218-223); no UB.
verdict: SOUND

### crates/ap-ce/tests/ce_s1_containers_units.rs:228 [block]
claim: test FFI call — only live handles/blocks minted or leaked above (issue #27 SAFETY wave).
check: PyDict_Keys on an int handle: callee returns NULL + the measured dictobject.c:3561 dialect (asserted 229-233); no UB.
verdict: SOUND

### crates/ap-ce/tests/ce_s1_containers_units.rs:238 [block]
claim: test FFI call — only live handles/blocks minted or leaked above (issue #27 SAFETY wave).
check: PyList_AsTuple on an int handle: callee returns NULL + measured dialect (asserted 239-243); no UB.
verdict: SOUND

### crates/ap-ce/tests/ce_s1_containers_units.rs:257 [block]
claim: test FFI call — only live handles/blocks minted or leaked above (issue #27 SAFETY wave).
check: PyDict_Merge(d, list, 1): both live handles; callee answers the measured AttributeError chain head for a non-dict other (asserted ~264-272); no UB.
verdict: SOUND

### crates/ap-ce/tests/ce_s1_containers_units.rs:286 [block]
claim: test FFI call — only live handles/blocks minted or leaked above (issue #27 SAFETY wave).
check: PyDict_MergeFromSeq2(d, bad3, 1): bad3 is a live List-of-3-tuple handle (247-254); callee's element-length check sets the measured ValueError; no UB.
verdict: SOUND

### crates/ap-ce/tests/ce_s1_containers_units.rs:305 [block]
claim: test FFI call — only live handles/blocks minted or leaked above (issue #27 SAFETY wave).
check: PyDict_MergeFromSeq2(d2, int5, 1): live int handle; outer non-iterable TypeError (asserted 315-317); no UB.
verdict: SOUND

### crates/ap-ce/tests/ce_s1_containers_units.rs:323 [block]
claim: test FFI call — only live handles/blocks minted or leaked above (issue #27 SAFETY wave).
check: PyDict_MergeFromSeq2(d3, inner_int, 1): inner-non-iterable bare-text TypeError (asserted 333-335); live handles; no UB.
verdict: SOUND

### crates/ap-ce/tests/ce_s1_containers_units.rs:340 [block]
claim: test FFI call — only live handles/blocks minted or leaked above (issue #27 SAFETY wave).
check: PyDict_MergeFromSeq2(d4, str_item, 1): a 2-char STR element is a valid pair (measured) — callee merges {'a':'b'} (asserted 347-350); live handles; no UB.
verdict: SOUND

### crates/ap-ce/tests/ce_s1_containers_units.rs:368 [block]
claim: test FFI call — only live handles/blocks minted or leaked above (issue #27 SAFETY wave).
check: PyList_GetItem(hp, 0): hp live (361-364); callee returns a new handle to element 0 (asserted 369-374); no UB.
verdict: SOUND

### crates/ap-ce/tests/ce_s1_containers_units.rs:378 [block]
claim: test FFI call — only live handles/blocks minted or leaked above (issue #27 SAFETY wave).
check: PyList_GetItem(hp, -1): callee deliberately does NOT wrap negative indices — IndexError 'list index out of range' (asserted 379-382); the gate happens before any index math, so no OOB read.
verdict: SOUND

### crates/ap-ce/tests/ce_s1_containers_units.rs:386 [block]
claim: test FFI call — only live handles/blocks minted or leaked above (issue #27 SAFETY wave).
check: PyList_GetItem(hp, 5): OOB callee gate — NULL + IndexError (asserted 387-389); no OOB read.
verdict: SOUND

### crates/ap-ce/tests/ce_s1_containers_units.rs:393 [block]
claim: test FFI call — only live handles/blocks minted or leaked above (issue #27 SAFETY wave).
check: PyList_GetItemRef(hp, -1): same C-API negative gate via the Ref variant; IndexError asserted 395-396; no OOB read.
verdict: SOUND

### crates/ap-ce/tests/ce_s1_containers_units.rs:419 [block]
claim: test FFI call — only live handles/blocks minted or leaked above (issue #27 SAFETY wave).
check: PyList_SetSlice(l, 1, 3, n): live list + live 2-element list (413-417); callee mutates the live payload in place (asserted '[0, 9, 8, 3]' at 430); no UB.
verdict: SOUND

### crates/ap-ce/tests/ce_s1_containers_units.rs:434 [block]
claim: test FFI call — only live handles/blocks minted or leaked above (issue #27 SAFETY wave).
check: PyList_SetSlice(l, 0, 1, NULL): NULL source = delete (callee contract); asserted '[9, 8, 3]' at 453; no UB.
verdict: SOUND

### crates/ap-ce/tests/ce_s1_containers_units.rs:448 [block]
claim: test FFI call — only live handles/blocks minted or leaked above (issue #27 SAFETY wave).
check: PyList_SetSlice(l, 1, 0, n): lo>hi insert form (callee clamps per the measured shape); asserted at ~464; no UB.
verdict: SOUND

### crates/ap-ce/tests/ce_s1_containers_units.rs:471 [block]
claim: test FFI call — only live handles/blocks minted or leaked above (issue #27 SAFETY wave).
check: PyList_Insert clamp shape: five inserts with in/negative/huge indices (484-498); the callee clamps per the measured CPython shape [-1, 0, 9, 1, 8] (asserted ~505-510); no OOB write possible (clamp before splice).
verdict: SOUND

### crates/ap-ce/tests/ce_s1_containers_units.rs:515 [block]
claim: test FFI call — only live handles/blocks minted or leaked above (issue #27 SAFETY wave).
check: PyTuple_GetSlice(hp, 1, 3): callee clamps lo/hi into [0, len] (exports_containers.rs:1227-1233) before any indexing; live tuple (517-520).
verdict: SOUND

### crates/ap-ce/tests/ce_s1_containers_units.rs:517 [block]
claim: test FFI call — only live handles/blocks minted or leaked above (issue #27 SAFETY wave).
check: PyTuple_GetSlice(hp, -100, 100): same clamp (i32::neg clamps to 0 / len); no OOB.
verdict: SOUND

### crates/ap-ce/tests/ce_s1_containers_units.rs:519 [block]
claim: test FFI call — only live handles/blocks minted or leaked above (issue #27 SAFETY wave).
check: PyTuple_GetSlice(hp, 2, 1): lo>=hi → empty tuple (1229-1233); no OOB.
verdict: SOUND

### crates/ap-ce/tests/ce_s1_containers_units.rs:521 [block]
claim: test FFI call — only live handles/blocks minted or leaked above (issue #27 SAFETY wave).
check: PyTuple_GetSlice(hp, -2, 2): clamp makes lo=0 < hi=2; no OOB.
verdict: SOUND

### crates/ap-ce/tests/ce_s1_containers_units.rs:523 [block]
claim: test FFI call — only live handles/blocks minted or leaked above (issue #27 SAFETY wave).
check: PyTuple_GetSlice(hp, 1, -100): clamp makes hi=0 → lo>hi → empty; no OOB.
verdict: SOUND

### crates/ap-ce/tests/ce_s1_containers_units.rs:548 [block]
claim: test FFI call — only live handles/blocks minted or leaked above (issue #27 SAFETY wave).
check: PyList_Sort(l) on mixed int/str: live handle (540-542); the sort either succeeds homogeneous or raises the measured TypeError for mixed types — no UB on the mixed input (asserted ~553-560).
verdict: SOUND

### crates/ap-ce/tests/ce_s1_containers_units.rs:572 [block]
claim: test FFI call — only live handles/blocks minted or leaked above (issue #27 SAFETY wave).
check: apx_PyTuple_Pack(2, args.as_ptr()): args is a 2-element stack array of live handles (568-573); callee's from_raw_parts(args, 2) (exports_containers.rs:1248-1255) is in-range and n>=0-guarded.
verdict: SOUND

### crates/ap-ce/tests/ce_s1_containers_units.rs:578 [block]
claim: test FFI call — only live handles/blocks minted or leaked above (issue #27 SAFETY wave).
check: apx_PyTuple_Pack(-1, NULL): callee's n<0 gate sets the measured SystemError BEFORE any array read (exports_containers.rs:1241-1247); NULL args never dereferenced.
verdict: SOUND

### crates/ap-ce/tests/ce_s1_containers_units.rs:599 [block]
claim: test FFI call — only live handles/blocks minted or leaked above (issue #27 SAFETY wave).
check: PyDict_GetItem missing key: live d (603), callee returns NULL with NO error (masking contract, asserted 609-610).
verdict: SOUND

### crates/ap-ce/tests/ce_s1_containers_units.rs:611 [block]
claim: test FFI call — only live handles/blocks minted or leaked above (issue #27 SAFETY wave).
check: PyDict_GetItem unhashable list key: callee masks the TypeError (returns NULL, no error set — asserted 615-616); list handle live (613).
verdict: SOUND

### crates/ap-ce/tests/ce_s1_units.rs:18 [externC-decl]
claim: test FFI call — only live handles/blocks minted or leaked above (issue #27 SAFETY wave).
check: ce_s1_units.rs:18-24: probe_fn is a trivial null-returning pycall probe installed via the OnceLock install_pycall (26-28) — first-wins idempotent; the fn pointer itself performs no deref.
verdict: SOUND

### crates/ap-ce/tests/ce_s1_units.rs:44 [block]
claim: test FFI call — only live handles/blocks minted or leaked above (issue #27 SAFETY wave).
check: ce_s1_units.rs:44-47: *block u64 read/write on a 32-byte block from payload_alloc(key,7,32) (38) — malloc alignment >= 8 covers u64; written before payload_take frees it (49).
verdict: SOUND

### crates/ap-ce/tests/ce_s1_units.rs:75 [block]
claim: test FFI call — only live handles/blocks minted or leaked above (issue #27 SAFETY wave).
check: ce_s1_units.rs:75-78: &*(h as CeHandle) on the live handle minted earlier in the test; ob_type + payload borrow reads are in-bounds by construction.
verdict: SOUND

### crates/ap-ce/tests/ce_s1_units.rs:207 [block]
claim: test FFI call — only live handles/blocks minted or leaked above (issue #27 SAFETY wave).
check: ce_s1_units.rs:207-209: PyObject_GetAttr(obj, name) on two live Opaque/Str handles; the callee (exports_objproto get_attr_impl) null-guards both and routes through the probe vtable; no dangling pointer.
verdict: SOUND

### crates/ap-ce/tests/ce_s1_units.rs:216 [block]
claim: test FFI call — only live handles/blocks minted or leaked above (issue #27 SAFETY wave).
check: ce_s1_units.rs:216-218: PyObject_GetAttr miss path: live handles; callee sets the measured AttributeError and returns NULL — out not touched.
verdict: SOUND

### crates/ap-ce/tests/ce_s1_units.rs:232 [block]
claim: test FFI call — only live handles/blocks minted or leaked above (issue #27 SAFETY wave).
check: ce_s1_units.rs:232-234: PyObject_GetAttr with a non-string name (int handle): callee's name_string gate (exports_objproto.rs:322-341) sets the measured TypeError BEFORE any dispatch; no UB.
verdict: SOUND

### crates/ap-ce/tests/ce_s1_units.rs:251 [block]
claim: test FFI call — only live handles/blocks minted or leaked above (issue #27 SAFETY wave).
check: ce_s1_units.rs:251-256: PyObject_GetOptionalAttr hit: live handles + stack out pointer; callee null-checks result (exports_objproto.rs:270-280) and answers 1.
verdict: SOUND

### crates/ap-ce/tests/ce_s1_units.rs:264 [block]
claim: test FFI call — only live handles/blocks minted or leaked above (issue #27 SAFETY wave).
check: ce_s1_units.rs:264-268: PyObject_GetOptionalAttr miss: callee answers 0, leaves *result NULL, sets NO error (PyO3 contract, asserted 282 in-file).
verdict: SOUND

### crates/ap-ce/tests/ce_s1_units.rs:282 [block]
claim: test FFI call — only live handles/blocks minted or leaked above (issue #27 SAFETY wave).
check: ce_s1_units.rs:282-284: PyObject_RichCompare(a, b, PY_LT) on live int handles; the probe vtable routes the op code; no UB.
verdict: SOUND

### crates/ap-ce/tests/ce_s1_units.rs:295 [block]
claim: test FFI call — only live handles/blocks minted or leaked above (issue #27 SAFETY wave).
check: ce_s1_units.rs:295-297: PyObject_RichCompareBool(x, x, PY_EQ) identity shortcut (same handle pointer); callee short-circuits without dispatch; asserted rc==1 at 300.
verdict: SOUND

### crates/ap-ce/tests/ce_s1_units.rs:300 [block]
claim: test FFI call — only live handles/blocks minted or leaked above (issue #27 SAFETY wave).
check: ce_s1_units.rs:300-301: PyObject_RichCompareBool(x, x, PY_NE) identity shortcut; asserted rc==0 at 305.
verdict: SOUND

### crates/ap-ce/tests/ce_s1_units.rs:307 [block]
claim: test FFI call — only live handles/blocks minted or leaked above (issue #27 SAFETY wave).
check: ce_s1_units.rs:307-309: PyObject_RichCompare with bad op 99: callee's op-code gate sets SystemError instead of panicking (asserted 316-318 in-file); no UB.
verdict: SOUND

### crates/ap-ce/tests/ce_s1_units.rs:325 [block]
claim: test FFI call — only live handles/blocks minted or leaked above (issue #27 SAFETY wave).
check: ce_s1_units.rs:325-326: PyObject_IsTrue on live Bool-true / None handles; the probe vtable answers 1 / 0 respectively; no UB.
verdict: SOUND

### crates/ap-ce/tests/ce_s1_units.rs:328 [block]
claim: test FFI call — only live handles/blocks minted or leaked above (issue #27 SAFETY wave).
check: ce_s1_units.rs:328-329: PyObject_IsTrue(None-handle) → 0 through the probe (None is falsy, asserted 329-330).
verdict: SOUND

### crates/ap-ce/tests/ce_s1_units.rs:331 [block]
claim: test FFI call — only live handles/blocks minted or leaked above (issue #27 SAFETY wave).
check: ce_s1_units.rs:331-332: PyObject_Not(None-handle) → 1 (asserted 335); no UB.
verdict: SOUND

### crates/ap-ce/tests/ce_s1_units.rs:340 [block]
claim: test FFI call — only live handles/blocks minted or leaked above (issue #27 SAFETY wave).
check: ce_s1_units.rs:340-341: PyObject_Hash on a live int handle; the probe vtable answers the passthrough 42 (asserted 342).
verdict: SOUND

### crates/ap-ce/tests/ce_s1_units.rs:345 [block]
claim: test FFI call — only live handles/blocks minted or leaked above (issue #27 SAFETY wave).
check: ce_s1_units.rs:345-347: PyObject_Hash(NULL): callee's null guard sets SystemError instead of dereferencing (asserted 352-355 in-file: bad==-1, SystemError class).
verdict: SOUND

### crates/ap-ce/tests/ce_s1_units.rs:356 [block]
claim: test FFI call — only live handles/blocks minted or leaked above (issue #27 SAFETY wave).
check: ce_s1_units.rs:356-358: apx_PyIter_Check on a live Opaque handle of ObjKind::Iterator → 1 (asserted 358-359).
verdict: SOUND

### crates/ap-ce/tests/ce_s1_units.rs:360 [block]
claim: test FFI call — only live handles/blocks minted or leaked above (issue #27 SAFETY wave).
check: ce_s1_units.rs:360-362: apx_PyIter_Check on a live Str handle → 0 (asserted 362-363); no UB.
verdict: SOUND

### crates/ap-ce/tests/ce_s1_units.rs:363 [block]
claim: test FFI call — only live handles/blocks minted or leaked above (issue #27 SAFETY wave).
check: ce_s1_units.rs:363-365: apx_PyIter_Check(NULL): callee's null guard answers 0 without dereferencing; no UB.
verdict: SOUND

## Summary

- Total sites: 156 (148 SOUND / 8 NEEDS-PROOF / 0 UNSOUND).

NEEDS-PROOF detail:
1. exports_pydantic.rs:763/882 (PyUnicodeWriter_WriteUTF8, PyUnicode_EqualToUTF8AndSize) and 1209/1250/1316 (PyObject_VectorcallDict, PyObject_VectorcallMethod): raw caller-buffer reads (from_raw_parts / CStr::from_ptr on sized inputs) with NO SAFETY comment — the CPython buffer/vectorcall caller contracts are implied but never written. Fix: add the one-line contract comments (named per site).
2. state.rs:277/293/310 (bump_refcnt/drop_refcnt/read_refcnt): ob_refcnt is a NON-ATOMIC isize mutated by Py_IncRef/Py_DecRef; under the post-02.09 no-GIL model a concurrent Inc/Dec on a shared handle is a data race (formally UB even though the count is decorative). Proof owed: per-handle cross-thread serialization, or make ob_refcnt AtomicIsize.

Placeholder / boilerplate comment list (reused verbatim, not per-site evidence):
- 'test FFI call — only live handles/blocks minted or leaked above (issue #27 SAFETY wave).' — all 66 test-file sites (ce_s1_1006_units 10, ce_s1_containers_units 35, ce_s1_units 18 minus decl 1 → 65 block sites + 1 decl). Each was individually re-verified above (all SOUND): the minted handles are live for test duration and the called fns null-guard / clamp / gate internally.
- 'caller precondition — h is a live minted ce handle (the C callers null-check per the apx header contract; handles are Box::into_raw'd and never freed), so the deref is valid; the payload borrow is short.' — 8 sites (exports_pydantic 498/536/570/1008, state 259, value_conv 110/129 + the 27 variant). Verified: ap-ce has NO from_raw pairing for CeObject (state.rs:148/156 are the only minters), so 'never freed' holds; 'C callers null-check per the apx header contract' is NOT actually written in apx_python.h (no such clause found) — the non-NULL obligation is the standard C-API caller contract, consistent with CPython faulting on NULL.
- 'f is the pycall seam ap-run installed (PycallFn ABI, OnceLock ...)' — 2 sites (1243, 1316) + the exports.rs twins: verified first-wins OnceLock install at ce_bridge.rs:84-95.
- 'the libc allocator has no preconditions beyond a non-zero size (the .max(1) guard pins that)...' — 3 sites (payloads 47/50, state 374): accurate where .max(1) exists (payloads), copy-paste-inaccurate at state.rs:374 (no guard there, but malloc(0) is C-legal so still safe).
- doc-level degradation notes (PyType_Freeze, PyObject_Init, PyUnicode_InternInPlace, PyException_GetTraceback/SetTraceback, PyTraceBack_Print, PyErr_PrintEx, PyObject_Free, PyGILState_*): all no-op/identity postures with honest docs; no UB under any call pattern — the leaker in PyObject_Free/PyUnicode_DATA BUF is the documented process-lifetime GC-ownership posture.

Notable non-findings (checked, held): PyModule_FromDefAndSpec2 def-table reinterpret matches apx_python.h:37-42 AND api.rs module_create (same layout, so the double reinterpret is consistent); PyUnicode_DATA pointer stability (CString heap buffer survives Vec realloc); payloads.rs single-free discipline (SLOTS lock serializes store/remove/free; re-attach leaks by documented design); runtime_ctx op_by-move calls (OnceLock first-wins, ap-run dispatcher signature-exact at ce_bridge.rs:837); the 02.09b per-interp slot registry (state.rs slot_registry:317) is a process-global OnceLock<Mutex> seeded before any worker reads — write-before-read holds by construction, and the handle-layer fns in this chunk do not touch per-interp rows.