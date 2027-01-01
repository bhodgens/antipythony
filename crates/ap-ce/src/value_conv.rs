//! Handle -> Value reconstruction. The forward direction (Value -> handle)
//! lives in state::from_value; this module owns the reverse, including the
//! Instance arm that rebuilds a real UserInstance against the registered
//! heap type (so isinstance/attr protocol see the real class).

use crate::state::{CeKind, CePayload};
use ap_obj::dict::PyDict;
use ap_obj::int::{Gc, Int};
use ap_obj::value::{PyList, PyString, Tuple, Value};

/// Handle -> Value (borrowing: payloads clone out, Arcs bump).
/// Returns None for a NULL handle (caller decides what that means; C
/// convention is "error already set" or an explicit API contract).
pub fn to_value(h: crate::state::CeHandle) -> Option<Value> {
    to_value_impl(h)
}

/// The deref lives in a private helper: `clippy::not_unsafe_ptr_arg_deref`
/// (deny-by-default) rejects raw-pointer derefs in `pub` safe fn bodies (issue #27).
///
/// G11 (2026-11-28): every one of these helpers starts with
/// [`is_plausible_handle`]. A C caller can hand any bit pattern in; CPython
/// dereferences it and dies, we answer None (the "no value" answer each
/// caller already turns into a Python exception). See the divergence list in
/// tests/ce-s1/ce03-conversion-probes.md.
fn to_value_impl(h: crate::state::CeHandle) -> Option<Value> {
    // gh #600 R95 — CROSSING CENSUS (face-gated): every to_value entry
    // prints one line naming the handle + mint origin so the dot-result
    // None answer names its arm by elimination.
    if std::env::var_os("APX_CE_R95_TRACE").is_some() {
        let minted = crate::state::is_minted(h);
        let cached = minted
            && crate::state::block_class_values()
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .contains_key(&(h as usize));
        eprintln!(
            "[r95] TV h={:#x} minted={} cached={} origin={:?}",
            h as usize,
            minted,
            cached,
            if minted {
                crate::state::mint_origin_of(h as usize)
            } else {
                None
            }
        );
    }
    // gh #600 R106 — THE SCALAR-RESULT CROSSING (the registered face).
    // The PyArray_Scalar raw-path block (registered at the tpmethod-call
    // return seam, origin "r106_scalar_result", family = numpy's own
    // receiver descr words): answer the REAL payload numpy's scalar_value
    // copied into block+0x10 — the exact numeric value CPython's
    // PyArray_Return hands back. MUST run before the unminted-synthesis
    // arms (the block head is zeroed; the R81 guard would answer the
    // synthetic str).
    if crate::state::mint_origin_of(h as usize) == Some("r106_scalar_result") {
        if let Some(v) = crate::state::r106_scalar_payload_value(h as usize) {
            if std::env::var_os("APX_CE_R106_TRACE").is_some() {
                eprintln!("[r106] SCALAR-RESULT h={:#x} -> value", h as usize);
            }
            return Some(v);
        }
        // A registered block whose payload declined the decode: keep the
        // guard's synthetic (never a guessed answer).
    }
    if !is_plausible_handle(h) {
        return None;
    }
    // t5-scalar: the CPython-layout PyLong BLOCK (the identity-packing
    // scalar-construction mint — ob_refcnt/ob_type/lv_tag/digit at the
    // CPython offsets; the Int payload CeObject co-allocated at +0x20).
    // MUST run before the unminted-synthesis arms below: the block start
    // is deliberately NOT minted (its +0x10 is the lv_tag word, never a
    // PayloadSlot — borrowing it as a RefCell produces garbage Values).
    // Restore the Int from the mapped payload CeObject instead.
    if crate::exports_pyfunc::is_pylong_block(h) {
        if let Some(ce) = crate::exports_pyfunc::pylong_block_payload(h) {
            return to_value(ce);
        }
        return Some(Value::Int(ap_obj::int::Int::from_i64(0)));
    }
    // gh #600 R111 - the pyfloat layout BLOCK face (the pack-band fix's
    // to_value route): the block start's +0x10 is the ob_fval word, never a
    // PayloadSlot. Restore the Float from the mapped payload CeObject.
    if crate::exports_pyfunc::is_pyfloat_block(h) {
        if let Some(ce) = crate::exports_pyfunc::pyfloat_block_payload(h) {
            return to_value(ce);
        }
        return Some(Value::Float(0.0));
    }
    // t5-scalar R10: the DICT BLOCK face (the PyDict_New mint — numpy's
    // `_global_pytype_to_type_dict` `__common` cache). The block START is
    // a PyDictObject head (ma_used/ma_keys words), never a PayloadSlot;
    // restore the Dict from the mapped payload CeObject instead.
    if crate::exports_pyfunc::is_pydict_block(h) {
        if let Some(ce) = crate::exports_pyfunc::pydict_block_payload(h) {
            return to_value(ce);
        }
        return Some(Value::Dict(ap_obj::dict::PyDict::new()));
    }
    // T5 reprdef leaf: the membership gate. Foreign PyObject pointers (real
    // libtorch objects arriving through pybind's repr/str walk) are NOT
    // CeObjects; borrowing their words produced the garbage-payload SIGBUS
    // family. Answer a repr-plausible token for them instead of borrowing.
    // t5-detach (gh #188): EXCEPT when the foreign image IS a TYPE —
    // torch's PyInit adds THPVariableClass (torch._C.TensorBase) through
    // PyModule_AddObject and the ns must hold a type-object Value, not a
    // repr str (the str ns entry made the torch/_tensor.py:799 class body's
    // `_C.TensorBase.detach` read raise AttributeError 'str' object has no
    // attribute 'detach'). Face: the same identity-stable class Value the
    // foreign-type arm below mints (ob_type = our PyType_Type cell OR the
    // apx_foreign_cpython_type TYPE-shaped probe fires: a static type with
    // a plausible tp_name, including the metaclass'd TensorBase posture
    // whose ob_type is another foreign static image).
    if !crate::state::is_minted(h) && crate::exports_pyfunc::apx_foreign_type_probe(h) {
        if let Some(v) = crate::state::block_class_values()
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .get(&(h as usize))
            .cloned()
        {
            return Some(v);
        }
        let name =
            crate::exports_pyfunc::foreign_type_name(h).unwrap_or_else(|| "<???>".to_string());
        // gh #600 R138 — THE IMPORT-BAND GARBAGE-CHAR MINT FIX (the R138
        // census, bytes first-hand: the failing block h=0x10b940f48 carries
        // w0=0x50000c0000000 (the numpy static descr), ob_type=0xa58520c00
        // whose tp_name IS "numpy.dtypes.Int8DType" and ob_type IS in the
        // dtypemeta registry — i.e. this block is a DESCR INSTANCE of a
        // registered DType class (the typeinfo dict value), NOT a type
        // object. Its +0x18 word is the descr FIELD BYTES themselves
        // (kind/type/byteorder + NUL: 0x1007c6269 = 'i','b','|',0x01,0x07),
        // never a tp_name pointer. When apx_foreign_type_probe passes on
        // such a block (the fake-pointer word happens to land on mapped
        // image bytes forming a printable NUL-terminated cstr —
        // 'C'/'B'/'Y'/'$' observed, one lucky descr per run, non-stationary
        // ~1%), the old code minted a UserClass with that GARBAGE short
        // name and numpy's _type_aliases.py:41 `v.type` fetch died with
        // "type object 'C' has no attribute 'type'" — the import band. The
        // R135 REGNAME fix covered the LATER is_foreign_type_object arm
        // (registry-first there), never THIS arm: the descr-instance
        // discriminator (is_descr_instance_block) runs BELOW this mint and
        // was unreachable for exactly the lucky-probe blocks.
        // THE FIX (R49 contract: the answer must be a REAL registered
        // identity, never synthesis): when the block's ob_type IS a
        // registered dtypemeta class block, answer the R43 descr-instance
        // identity token HERE — the same Value the R43 arm below serves,
        // whose interp attr face answers `.type` from the block's own
        // +0x10 typeobj (the scalar class, CPython-exact). Gate
        // APX_CE_R138_DESCRFIX: absent => ON, =0 => the pre-R138 mint.
        if crate::chain_gates::r124_gate_on("APX_CE_R138_DESCRFIX")
            && crate::state::is_descr_instance_block(h as usize)
        {
            let v = ap_obj::Value::Obj(ap_obj::PyObject::new(
                ap_obj::ObjKind::Opaque,
                format!(
                    "{}{:#x}",
                    crate::state::DESCR_INSTANCE_TOKEN_PREFIX,
                    h as usize
                ),
            ));
            crate::state::block_class_values()
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .insert(h as usize, v.clone());
            if std::env::var_os("APX_CE_R138_TRACE").is_some() {
                eprintln!(
                    "[r138] DESCRFIX h={:#x} garbage-name={name:?} -> descr-instance token",
                    h as usize
                );
            }
            return Some(v);
        }
        // gh #600 R138 — THE IMPORT-BAND GARBAGE-CHAR CENSUS (census-only,
        // gated APX_CE_R138_CEN default-OFF; answers UNCHANGED). A
        // single-char (or <???>) tp_name mint here is the known garbage-char
        // class — name the block's words at mint time so the failing
        // _type_aliases.py:41 run carries its own evidence.
        if std::env::var_os("APX_CE_R138_CEN").is_some() && (name.len() <= 2 || name == "<???>") {
            let ob_type_w = unsafe { std::ptr::read_unaligned((h as usize + 0x8) as *const u64) };
            let tp_name_w = unsafe { std::ptr::read_unaligned((h as usize + 0x18) as *const u64) };
            let words: Vec<String> = (0..8)
                .map(|i| unsafe {
                    format!(
                        "{:#x}",
                        std::ptr::read_unaligned((h as usize + i * 8) as *const u64)
                    )
                })
                .collect();
            let ob_in_reg = crate::state::dtypemeta_class_blocks()
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .values()
                .any(|&b| b == ob_type_w as usize);
            let ob_tp = if ob_type_w > 0x1000 {
                crate::exports_pyfunc::foreign_type_name(ob_type_w as crate::state::CeHandle)
            } else {
                None
            };
            eprintln!(
                "[r138] GARBAGE-MINT h={:#x} name={name:?} ob_type={ob_type_w:#x} ob_tp_name={ob_tp:?} ob_in_dtypemeta_reg={ob_in_reg} tp_name_w={tp_name_w:#x} words={words:?}",
                h as usize,
            );
        }
        // t5-scalar round 2 (live-lldb grounded 2026-12-06): the numpy
        // DType CLASSES (numpy.dtypes.Int64DType etc.) reach this face as
        // UNMINTED foreign blocks directly — their tp_name IS the class
        // name. Register (class name -> block) HERE (not only on the
        // scalar-named wrap posture below): numpy's default_descr path
        // later CALLS the round-tripped Type token by this name, and the
        // answering face needs the (name -> singleton descr) map.
        if name.ends_with("DType") || name.ends_with("DTypeMeta") {
            crate::state::note_dtypemeta_class(&name, h as usize);
            crate::state::set_last_dtypemeta_block(h as usize);
        }
        // t5-scalar: a numpy DTypeMeta block round-trips to a UserClass
        // Value whose from_value mints a Type TOKEN (block identity does
        // not survive). numpy's default_descr path CALLS that token — the
        // answer must be the block's singleton descr (the real, wired
        // descr CPython's tp_new returns). Record (class name -> block)
        // here; ap-run's runtime_pycall reads the block's singleton.
        // The dtypemeta's tp_name is the SCALAR type's name (numpy.wrap
        // posture: "numpy.int64"); the round-tripped token carries the
        // class name ("numpy.dtypes.Int64DType"). Register the DType-
        // suffixed variant of the scalar name so the token lookup matches.
        crate::state::set_last_dtypemeta_block(h as usize);
        if name.ends_with("DType") || name.ends_with("DTypeMeta") {
            crate::state::note_dtypemeta_class(&name, h as usize);
        } else if name.starts_with("numpy.") && !name.ends_with("type") {
            let scalar = name.rsplit('.').next().unwrap_or(&name);
            // The wrap's class names are CamelCase: int64 -> Int64DType.
            let mut cc = scalar.to_string();
            if let Some(first) = cc.chars().next() {
                let up = first.to_uppercase().to_string();
                cc = format!("{}{}", up, cc[1..].to_string());
            }
            crate::state::note_dtypemeta_class(&format!("numpy.dtypes.{}DType", cc), h as usize);
            crate::state::note_dtypemeta_class(&format!("numpy.{}DType", cc), h as usize);
            crate::state::note_dtypemeta_class(&format!("numpy.{}", cc), h as usize);
        }
        if std::env::var_os("APX_CE_R47_TRACE").is_some() {
            eprintln!(
                "[r47] foreign-type class-token mint block={:#x} name={}",
                h as usize, name
            );
        }
        let v = Value::Obj(ap_obj::PyObject::new(ap_obj::ObjKind::UserClass, name));
        crate::state::block_class_values()
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .insert(h as usize, v.clone());
        return Some(v);
    }
    if !crate::state::is_minted(h) {
        // t5-scalar R18: the numpy walk shells (state::numpy_walk_shells)
        // carry an identity-cached token (block_class_values) — answer it
        // BEFORE the synthetic-token arm. Ground truth: AddCastingImpl's
        // __common dedupe (PyDict_Contains) needs the SAME Value every
        // call; a per-call synthetic never hits and numpy raises
        // "A cast was already added" (the R17-B successor stop).
        // SECOND FACE (the descr-key face): numpy's dedupe KEY is
        // dtypes[0] — a descr-band STATIC whose ob_type was redirected
        // to the walk_meta shell (+0x8 face). That descr is unminted and
        // not in the cache — the synthetic arm answers a fresh
        // '<foreign object at X>' Str per call, so the dedupe misses on
        // the SECOND registration of the same cast pair. Cache ONE
        // identity-stable token per descr address (keyed by ob_type ==
        // walk_meta so only shell-typed descrs take this face).
        if let Some(v) = crate::state::block_class_values()
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .get(&(h as usize))
            .cloned()
        {
            return Some(v);
        }
        {
            let shell = crate::state::numpy_walk_shells().0 as usize;
            if shell > 0x10000 {
                // SAFETY: h passed is_plausible_handle — +0x8 is a mapped word.
                let ob_type =
                    unsafe { std::ptr::read_unaligned((h as usize + 0x8) as *const usize) };
                if ob_type == shell {
                    let v = Some(ap_obj::Value::Obj(ap_obj::PyObject::new(
                        ap_obj::ObjKind::Opaque,
                        format!("numpy.walk_descr_{:#x}", h as usize),
                    )));
                    crate::state::block_class_values()
                        .lock()
                        .unwrap_or_else(|p| p.into_inner())
                        .insert(h as usize, v.clone().unwrap());
                    return v;
                }
            }
        }
        // T5-R71 (the ndarray method-surface face, the x.dot(x) wall):
        // the PyArray_Type block is a numpy STATIC type whose
        // tp_methods table (@+0xe8) carries the ndarray method rows
        // (dot/shape/reshape/...). The R42 walk registered rows from
        // OTHER PyTypeObject blocks before this crossing; if the
        // ndarray block itself has no registered rows yet (a DIFFERENT
        // block class), walk + park its tp_methods into the R42
        // registry keyed on THE RETURN'S ob_type block (instances of
        // the same type share the type's method surface). Gate: the
        // R71 face env (default-OFF posture preserved). Every row
        // read is probe-before-deref (the return's ob_type passed
        // apx_foreign_type_probe; table reads are bounded NULL-name
        // walks, the CPython ABI sentinel); BuiltinFn-kind markers
        // only (the R46 Descriptor-kind SIGBUS lesson).
        if std::env::var_os("APX_CE_R71_ARRMETHODS").is_some() {
            let ob_type =
                unsafe { std::ptr::read_unaligned((h as usize + 0x8) as *const u64) } as usize;
            if ob_type >= 0x1000
                && !crate::state::is_minted(ob_type as crate::state::CeHandle)
                && crate::exports_pyfunc::apx_foreign_type_probe(ob_type as crate::state::CeHandle)
            {
                let already = crate::api::foreign_tp_method_row_count_for_block(ob_type);
                if already == 0 {
                    let tpm = unsafe { std::ptr::read_unaligned((ob_type + 0xe8) as *const u64) }
                        as usize;
                    if tpm >= 0x1000 {
                        // SAFETY: ob_type is probed-mapped foreign image
                        // memory; the walk is bounded + NULL-name sentinel.
                        unsafe {
                            crate::exports_t5r4::register_foreign_tp_methods_pub(ob_type, tpm)
                        };
                        if std::env::var_os("APX_CE_R71_TRACE").is_some() {
                            eprintln!(
                                "[r71] ARRMETHODS walk type={:#x} tpm={:#x} empty_ret={:#x}",
                                ob_type, tpm, h as usize
                            );
                        }
                    }
                }
            }
        }
        // t5-scalar R43 — THE DESCR-INSTANCE IDENTITY TOKEN (the _dtype.py
        // `__str__` wall): an exec-band descr singleton (unminted block
        // whose ob_type IS a recorded dtypemeta class block — the trace:
        // BoolDType..ULongLongDType cluster) previously synthesized a FRESH
        // '<foreign object at X>' Str PER CALL; numpy's `__str__` then read
        // `.fields`/`.type` on a str. Cache ONE identity-stable token per
        // descr address (the walk_descr face, one keyspace over);
        // from_value's R43 arm answers the ORIGINAL block for the token.
        if crate::state::is_descr_instance_block(h as usize) {
            let v = ap_obj::Value::Obj(ap_obj::PyObject::new(
                ap_obj::ObjKind::Opaque,
                format!(
                    "{}{:#x}",
                    crate::state::DESCR_INSTANCE_TOKEN_PREFIX,
                    h as usize
                ),
            ));
            crate::state::block_class_values()
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .insert(h as usize, v.clone());
            if std::env::var_os("APX_CE_TRACE").is_some() {
                eprintln!("[r43] to_value descr-instance h={:#x} -> token", h as usize);
            }
            return Some(v);
        }
        // gh #600 R81 — THE UNMINTED-PAYLOAD-BORROW GUARD (the to_value_impl
        // handle-word 0x4 wall at the array_empty converter crossing, ROOT
        // CAUSE NAMED THIS ROUND). GROUND TRUTH (FAULTPC + dladdr(pc) +
        // lr-into-source, 3/3 deterministic under the FULL all-faces-ON
        // posture): numpy's _try_convert_from_dtype_attr calls
        // PyObject_GetOptionalAttr(descr, "dtype") on a descr numpy MINTED
        // ITSELF mid-exec — a HEAP block with ob_type=0 AND typeobj=0 (the
        // R78 half-initialized-mint posture, live census: h=0x77475d200
        // minted=false w0=0x10dca5038 ob_type=0x0). The fetch crosses into
        // get_attr_impl -> value_of(o) -> THIS fn on that handle. Every
        // classifier arm declines (not minted, ob_type=0 so not a foreign
        // type, ob_type=0 so not a descr-instance, not a descr-instance
        // token, word0 not the band tag) — and the handle then falls ALL THE
        // WAY to the CeObject payload copy-out, which reads the FOREIGN
        // block's +0x10 word as a PayloadSlot and clones it as a CePayload.
        // The garbage payload's String/Vec fat pointer (0x4 — an align-4
        // dangling word) is then READ as memcpy src by the clone machinery:
        // faulting pc = libsystem_platform+0x351c (the byte-copy tail), lr =
        // to_value_impl+0x1350 (the memcpy return site), far=0x4, 3/3. This
        // is the G11 hole exactly: "aligned garbage still faults as CPython
        // does" — but the payload borrow is OUR synthesis, not a C-contract
        // deref, and the block IS classifiable by what it is NOT: unminted.
        // THE FIX: an unminted handle that no classifier arm claimed must
        // NEVER payload-borrow. Answer the existing opaque synthetic here —
        // CPython's own semantics for an unknown object's attr fetch is a
        // miss/exception, and the synthetic str keeps every consumer's
        // miss path (the converter answers NotImplemented, CPython-exact).
        // The descr's OWN attr face still runs below THIS seam on the next
        // crossing once numpy finishes the wrap (ob_type wired) and the
        // classifier arms claim it.
        if !crate::state::is_minted(h) {
            // gh #600 R121 — THE MULTI-AXIS REDUCE SCALAR DECODE (the m.sum()
            // wall's face; gated APX_CE_R121_SCALARDECODE, default-OFF).
            // add.reduce answers a REAL 0-d ndarray product whose head words
            // are 0x0,0x0 and whose +0x10 word IS the computed f64 sum (the
            // RET-WORDS bytes: 0x0,0x0,0x4020000000000000=8.0) — the R119
            // instance mint declines on the w1=0 ob_type, the R81 guard fires
            // and answers the synthetic Str. BEFORE that synthetic: probe the
            // block's descr (+0x38, probe-gated), read type_num/elsize and
            // the +0x10 data word, and answer numpy's own computed SCALAR
            // (the R106/R110 descr-faithful decode family). Every deref
            // any implausible word declines to the synthetic.
            if crate::chain_gates::r124_gate_on("APX_CE_R121_SCALARDECODE") {
                if let Some(v) = crate::state::r121_scalar_from_block(h as usize) {
                    if std::env::var_os("APX_CE_R121_TRACE").is_some() {
                        eprintln!(
                            "[r121] SCALAR-DECODE h={:#x} -> {}",
                            h as usize,
                            v.type_name()
                        );
                    }
                    // gh #600 R134 — the keepdims (1,) re-wrap consult (the
                    // method-seam keepdims arm; declines keep the scalar).
                    if let Some(w) = crate::state::r134_keepdims_rewrap(v.clone()) {
                        return Some(w);
                    }
                    return Some(v);
                }
            }
            // gh #600 R134 — THE TINY-DECODE FLAKE ARM (the R121 quality
            // band's ~1-4% foreign-repr flake; gated
            // APX_CE_R134_TINYPLAUS, default-OFF). THE CENSUS (R134,
            // first-hand): the declining runs' blocks ARE numpy's own tiny
            // 0-d products, but the face's STRUCTURAL GATE declined them
            // (a plausibility probe answered false on a healthy block
            // window — the decode depends on a mapped-window probe, not
            // on the block's own bytes). The arm: when the structural
            // decode declined, probe the block's +0x10 word DIRECTLY as a
            // f64 bit pattern and answer it when the word decodes FINITE
            // and the +0x18/+0x20 words are zero (the tiny 0-d product
            // signature the R121/R128 censuses recorded: w0/w1 header,
            // w2 = the f64 data, w3+ zero). This is decode-by-shape, not
            // synthesis: the f64 bits are numpy's own computed answer;
            // a non-finite word or nonzero neighbor words DECLINE (the
            // standing synthetic posture stays byte-identical).
            if crate::chain_gates::r124_gate_on("APX_CE_R134_TINYPLAUS") {
                if let Some(v) = crate::state::r134_tiny_plaus_decode(h as usize) {
                    if std::env::var_os("APX_CE_R121_TRACE").is_some() {
                        eprintln!("[r134] TINYPLAUS h={:#x} -> {}", h as usize, v.type_name());
                    }
                    if let Some(w) = crate::state::r134_keepdims_rewrap(v.clone()) {
                        return Some(w);
                    }
                    return Some(v);
                }
            }
            // gh #600 R121b — THE UNMINTED-GATE CENSUS (read-only, gated
            // APX_CE_R121_TOVALTRACE, capped 24): an unminted ndarray-shaped
            // block reaching this guard is the m.sum() degradation face under
            // test (the A/B census: the inner umr crossing's ARG0 answered the
            // immortal object-static — SOME Value here mapped to it).
            if std::env::var_os("APX_CE_R121_TOVALTRACE").is_some() {
                static TV24: std::sync::atomic::AtomicUsize =
                    std::sync::atomic::AtomicUsize::new(0);
                if TV24.load(std::sync::atomic::Ordering::Relaxed) < 24
                    && TV24.fetch_add(1, std::sync::atomic::Ordering::Relaxed) < 24
                {
                    let w0 = unsafe { std::ptr::read_unaligned(h as usize as *const usize) };
                    let ob =
                        unsafe { std::ptr::read_unaligned((h as usize + 0x8) as *const usize) };
                    let dsc =
                        unsafe { std::ptr::read_unaligned((h as usize + 0x38) as *const usize) };
                    let ndw =
                        unsafe { std::ptr::read_unaligned((h as usize + 0x18) as *const usize) };
                    eprintln!(
                        "[r121b] TOVAL-UNMINTED h={:#x} w0={w0:#x} ob={ob:#x} dsc={dsc:#x} ndw={ndw:#x}",
                        h as usize
                    );
                }
            }
            if std::env::var_os("APX_CE_R81_TRACE").is_some() {
                let w0 = unsafe { std::ptr::read_unaligned(h as *const usize) };
                let ob = unsafe { std::ptr::read_unaligned((h as usize + 0x8) as *const usize) };
                eprintln!(
                    "[r81] UNMINTED-PAYLOAD-GUARD h={:#x} w0={w0:#x} ob_type={ob:#x} -> synthetic (no payload borrow)",
                    h as usize
                );
            }
            return Some(Value::Str(PyString::new(format!(
                "<foreign object at {:#x}>",
                h as usize
            ))));
        }
        if std::env::var_os("APX_CE_TRACE").is_some() {
            eprintln!("[t5repr] UNMINTED h={:#x} -> synthetic", h as usize);
            // T5 docstr (gh #185): identify the receiver — ob_type word, its
            // layout-cell name (when it IS one of our cells), and the
            // foreign PyTypeObject tp_name when the ob_type is a foreign
            // type block. Plus the mint-origin tag when the address WAS
            // tagged (a stale registry = an un-register bug, not unminted).
            let ob_type = unsafe { std::ptr::read_unaligned((h as usize + 0x8) as *const usize) };
            let cell_name = crate::exports_typelayout::LAYOUT_NAMES
                .iter()
                .find(|n| {
                    crate::exports_alias::cell_address(n)
                        .map(|a| a == ob_type)
                        .unwrap_or(false)
                })
                .copied();
            let tp_name = if ob_type >= 0x1000
                && ob_type != crate::exports_alias::cell_address("PyType_Type").unwrap_or(0)
            {
                crate::exports_pyfunc::foreign_type_name(ob_type as crate::state::CeHandle)
            } else if ob_type == crate::exports_alias::cell_address("PyType_Type").unwrap_or(0) {
                crate::exports_pyfunc::foreign_type_name(h)
            } else {
                None
            };
            let words: Vec<String> = (0..8)
                .map(|i| unsafe {
                    format!(
                        "{:#x}",
                        std::ptr::read_unaligned((h as usize + i * 8) as *const u64)
                    )
                })
                .collect();
            eprintln!(
                "[t5docstr] UNMINTED-ID h={:#x} ob_type={:#x} cell={:?} tp_name={:?} origin={:?} words={:?}",
                h as usize,
                ob_type,
                cell_name,
                tp_name,
                crate::state::mint_origin_of(h as usize),
                words
            );
            // T5 descfunc: name the caller of the unminted conversion.
            let bt = std::backtrace::Backtrace::force_capture().to_string();
            let frames: Vec<&str> = bt
                .lines()
                .filter(|l| l.contains("ap_ce::") || l.contains("ap_run::"))
                .take(10)
                .collect();
            eprintln!("[t5repr] UNMINTED-BT {}", frames.join(" | "));
        }
        return Some(Value::Str(PyString::new(format!(
            "<foreign object at {:#x}>",
            h as usize
        ))));
    }
    // T5-CPPFN (gh #63 band): the pybind function_record blocks (type +
    // instance faces) are NOT CeObjects — they are 16/24-byte CPython
    // PyObject_HEAD blocks whose +0x10 word is pybind's cpp_func_rec
    // pointer (C++-side state, written by pybind after PyObject_New).
    // Payload-borrowing them would read the caller's raw pointer as a
    // RefCell flag. CPython semantics for to_value here: pybind never
    // asks the runtime for the record's Value — answer an opaque token
    // (identity rides the block address; from_value re-mints only for
    // BuiltinFn markers, never for these).
    // t5-heapaudit round-1 (gh #87 round 2): minted handles whose memory is
    // FOREIGN-LAYOUT (tp_alloc'd instances pybind wrote its own shape into —
    // a C++ enum backing int, a PyCFunctionObject tail — at +0x10..) must
    // never payload-borrow: their +0x10 word is not a RwLock state, and the
    // garbage "payload" produced pointer-valued Strings (the gmalloc
    // "excessively large allocation 0x827f423ff0" trap = a pointer consumed
    // as a length inside marker_for's format!). Deterministic discriminator:
    // the tp_alloc-family allocators register their outputs as
    // heaptype INSTANCES (state::note_heaptype_instance) — those answer an
    // opaque instance token (CPython semantics: an opaque object of its
    // class; identity rides the address).
    if crate::state::is_heaptype_instance(h) {
        // gh #600 R119 — THE NDARRAY CTOR-INSTANCE TOKEN MINT (gated
        // APX_CE_R119_INSTANCE, default-OFF). The ndarray ctor mints
        // (empty/ones/zeros -> PyArray_NewFromDescr_int's tp_alloc on OUR
        // heaptype allocator) now carry the R119 instance registration +
        // the R71 defining-type park. Mirror the _ArrayMethod
        // instance-token mint (the arm below this comment): mint the
        // UserInstance, park [defining_type_block, MINT_block] in
        // slice_parts ([0]/[1] — the method-surface face reads [0]; the
        // from_value round-trip reads [1] as the exact allocation the C
        // fn receives as self), name it from the defining type's
        // readable tp_name (numpy.ndarray). Identity: block-keyed rows +
        // the exact parked addresses — no name-table synthesis, no
        // BuiltinFn markers minted here. Must run BEFORE the baseline
        // opaque-instance token (the token shape the method-surface
        // instance face and the round-trip both key on is THIS mint).
        if crate::chain_gates::r124_gate_on("APX_CE_R119_INSTANCE") {
            // SAFETY: h passed is_heaptype_instance — our own live minted
            // block; +0x8 is the ob_type word the mint wrote.
            let ob_type_w =
                unsafe { std::ptr::read_unaligned((h as usize + 0x8) as *const u64) } as usize;
            let ptt = crate::exports_alias::cell_address("PyType_Type").unwrap_or(0);
            if ob_type_w > 0x1000
                && ob_type_w != ptt
                && !crate::state::is_minted(ob_type_w as crate::state::CeHandle)
                && crate::exports_pyfunc::apx_foreign_type_probe(
                    ob_type_w as crate::state::CeHandle,
                )
            {
                // EAGER WALK of the defining type's tp_methods rows (the
                // same walk-once gate the _ArrayMethod mint uses).
                if crate::api::foreign_tp_method_row_count_for_block(ob_type_w) == 0 {
                    let tpm = unsafe { std::ptr::read_unaligned((ob_type_w + 0xe8) as *const u64) }
                        as usize;
                    if tpm >= 0x1000 {
                        // SAFETY: ob_type_w is probed-mapped foreign image
                        // memory; the walk is bounded + NULL-name sentinel.
                        unsafe {
                            crate::exports_t5r4::register_foreign_tp_methods_pub(ob_type_w, tpm)
                        };
                    }
                }
                if crate::api::foreign_tp_method_row_count_for_block(ob_type_w) > 0 {
                    let tok_name = crate::exports_pyfunc::foreign_type_name(
                        ob_type_w as crate::state::CeHandle,
                    )
                    .unwrap_or_else(|| "numpy.ndarray".to_string());
                    // gh #600 R119 SCOPING (the A/B kill named live): the
                    // ufunc singleton mints are ALSO heaptype instances with
                    // a foreign defining type (PyUFunc_Type) carrying walked
                    // rows — but their Python-visible face is the baseline
                    // Opaque token + the R46 ufunc-instance attr face
                    // (reduce/accumulate/... minted there). Hijacking them
                    // onto UserInstance tokens killed the _methods.py import
                    // band ('numpy.ufunc' object has no attribute 'reduce').
                    // THE CTOR->INSTANCE CROSSING IS NDARRAY-SHAPED ONLY:
                    // gate the mint to the ndarray defining type.
                    if tok_name != "numpy.ndarray" {
                        // fall through to the baseline opaque-instance token.
                    } else {
                        if std::env::var_os("APX_CE_R119_TRACE").is_some() {
                            eprintln!(
                                "[r119] INSTANCE-TOKEN mint={:#x} defining={ob_type_w:#x} name={tok_name}",
                                h as usize
                            );
                        }
                        crate::state::r116_arr_shape_census("r119-token", &tok_name, h as usize);
                        let io = ap_obj::PyObject::new(ap_obj::ObjKind::UserInstance, tok_name);
                        io.slice_parts
                            .lock()
                            .unwrap_or_else(|p| p.into_inner())
                            .push(ap_obj::Value::Int(ap_obj::int::Int::from_i64(
                                ob_type_w as i64,
                            )));
                        io.slice_parts
                            .lock()
                            .unwrap_or_else(|p| p.into_inner())
                            .push(ap_obj::Value::Int(ap_obj::int::Int::from_i64(h as i64)));
                        return Some(Value::Obj(io));
                    }
                }
            }
        }
        // SAFETY: h passed state::is_heaptype_instance — a block our layout allocator

        // minted (registered address set), so +0x8 is a mapped ob_type word; read
        // only for the pointer-compare arms below.
        let ob_type = unsafe { std::ptr::read_unaligned((h as usize + 0x8) as *const usize) };
        // T5-modattr (gh #94 round 3 REVIEW): the hung leaf's draft converted
        // pybind11_type-typed instances (pybind CLASS objects) into a fresh
        // "pybind11_class" Opaque token — a token WITHOUT the block address.
        // REVERTED: from_value's identity recovery depends on the baseline
        // token shape; the address-less draft token re-minted a NEW block on
        // every round trip, so during PyInit pybind received a block that was
        // NOT the class object it had registered — its enum machinery then
        // indirect-called through a NULL slot (type_caster_generic::cast
        // +104, initONNXBindings) = 3/3 SIGSEGV.
        // Round-3 SECOND attempt (parking __name__/__qualname__/__module__ in
        // the token attrs while keeping the exact baseline token text) ALSO
        // segfaulted 3/3 at the identical PyInit site — any enrichment of this
        // token at mint time breaks the PyInit-era bridge. FINAL SHAPE: the
        // token is byte-identical to baseline; the __module__ CLASS face is
        // served NAME-pattern-side in interp::attr_get (the only enrichment
        // proven to survive PyInit), and the pybind-class __qualname__ face
        // stays UNSERVED (the chain's new stop; filed as the follow-up wall).
        // T5-R46: OUR OWN layout cells stand in for numpy's static type
        // objects (the gh #182 bind: numpy's PyUFunc_Type import landed on
        // the main binary's export cell). foreign_type_name on the CELL
        // returns None (a cell is not a foreign type block), so ufunc
        // instance tokens were minted "<apx.instance of object at …>" — and
        // numeric.py's `ufunc = type(sin)` then answered the interned
        // OBJECT class, whose 'identity' fetch AttributeError'd downstream
        // (the type-obj has no attribute 'identity' wall). Map the known
        // numpy layout cells to their public dotted type names.
        let cell_type_name = || -> Option<&'static str> {
            if std::env::var_os("APX_CE_R46_CELLNAME_OFF").is_some() {
                return None;
            }
            match crate::exports_alias::name_for_cell(ob_type) {
                Some("PyUFunc_Type") => Some("numpy.ufunc"),
                _ => None,
            }
        };
        let tok_name = cell_type_name()
            .map(|s| s.to_string())
            .or_else(|| crate::exports_pyfunc::foreign_type_name(ob_type as crate::state::CeHandle))
            .unwrap_or_else(|| "object".to_string());
        if std::env::var_os("APX_CE_R46_TRACE").is_some() {
            eprintln!("[r46] instance-token mint {} {:#x}", tok_name, h as usize);
        }
        // T5-R71 — THE NDARRAY INSTANCE-TOKEN MINT (the x.dot(x) wall,
        // gh #600 R71): when this heaptype-instance mint's DEFINING type
        // block (recorded at mint time) carries walked tp_methods rows
        // (numpy's ndarray method surface), answer a UserInstance token
        // (attrs-able, CPython-instance shape — not the display Opaque)
        // with the defining block parked in slice_parts[0]; the
        // attr_get_opt instance face answers `numpy.method.<name>`
        // markers from the walked rows. Identity: block-keyed rows, the
        // parked block address — no name-table synthesis.
        if std::env::var_os("APX_CE_R71_ARRMETHODS").is_some() {
            if let Some(defb) = crate::state::arrinstance_defining_block_of(h as usize) {
                if defb > 0x1000 {
                    // EAGER WALK: ensure the defining block's tp_methods rows
                    // are registered (the walk-once-per-block gate lives in
                    // the count check + register_foreign_tp_methods_pub's
                    // mod_key guard). The ndarray token only mints when the
                    // walk produced rows.
                    if crate::api::foreign_tp_method_row_count_for_block(defb) == 0 {
                        // SAFETY: defb is the mint's ob_type word (a live
                        // numpy static type block — the mint read it as the
                        // CPython contract); probe-before-deref before any
                        // table walk.
                        if crate::exports_pyfunc::apx_foreign_type_probe(
                            defb as crate::state::CeHandle,
                        ) {
                            let tpm =
                                unsafe { std::ptr::read_unaligned((defb + 0xe8) as *const u64) }
                                    as usize;
                            if tpm >= 0x1000 {
                                unsafe {
                                    crate::exports_t5r4::register_foreign_tp_methods_pub(defb, tpm)
                                };
                                if std::env::var_os("APX_CE_R71_TRACE").is_some() {
                                    eprintln!("[r71] EAGER-WALK defining={defb:#x} tpm={tpm:#x}");
                                }
                            }
                        }
                    }
                    if crate::api::foreign_tp_method_row_count_for_block(defb) > 0 {
                        if std::env::var_os("APX_CE_R71_TRACE").is_some() {
                            eprintln!(
                                "[r71] INSTANCE-TOKEN mint block={:#x} defining={defb:#x} name={tok_name}",
                                h as usize
                            );
                        }
                        // gh #600 R116 — THE PARK-TIME SHAPE READ (read-only,
                        // gated APX_CE_R116_CREATE): at the instant the R71
                        // instance token parks this block, does it ALREADY
                        // carry numpy's own nd/dims/strides fill?
                        crate::state::r116_arr_shape_census("parked", &tok_name, h as usize);
                        let io = ap_obj::PyObject::new(ap_obj::ObjKind::UserInstance, tok_name);
                        io.slice_parts
                            .lock()
                            .unwrap_or_else(|p| p.into_inner())
                            .push(ap_obj::Value::Int(ap_obj::int::Int::from_i64(defb as i64)));
                        return Some(Value::Obj(io));
                    }
                }
            }
        }
        // gh #600 R120 — THE SENTINEL IDENTITY MIRROR (the to_value half;
        // gated APX_CE_R120_NOVAL). numpy's C reduction caches the
        // numpy._globals._NoValue OBJECT it fetched at init (ufunc_object.c
        // static PyObject*): THAT fetch minted A block for this instance.
        // Every later Python->C crossing must hand C the SAME block or the
        // pointer-identity compare (initial != _NoValue) fails and numpy
        // treats the sentinel as a REAL initial value. The Opaque instance
        // token here is minted FRESH per crossing (no payload identity), so
        // mirror into the singleton registry keyed by the sentinel's own
        // block address instead: from_value's cache is consulted at the
        // C->Python->C round trip; the identity chain is
        //   Python Value -> (from_value, cache) -> block A -> C compare
        // and numpy's C-held pointer IS block A because the ns fetch
        // converted through the same from_value cache (both halves of the
        // conversion now share the one cache). No new mints.
        {
            let _ = &tok_name;
        }
        return Some(Value::Obj(ap_obj::PyObject::new(
            ap_obj::ObjKind::Opaque,
            format!("<apx.instance of {} at {:#x}>", tok_name, h as usize),
        )));
    }
    // T5-R42: the CPython-LAYOUT PyCapsuleObject BLOCK face. The block
    // address IS the capsule numpy's macro ob_type compares validated;
    // answer its co-allocated payload CeObject (the runtime capsule
    // Opaque) so the seam getters/setters read the same fields.
    if crate::exports_capsule::is_pycapsule_block(h) {
        // SAFETY: h passed is_pycapsule_block (a live minted block); the
        // CeObject rides at the pinned tail offset in the mint's allocation.
        let ce = unsafe { crate::exports_capsule::pycapsule_block_ce_object(h) };
        return to_value(ce);
    }
    if crate::state::is_funcrec_block(h) {
        return Some(Value::Obj(ap_obj::PyObject::new(
            ap_obj::ObjKind::Opaque,
            "pybind11_detail_function_record",
        )));
    }
    // gh #100 ROOT FIX: the layout-backed tuple BLOCK face (ob_size +
    // inline ob_item slots; NO CeObject payload at +0x10). Restore the
    // Tuple Value from the REAL slots so a foreign SET_ITEM macro write
    // is visible (the payload Vec may lag).
    if crate::exports_pyfunc::is_pytuple_block(h) {
        let items = crate::exports_pyfunc::pytuple_block_items(h);
        let vals: Vec<Value> = items.iter().filter_map(|it| to_value(*it)).collect();
        return Some(Value::Tuple(Gc::new(Tuple(vals))));
    }
    // t5-addloop: the layout-backed LIST BLOCK face — restore the List Value
    // from the registry item Vec (the C Append/GetItemRef faces write it).
    if crate::exports_pyfunc::is_pylist_block(h) {
        // SAFETY: h passed is_pylist_block (the mint gate).
        let items = unsafe { crate::exports_pyfunc::pylist_block_items(h) }.unwrap_or_default();
        let vals: Vec<Value> = items.iter().filter_map(|it| to_value(*it)).collect();
        return Some(Value::List(PyList::from_vec(vals)));
    }
    // T5 descfunc (gh #75): a PyInstanceMethodObject BLOCK restores the
    // wrapped fn's callable marker (CPython instancemethod delegates
    // everything to im_func; the runtime dispatches the dotted __pycmethod__
    // marker straight to the registered C fn).
    if crate::exports_pyfunc::is_instancemethod_block(h) {
        let f = crate::exports_pyfunc::instancemethod_func(h);
        return to_value(f);
    }
    // gh #105 (CE-06): the transient-payload bookkeeping deref'd the
    // handle as a CeObject BEFORE the str / module / heaptype-instance
    // layout-block arms below it. opaque_payload_addr self-gates, but the
    // ordering was still fragile (any new layout face added below would
    // silently borrow its C words first). Every remaining non-CeObject
    // face in the dispatch chain is now classified HERE, before the note:
    // pystr blocks, pymodule blocks, tuple/list blocks (gh #100 /
    // t5-addloop), and foreign static type objects (unminted ones were
    // rejected by the membership gate above).
    if crate::exports_pyfunc::is_pystr_block(h)
        || crate::exports_pyfunc::is_pymodule_block(h)
        || crate::exports_pyfunc::is_pytuple_block(h)
        || crate::exports_pyfunc::is_pylist_block(h)
        || (crate::exports_pyfunc::is_foreign_type_object(h) && !crate::state::is_type_token(h))
    {
        // Fall through to the layout-face arms below (they answer before
        // any payload borrow); the note is meaningless for block faces.
        crate::state::note_transient_payload(h as usize, 0);
    } else {
        crate::state::note_transient_payload(h as usize, opaque_payload_addr(h));
    }
    // SAFETY: h is non-null and a live minted ce handle (Box::into_raw'd,
    // never freed), so the deref is valid; the payload RefCell borrow is
    // short (worker-serialization protocol, the markers.rs claim).
    // T5 pyfunc band (gh #56): CFunction tokens minted by PyCMethod_New
    // are LAYOUT-BACKED blocks — the m_ml word is a def address the
    // runtime owns, and the payload rides after the 56-byte block.
    // T5 reprdef round-2: the PyType_Type tp_new slot's heap-type blocks
    // (pybind static_property). Restore a UserClass Value with a real attrs
    // dict so PyObject_SetAttrString on them succeeds (pybind internals
    // step 2 sets __module__ on the type).
    if crate::state::is_heaptype_block(h) {
        // T5-R71 — THE NDARRAY METHOD-SURFACE FACE (the x.dot(x) wall,
        // gh #600 R71): the R69 descr band answers `empty(2, float32)`
        // through numpy's OWN PyArray_NewFromDescr_int, which allocates the
        // array via PyType_Type.tp_alloc/tp_new — OUR heaptype mint faces
        // (exports_typelayout.rs, the [t5ht] trace) — so the RETURN crosses
        // back as a minted HEAPTYPE BLOCK whose ob_type word IS numpy's
        // static PyArray_Type block. CPython: the instance carries the
        // TYPE's method surface (dot/shape/reshape/matmul/... read through
        // _PyObject_LookupSpecial on ob_type). The pre-fix face answered a
        // plain UserClass named `heaptype` (tp_name unreadable on the
        // zeroed mint) with NO method surface -> the __init__.py:822
        // AttributeError. Face (env-gated APX_CE_R71_ARRMETHODS, default
        // OFF): identify the ndarray-instance posture by the ob_type WORD
        // (probe-before-deref), walk the REAL image tp_methods table
        // (+0xe8, the R42 pattern) once per defining block, register the
        // rows block-keyed (base_block), and mint the class Value named
        // from the CALLER type's tp_name (numpy.ndarray) — the method rows
        // then answer through the identity-keyed class-attr face.
        if std::env::var_os("APX_CE_R71_ARRMETHODS").is_some() {
            // SAFETY: h passed is_heaptype_block (a mapped, live block).
            let ob_type =
                unsafe { std::ptr::read_unaligned((h as usize + 0x8) as *const u64) } as usize;
            if ob_type >= 0x1000
                && !crate::state::is_minted(ob_type as crate::state::CeHandle)
                && crate::exports_pyfunc::apx_foreign_type_probe(ob_type as crate::state::CeHandle)
            {
                // Walk once per DEFINING block (rows are block-keyed; the
                // count is the dedupe gate — rows from other blocks sharing
                // the module prefix never suppress this walk).
                if crate::api::foreign_tp_method_row_count_for_block(ob_type) == 0 {
                    let tpm = unsafe { std::ptr::read_unaligned((ob_type + 0xe8) as *const u64) }
                        as usize;
                    if tpm >= 0x1000 {
                        // SAFETY: ob_type is probed-mapped foreign image
                        // memory; the walk is bounded + NULL-name sentinel.
                        unsafe {
                            crate::exports_t5r4::register_foreign_tp_methods_pub(ob_type, tpm)
                        };
                        if std::env::var_os("APX_CE_R71_TRACE").is_some() {
                            eprintln!(
                                "[r71] ARRMETHODS walk type={:#x} tpm={:#x} inst={:#x}",
                                ob_type, tpm, h as usize
                            );
                        }
                    }
                }
            }
        }
        // T5 HEAPTYPE (gh #82): the FromSpec heaptype BLOCK face. Two
        // populations share the heaptype-block registry:
        //   1. FromSpec-minted blocks (spec-keyed) — restore the spec's REAL
        //      class Value (isinstance/attr protocol work; the enum caster's
        //      from_python route needs the class identity).
        //   2. The PyType_Type tp_new-slot allocations (pybind's
        //      make_static_property_type output) — no spec; restore a
        //      setattr-able UserClass from tp_name (the old face).
        if let Some(spec_index) = crate::exports_pyfunc::spec_of_heaptype_block(h) {
            if let Some(v) = crate::slots::class_value_for_spec(spec_index) {
                // Seed __name__/__qualname__ from the block's tp_name (the
                // typing.py origin.__name__ walk; the token face did this
                // in the Type payload arm).
                if let Value::Obj(io) = &v {
                    if io.kind == ap_obj::ObjKind::UserClass {
                        if let Some(full) = crate::exports_pyfunc::foreign_type_name(h) {
                            if let Some(bare) = full.rsplit_once('.').map(|(_, b)| b.to_string()) {
                                let _ = io.attrs.lock().unwrap_or_else(|p| p.into_inner()).set(
                                    ap_obj::value::interned_key("__name__"),
                                    Value::Str(ap_obj::value::PyString::new(bare.clone())),
                                );
                                let _ = io.attrs.lock().unwrap_or_else(|p| p.into_inner()).set(
                                    ap_obj::value::interned_key("__qualname__"),
                                    Value::Str(ap_obj::value::PyString::new(bare)),
                                );
                            }
                        }
                    }
                }
                return Some(v);
            }
        }
        // T5 ENTRIES (gh #84): identity-stable class Value per BLOCK ADDRESS.
        // pybind class_ types (torch's enum classes) are minted through the
        // PyType_Type.tp_new face — no spec table entry — so the pre-fix
        // fallback minted a FRESH UserClass per to_value call and pybind's
        // enum_base::init wrote __entries into a throwaway clone while the
        // read-back (and every later attr walk) saw a different one. Cache
        // one class Value per block address; every face (setattr, getattr,
        // the interp walk) resolves to the SAME object from here on.
        // gh #480 (the t5small typelookup rows): a from_value-MINTED no-spec
        // type token (mint_type_token_block_no_spec) carries the REAL
        // runtime class Arc in its co-allocated CeObject Opaque payload —
        // read it back BEFORE the synthesis below. Pre-fix the synthesis
        // minted a class_ref-less UserClass for our own tokens (the pin-era
        // rows were masked by the earlier objcore crash and never reached
        // this face), so _PyType_Lookup SystemError'd on a perfectly live
        // Python class. Reading the mint's own payload restores the
        // identity economy for OUR tokens; #455's exception-only
        // block_class_values park stays untouched (synthesis keeps serving
        // genuinely foreign blocks exactly as before).
        if crate::state::is_type_token(h) {
            // SAFETY: h passed is_heaptype_block — the token mints register
            // the heaptype face and their allocation covers the tail
            // CeObject at ht_off::BLOCK_BYTES (the mint's own layout math).
            let ce = unsafe {
                (h as *mut u8).add(crate::exports_pyfunc::ht_off::BLOCK_BYTES)
                    as *mut crate::state::CeObject
            };
            // SAFETY: live minted block's tail CeObject; short payload borrow.
            let borrowed = unsafe { (*ce).payload.borrow() };
            if let Some(crate::state::CePayload::Opaque(v)) = borrowed.as_ref() {
                return Some(Value::Obj(v.clone()));
            }
        }
        if let Some(v) = crate::state::block_class_values()
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .get(&(h as usize))
            .cloned()
        {
            return Some(v);
        }
        // T5-R71 — THE DEFINING-TYPE NAME BRIDGE (the x.dot(x) wall's
        // class-naming half). The tp_new/tp_alloc mints write the CALLER's
        // type block at +0x8 (ob_type — CPython GenericAlloc contract);
        // on the empty()/ones() band that block is numpy's REAL
        // PyArray_Type whose tp_name IS readable ("numpy.ndarray" — the
        // [t5ht] caller_type_name trace reads it verbatim). Name the
        // CLASS VALUE from the DEFINING type, not the mint's placeholder
        // static ("apx.heaptype") — the class token then answers
        // __name__/type(x) CPython-exact and the method-surface faces
        // key on the SAME block identity. Walk + register the defining
        // block's tp_methods rows once (probe-before-deref; BuiltinFn
        // markers only). Gate: APX_CE_R71_ARRMETHODS (default-OFF).
        if std::env::var_os("APX_CE_R71_ARRMETHODS").is_some() {
            // SAFETY: h passed is_heaptype_block (a mapped, live block).
            let ob_type_w =
                unsafe { std::ptr::read_unaligned((h as usize + 0x8) as *const u64) } as usize;
            if ob_type_w > 0x1000
                && !crate::state::is_minted(ob_type_w as crate::state::CeHandle)
                && crate::exports_pyfunc::apx_foreign_type_probe(
                    ob_type_w as crate::state::CeHandle,
                )
            {
                // The defining type's tp_name (the readable static) is the
                // class name CPython reports for instances of it.
                if let Some(defname) =
                    crate::exports_pyfunc::foreign_type_name(ob_type_w as crate::state::CeHandle)
                {
                    // Walk once per DEFINING block.
                    if crate::api::foreign_tp_method_row_count_for_block(ob_type_w) == 0 {
                        let tpm =
                            unsafe { std::ptr::read_unaligned((ob_type_w + 0xe8) as *const u64) }
                                as usize;
                        if tpm >= 0x1000 {
                            // SAFETY: ob_type_w is probed-mapped foreign
                            // image memory; the walk is bounded + NULL-name
                            // sentinel (the CPython ABI).
                            unsafe {
                                crate::exports_t5r4::register_foreign_tp_methods_pub(ob_type_w, tpm)
                            };
                            if std::env::var_os("APX_CE_R71_TRACE").is_some() {
                                eprintln!(
                                    "[r71] ARRMETHODS walk type={:#x} tpm={:#x} inst={:#x}",
                                    ob_type_w, tpm, h as usize
                                );
                            }
                        }
                    }
                    if crate::api::foreign_tp_method_row_count_for_block(ob_type_w) > 0 {
                        if std::env::var_os("APX_CE_R71_TRACE").is_some() {
                            eprintln!(
                                "[r71] HEAPTYPE-CLASS mint={:#x} defining={ob_type_w:#x} name={defname}",
                                h as usize
                            );
                        }
                        let io = ap_obj::PyObject::new(ap_obj::ObjKind::UserClass, defname.clone());
                        // Park [defining_block, mint_block] in slice_parts:
                        // the attr-face's method marker and the from_value
                        // round-trip both need the exact identities (the
                        // defining block keys the walked rows; the MINT
                        // block is the instance allocation the C fn must
                        // receive as self — multiple ndarrays share one
                        // defining block, so the reverse scan cannot pick).
                        io.slice_parts
                            .lock()
                            .unwrap_or_else(|p| p.into_inner())
                            .push(ap_obj::Value::Int(ap_obj::int::Int::from_i64(
                                ob_type_w as i64,
                            )));
                        io.slice_parts
                            .lock()
                            .unwrap_or_else(|p| p.into_inner())
                            .push(ap_obj::Value::Int(ap_obj::int::Int::from_i64(h as i64)));
                        if let Some(bare) = defname.rsplit_once('.').map(|(_, b)| b.to_string()) {
                            let _ = io.attrs.lock().unwrap_or_else(|p| p.into_inner()).set(
                                ap_obj::value::interned_key("__name__"),
                                Value::Str(ap_obj::value::PyString::new(bare.clone())),
                            );
                            let _ = io.attrs.lock().unwrap_or_else(|p| p.into_inner()).set(
                                ap_obj::value::interned_key("__qualname__"),
                                Value::Str(ap_obj::value::PyString::new(bare)),
                            );
                        }
                        let v = Value::Obj(io);
                        crate::state::block_class_values()
                            .lock()
                            .unwrap_or_else(|p| p.into_inner())
                            .insert(h as usize, v.clone());
                        return Some(v);
                    }
                }
            }
        }
        let name =
            crate::exports_pyfunc::foreign_type_name(h).unwrap_or_else(|| "heaptype".to_string());
        // T5-R71 — THE NDARRAY METHOD-SURFACE CLASS-ATTR FACE (the
        // x.dot(x) wall, gh #600 R71): the PyArray_Type block is a
        // numpy STATIC type whose tp_methods table (@+0xe8) carries
        // the ndarray method rows (dot/shape/reshape/...). When a
        // class Value backed by THIS block (the heaptype mint's
        // ob_type word recorded at mint time) misses a normal attr,
        // consult the walked IMAGE rows and answer a BuiltinFn-kind
        // marker `numpy.method.<name>` (the R53 scalarmethod
        // shape); the marker call face (interp.rs numpy.method.*
        // arm) blrs numpy's own fn with the instance handle.
        // Identity: the block->row mapping is address-keyed (the
        // R47 identity rule — no name-table answer without the
        // image); the marker parks [ob_type_block, instance
        // handle] in slice_parts so the call face never guesses
        // the receiver. Gate: APX_CE_R71_ARRMETHODS (default-OFF
        // posture preserved; no row exists without the walk).
        if std::env::var_os("APX_CE_R71_ARRMETHODS").is_some() {
            // SAFETY: h passed is_heaptype_block (a mapped, live block).
            let ob_type_w =
                unsafe { std::ptr::read_unaligned((h as usize + 0x8) as *const u64) } as usize;
            if ob_type_w > 0x1000 {
                let hit = crate::api::find_method_foreign_for_block(ob_type_w, &name);
                if hit.is_some() {
                    if std::env::var_os("APX_CE_R71_TRACE").is_some() {
                        eprintln!(
                            "[r71] METHOD-FETCH class={} name={} block={:#x}",
                            name, name, ob_type_w
                        );
                    }
                    let marker = ap_obj::PyObject::new(
                        ap_obj::ObjKind::BuiltinFn,
                        format!("numpy.method.{name}"),
                    );
                    {
                        let mut parts =
                            marker.slice_parts.lock().unwrap_or_else(|p| p.into_inner());
                        parts.push(ap_obj::Value::Int(ap_obj::int::Int::from_i64(
                            ob_type_w as i64,
                        )));
                        parts.push(ap_obj::Value::Int(ap_obj::int::Int::from_i64(h as i64)));
                    }
                    return Some(Value::Obj(marker));
                }
            }
        }
        let io = ap_obj::PyObject::new(ap_obj::ObjKind::UserClass, name.clone());
        if let Some(full) = crate::exports_pyfunc::foreign_type_name(h) {
            if let Some(bare) = full.rsplit_once('.').map(|(_, b)| b.to_string()) {
                let _ = io.attrs.lock().unwrap_or_else(|p| p.into_inner()).set(
                    ap_obj::value::interned_key("__name__"),
                    Value::Str(ap_obj::value::PyString::new(bare.clone())),
                );
                let _ = io.attrs.lock().unwrap_or_else(|p| p.into_inner()).set(
                    ap_obj::value::interned_key("__qualname__"),
                    Value::Str(ap_obj::value::PyString::new(bare)),
                );
            }
        }
        let v = Value::Obj(io);
        crate::state::block_class_values()
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .insert(h as usize, v.clone());
        return Some(v);
    }
    // T5 reprdef leaf: a FOREIGN PyTypeObject (ob_type = the PyType_Type
    // layout cell) is not a CeObject — borrowing its +0x10 as a RefCell flag
    // read tp_name and produced the garbage-CFunction-payload SIGBUS at
    // pybind's initialize_generic+568 (repr of a default-arg torch type).
    // Restore the runtime class Value (repr: "<class 'name'>" CPython-exact).
    // T5-RELSGV: plain CeObject Type mints carry the SAME cell word now —
    // exclude them (their payload borrows as Type).
    if crate::exports_pyfunc::is_foreign_type_object(h) && !crate::state::is_type_token(h) {
        // gh #84 round-3 (the flake killer): a minted CeObject whose ob_type
        // word is the PyType_Type cell but whose side-registry token entry is
        // missing (the intermittent t5_entries pin failure) is OUR Type-token
        // shape — the payload says so EXACTLY. Borrow the payload before any
        // foreign-type synthesis: CePayload::Type{spec_index} resolves to the
        // registered class Value, so the C-face handle and the module-ns
        // class Value stay ONE object regardless of side-registry state.
        if let Some(v) = crate::value_map::take_or_get_type_payload(h) {
            return Some(v);
        }
        // T5 ENTRIES (gh #84): same identity discipline as the heaptype arm —
        // one class Value per foreign-type address (the flake population:
        // per-call throwaways dropped class-dict writes between set and get).
        if let Some(v) = crate::state::block_class_values()
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .get(&(h as usize))
            .cloned()
        {
            return Some(v);
        }
        let name = (|| {
            // Gate OFF = the exact pre-R135 order (foreign_type_name first,
            // registry last). Gate ON = registry-first (see below). The
            // +TRACE census names every divergence (registry hit vs the
            // tp_name read) so the fix mechanism is observable, not assumed.
            let regname_trace = crate::chain_gates::r124_gate_on("APX_CE_R135_REGNAME")
                && std::env::var_os("APX_CE_R135_TRACE").is_some();
            if crate::chain_gates::r124_gate_on("APX_CE_R135_REGNAME") {
                let reg = crate::state::scalar_family_name_for_block(h as usize);
                if regname_trace {
                    let tp = crate::exports_pyfunc::foreign_type_name(h);
                    if reg != tp {
                        eprintln!(
                            "[r135] REGNAME h={:#x} registry={reg:?} tp_name_read={tp:?} -> REGISTRY WINS",
                            h as usize
                        );
                    }
                }
                reg
            } else {
                None
            }
        })()
        // gh #600 R135 — THE REGISTRY-FIRST NAME ORDER (the garbage-char
        // scalarclass mint fix; gated APX_CE_R135_REGNAME, default-OFF).
        // CENSUS (R135, code-level, first-hand): the scalar-class token's
        // __name__ came from foreign_type_name FIRST (tp_name@0x18 read,
        // apx_cstr_plausible-gated); a garbage single-char printable C
        // string ('!','#','$','&','*','=','C','I','M','B','c','r','`',
        // '9','-') PASSES that shape check (readable + printable is all
        // it requires) and WON over the R53-registered family spelling
        // (scalar_family_name_for_block sat LAST in the .or_else chain).
        // The token then synthesized with a garbage o.name, every
        // scalar-family gate keyed on the name missed
        // (is_scalar_family_token / dtypemeta registry lookups), and
        // numpy's `attr 'type'` fetch raised "AttributeError: type
        // object 'X' has no attribute 'type'" (~1/30-60 runs — whether
        // tp_name@0x18 carries a real string vs an adjacent .so word is
        // mint-time-order dependent). THE FIX (R49 contract: the
        // __name__ answer must be a REAL registered name, never
        // synthesis): consult the R53 seed registry FIRST — it holds
        // numpy's own ns-row spelling for exactly this block address
        // (the same registration the dtypemeta identity gates consume),
        // so the token name and the registry key can never diverge.
        // foreign_type_name stays FIRST for every NON-registered block
        // (the nditer/flatiter/ndarray/dtype class mints — byte-identical
        // prior posture there).
        .or_else(|| {
            if crate::chain_gates::r124_gate_on("APX_CE_R135_REGNAME") {
                crate::state::scalar_family_name_for_block(h as usize)
            } else {
                None
            }
        })
        .or_else(|| crate::exports_pyfunc::foreign_type_name(h))
        .or_else(|| {
            // R135 pre-fix posture (registry LAST) kept for the gate-OFF
            // byte-identical fallback.
            if crate::chain_gates::r124_gate_on("APX_CE_R135_REGNAME") {
                None
            } else {
                crate::state::scalar_family_name_for_block(h as usize)
            }
        })
        // T5-R46: a known LAYOUT CELL standing in for a numpy static type
        // (the gh #182 bind — numpy's PyUFunc_Type import landed on our
        // export cell) carries no real tp_name; its class token must be
        // the public dotted name, not the cell's placeholder CStr.
        .or_else(|| match crate::exports_alias::name_for_cell(h as usize) {
            Some("PyUFunc_Type") => Some("numpy.ufunc".to_string()),
            _ => None,
        })
        // gh #600 R70 - THE DISPATCHER-CELL NAME BRIDGE: the
        // _multiarray_umath C-face bind lands numpy's
        // _ArrayFunctionDispatcher TYPE cell on our export-cell table
        // (tp_name unreadable, name_for_cell serves the C registration
        // name); without this arm the class token synthesized as <???>
        // and the overrides.py import band built wrappers of the WRONG
        // class (the R69 has_impl=false wall — the call face keys on
        // o.name == "numpy._ArrayFunctionDispatcher"). CPython: the
        // C tp_name IS "numpy._ArrayFunctionDispatcher" (.so strings).
        .or_else(|| match crate::exports_alias::name_for_cell(h as usize) {
            Some("_ArrayFunctionDispatcher") => Some("numpy._ArrayFunctionDispatcher".to_string()),
            _ => None,
        })
        // T5-R53 — THE SCALAR-FAMILY NS-ROW NAME BRIDGE: the scalar
        // blocks' tp_name is unreadable on this image (name=<???>
        // mint rows), so the token would synthesize as <???> and every
        // registry/identity gate would miss. Resolve the spelling from
        // the scalar-family registry the SetAttrString/ns-store seed
        // face populates (block address -> the ns row spelling that
        // crossed it), CPython's ns-guarantee posture: the ns row
        // name IS the type's name.
        .or_else(|| crate::state::scalar_family_name_for_block(h as usize))
        .unwrap_or_else(|| "<???>".to_string());
        if std::env::var_os("APX_CE_TRACE").is_some() {
            eprintln!("[t5repr] foreign_type h={:#x} name={:?}", h as usize, name);
        }
        let v = Value::Obj(ap_obj::PyObject::new(ap_obj::ObjKind::UserClass, name));
        crate::state::block_class_values()
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .insert(h as usize, v.clone());
        return Some(v);
    }
    if crate::exports_pyfunc::is_pyfunc_block(h) {
        if std::env::var_os("APX_CE_TRACE").is_some() {
            let pl = crate::exports_pyfunc::block_payload(h);
            eprintln!(
                "[t5repr] to_value pyfunc_block h={:#x} payload={:?}",
                h as usize, pl
            );
        }
        // gh #106 (CE-07): same index-carrying marker shape as the
        // payload arm — the block's meth_index IS its identity.
        return crate::exports_pyfunc::block_payload(h).map(|(module, name, idx)| {
            if module == "__pycmethod__" && idx != usize::MAX {
                crate::state::marker_for(&module, &format!("{name}#{idx}"))
            } else {
                crate::state::marker_for(&module, &name)
            }
        });
    }
    // T5 pyfunc round-2: layout-backed str blocks restore the text Value.
    if crate::exports_pyfunc::is_pystr_block(h) {
        return crate::exports_pyfunc::str_block_value(h).map(|s| Value::Str(PyString::new(s)));
    }
    // (t5-scalar pylong blocks answered at the top of this fn — before the
    // unminted-synthesis arms; the block start is deliberately not minted.)
    // T5 pyfunc round-2b: layout-backed module blocks restore the Module.
    if crate::exports_pyfunc::is_pymodule_block(h) {
        return crate::exports_pyfunc::module_block_ns(h).map(|(name, ns)| {
            let m = ap_obj::PyObject::new(ap_obj::ObjKind::Module, name);
            *m.module_ns.lock().unwrap_or_else(|p| p.into_inner()) = Some(ns);
            Value::Obj(m)
        });
    }
    // SAFETY: the faces above (heaptype blocks/instances, str/module/pyfunc
    // blocks) returned early — reaching here means h is a live minted CeObject
    // (non-null: to_value checked).
    //
    // gh #600 R68 — THE COPY-OUT INNER BLOCK (lock discipline): the guard is
    // held ONLY across the payload COPY-OUT, inside this explicit inner
    // block, so its drop point is structural (release-safe: the optimizer
    // cannot sink it past the conversion below). The old shape matched on
    // `p.as_ref()` for the WHOLE conversion — for Tuple/List items the
    // re-entrant `to_value(*item)` ran while THIS handle's payload RwLock
    // read guard was alive; numpy's empty() parse re-entered the bridge on
    // the descr-copy item, and the nested payload access self-contended the
    // SAME slot (RwLock::lock_contended queued the stack node; the
    // one-node-queue eager-backlink walk faulted — the R67 named holder).
    // Every arm below clones out of the payload, so the copy-out is the
    // full conversion data: no alias into the guard escapes the block.
    // gh #600 R81 — THE LAYOUT-DESCR-MINT TOKEN FACE. The R63 writable
    // per-family descr copies (origin "r63_writable_descr") are LAYOUT
    // PyArray_Descr blocks minted WITHOUT a co-allocated CeObject payload —
    // their +0x10 word is the descr's TYPEOBJ pointer, not a PayloadSlot
    // RwLock state. to_value's copy-out borrowed that word as a payload
    // (live census: h=0x770010500 w0=0x50000c0000000 slot_word=0x10a342529
    // origin=r63_writable_descr), the garbage CePayload clone's fat pointer
    // (0x4) became a memcpy src, and the crossing died at
    // libsystem_platform+0x351c via to_value_impl+0x1350 (far=0x4, 3/3).
    // Face: descr-mint-origin handles answer an identity-cached Opaque token
    // "numpy.descr_instance_{:#x}" — the R43 prefix, so from_value's
    // descr-instance bridge round-trips to the SAME block and the interp.rs
    // descr C-field attr face serves .dtype/kind/elsize reads off the real
    // descr words (CPython: the descr IS the object; its attrs read its
    // fields). Gate: APX_CE_R81_DESCRTOKEN (default-OFF).
    if std::env::var_os("APX_CE_R81_DESCRTOKEN").is_some()
        && crate::state::mint_origin_of(h as usize) == Some("r63_writable_descr")
    {
        let cached = crate::state::block_class_values()
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .get(&(h as usize))
            .cloned();
        if let Some(v) = cached {
            return Some(v);
        }
        let v = ap_obj::Value::Obj(ap_obj::PyObject::new(
            ap_obj::ObjKind::Opaque,
            format!("numpy.descr_instance_{:#x}", h as usize),
        ));
        crate::state::block_class_values()
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .insert(h as usize, v.clone());
        if std::env::var_os("APX_CE_R81_TRACE").is_some() {
            eprintln!(
                "[r81] DESCR-MINT-TOKEN h={:#x} -> descr_instance token",
                h as usize
            );
        }
        return Some(v);
    }
    // gh #600 R81 — COPY-OUT CENSUS (trace-gated): name the handle whose
    // payload is about to be cloned so a garbage-payload clone (the memcpy
    // from a dangling fat pointer, libsystem_platform+0x351c via
    // to_value_impl+0x1350) names its mint origin in bytes.
    if std::env::var_os("APX_CE_R81_TRACE").is_some() {
        let w0 = unsafe { std::ptr::read_unaligned(h as *const usize) };
        let w1 = unsafe { std::ptr::read_unaligned((h as usize + 0x8) as *const usize) };
        let w2 = unsafe { std::ptr::read_unaligned((h as usize + 0x10) as *const usize) };
        eprintln!(
            "[r81] COPYOUT h={:#x} w0={w0:#x} ob_type={w1:#x} slot_word={w2:#x} origin={:?}",
            h as usize,
            crate::state::mint_origin_of(h as usize)
        );
    }
    // gh #600 R95 — THE DOT-RESULT BLOCK FACE (the _sanity_check
    // NoneType*NoneType wall, the R72-era result round-trip class).
    // GROUND TRUTH (live APX_CE_R81_TRACE + APX_CE_R71_TRACE, this
    // round): array_dot's result is a REAL minted tp_new-park block
    // ([r71] tp_new PARK mint=0x833216800 caller_type=0x10a2f4408) with
    // NO CeObject payload — the R71 mint-park face parks the block
    // address in the VALUE's slice_parts, never in the block's payload
    // slot. The FIRST to_value crossing takes the is_heaptype_block
    // R71 HEAPTYPE-CLASS face above (answers the UserClass "numpy.ndarray"
    // AND caches it in block_class_values keyed by THIS block address,
    // value_conv.rs:740). The SECOND crossing of the SAME block (numpy's
    // multiarray getitem band reading the result's data for the abs()
    // compare) declines every earlier arm (not unminted; ob_type is OUR
    // heaptype face so apx_foreign_type_probe is FALSE; mint origin is
    // the tp_new park, not r63_writable_descr) and falls HERE — the
    // payload copy-out on a payload-less block answers None
    // (`payload.as_ref()?` below), value_of_pub turns that into
    // Value::None, and _sanity_check does None * None.
    // FACE: a minted handle carrying an identity-cached block_class_values
    // entry answers THAT cached value here, BEFORE the payload borrow —
    // identity-keyed (the cache entry exists only because a classifier arm
    // minted it on an earlier crossing), no payload borrow, no synthesis.
    // Gate: APX_CE_R95_RESULTBLOCK (default-OFF, A/B-armable).
    if std::env::var_os("APX_CE_R95_RESULTBLOCK").is_some() && crate::state::is_minted(h) {
        if let Some(v) = crate::state::block_class_values()
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .get(&(h as usize))
            .cloned()
        {
            eprintln!(
                "[r95] RESULT-BLOCK h={:#x} origin={:?} -> cached class value (payload-less second crossing)",
                h as usize,
                crate::state::mint_origin_of(h as usize)
            );
            return Some(v);
        }
    }
    let payload: Option<CePayload> = unsafe {
        let o = &*h;
        o.payload.borrow().clone()
    };
    {
        match payload.as_ref()? {
            CePayload::Int(i) => Some(Value::Int(i.clone())),
            CePayload::Float(x) => Some(Value::Float(*x)),
            CePayload::Bool(b) => {
                // T5-RELSGV: the None identity rides the py_none() ADDRESS
                // (the ob_type word is a layout-cell address now, not a
                // CeKind discriminant).
                if h as usize == crate::state::py_none() as usize {
                    Some(Value::None)
                } else {
                    Some(Value::Bool(*b))
                }
            }
            CePayload::Str(s) => Some(Value::Str(PyString::new(s.clone()))),
            CePayload::BytesMarker(b) => Some(Value::Bytes(b.clone())),
            CePayload::SetMarker(st, frozen) => {
                if *frozen {
                    Some(Value::Frozen(st.clone()))
                } else {
                    Some(Value::Set(st.clone()))
                }
            }
            CePayload::Tuple(items) => {
                // G3: a NULL slot is skipped rather than dereferenced (CPython
                // aborts on a NULL vector/tuple slot — recorded divergence);
                // a resolvable slot always survives, so the callee's argc is
                // the one C marshalled.
                // R68: the read guard is already DROPPED here — the nested
                // to_value may re-enter this fn (even on this same handle)
                // without self-contention.
                let vals: Vec<Value> = items.iter().filter_map(|h| to_value(*h)).collect();
                Some(Value::Tuple(Gc::new(Tuple(vals))))
            }
            CePayload::List(items) => {
                let vals: Vec<Value> = items.iter().filter_map(|h| to_value(*h)).collect();
                Some(Value::List(PyList::from_vec(vals)))
            }
            CePayload::Dict(d) => Some(Value::Dict(d.clone())),
            CePayload::Module { name, ns } => {
                let m = ap_obj::PyObject::new(ap_obj::ObjKind::Module, name.clone());
                *m.module_ns.lock().unwrap_or_else(|p| p.into_inner()) =
                    Some(std::sync::Arc::new((**ns).clone()));
                Some(Value::Obj(m))
            }
            CePayload::CFunction {
                module,
                name,
                meth_index,
            } => {
                // Round-trips as the dotted marker the runtime dispatches
                // (spike.add_two etc.) — equality by marker name.
                // T5-POISON diagnosis (gh #100): a clobbered payload produced
                // the 560GB String reserve — dump the handle words + registry
                // membership on the suspicious sizes.
                if std::env::var_os("APX_CE_TRACE").is_some()
                    && (module.len() > 128 || name.len() > 128)
                {
                    eprintln!(
                        "[t5pyid] SUSPECT CFunction payload h={:#x} module_len={} name_len={}",
                        h as usize,
                        module.len(),
                        name.len()
                    );
                    let words: Vec<u64> = (0..12)
                        .map(|i| unsafe {
                            std::ptr::read_unaligned((h as usize + i * 8) as *const u64)
                        })
                        .collect();
                    eprintln!(
                        "[t5poison] words(h) = {:?}",
                        words.iter().map(|w| format!("{w:#x}")).collect::<Vec<_>>()
                    );
                    eprintln!(
                        "[t5poison] origin = {:?}",
                        crate::state::mint_origin_of(h as usize)
                    );
                    eprintln!(
                        "[t5poison] reg: minted={} heapinst={} heapblock={} funcrec={} pyfunc={} type_token={} str_block={} spec_ht={}",
                        crate::state::is_minted(h),
                        crate::state::is_heaptype_instance(h),
                        crate::state::is_heaptype_block(h),
                        crate::state::is_funcrec_block(h),
                        crate::exports_pyfunc::is_pyfunc_block(h),
                        crate::state::is_type_token(h),
                        crate::exports_pyfunc::is_pystr_block(h),
                        crate::exports_pyfunc::spec_of_heaptype_block(h).is_some(),
                    );
                    let cell = words.get(1).copied().unwrap_or(0);
                    let names = crate::exports_typelayout::LAYOUT_NAMES;
                    for n in names {
                        if let Some(a) = crate::exports_alias::cell_address(n) {
                            if a as u64 == cell {
                                eprintln!("[t5poison] ob_type cell = {n}");
                            }
                        }
                    }
                }
                // gh #106 (CE-07): a `__pycmethod__` row carries its
                // method-registry INDEX in the marker name
                // (`__pycmethod__.<name>#<idx>`). PyCMethod_New can mint
                // many same-named methods with different callbacks/self
                // objects; the name-only marker made every call dispatch
                // to the FIRST registry row (with a fabricated module
                // self — m_self lost). Non-pycmethod markers keep the
                // exact pre-fix name shape.
                if module == "__pycmethod__" && *meth_index != usize::MAX {
                    return Some(crate::state::marker_for(
                        module,
                        &format!("{name}#{meth_index}"),
                    ));
                }
                Some(crate::state::marker_for(module, name))
            }
            CePayload::Type { spec_index } => {
                let v = crate::slots::class_value_for_spec(*spec_index)?;
                // T5 opaque-__name__: the token's PYTHON face must answer
                // __name__/__qualname__ (typing.py _BaseGenericAlias walks
                // origin.__name__; the torch chain dies exactly there).
                // The token is a REAL class (UserClass); seed the dunder
                // attrs from the spec name's last dot component so the
                // runtime attr walk answers without a per-kind arm.
                if let Some(Value::Obj(io)) = Some(&v) {
                    if io.kind == ap_obj::ObjKind::UserClass {
                        let bare = crate::exports_pyfunc::foreign_type_name(h)
                            .and_then(|full| full.rsplit_once('.').map(|(_, b)| b.to_string()));
                        if let Some(bare) = bare {
                            let _ = io.attrs.lock().unwrap_or_else(|p| p.into_inner()).set(
                                ap_obj::value::interned_key("__name__"),
                                Value::Str(ap_obj::value::PyString::new(bare.clone())),
                            );
                            let _ = io.attrs.lock().unwrap_or_else(|p| p.into_inner()).set(
                                ap_obj::value::interned_key("__qualname__"),
                                Value::Str(ap_obj::value::PyString::new(bare)),
                            );
                        }
                    }
                }
                Some(v)
            }
            CePayload::Instance { class_spec, state } => {
                let t = crate::slots::type_ref_for_spec(*class_spec)?;
                let io = ap_obj::PyObject::new(ap_obj::ObjKind::UserInstance, t.name.clone());
                *(io.type_ref.write().unwrap_or_else(|p| p.into_inner())) =
                    Some(std::sync::Arc::downgrade(&t));
                *(io.class_ref.write().unwrap_or_else(|p| p.into_inner())) = Some(t.clone());
                for (k, v) in state.items() {
                    let _ = io
                        .attrs
                        .lock()
                        .unwrap_or_else(|p| p.into_inner())
                        .set(k.clone(), v.clone());
                }
                Some(Value::Obj(io))
            }
            CePayload::CeInstance {
                class_spec,
                payload_key,
            } => {
                // Leaf 10.04: OUR tp_new-route instance — the runtime-side
                // UserInstance lives in the ce->runtime value map under the
                // payload key (attached by ap-run's ce_bridge at alloc time).
                // G3 (2026-11-28): READ the entry, never remove it. This arm
                // used to call `take_runtime_value`, which REMOVED the
                // mapping, so the SECOND conversion of the same C handle
                // resolved to None: `to_value` answered None, the marshalling
                // arms above dropped the element, and the runtime saw
                // `SystemError: PyObject_GetAttr: NULL object` (or a call with
                // nargs=0 instead of 1). The entry is the instance's identity
                // for the handle's whole lifetime, so `get_runtime_value`
                // (which clones) is the right accessor; identity is preserved
                // because the clone keeps the same Value::Obj.
                if let Some(v) = crate::value_map::get_runtime_value(*payload_key) {
                    return Some(v);
                }
                // No attached value: a handle C minted itself (PyType_GenericAlloc
                // keys a counter, not a live instance Arc). Rebuild against the
                // spec's registered type so the argument still arrives as an
                // object of the right class instead of vanishing from the
                // argument tuple (the G3 arity guarantee).
                let t = crate::slots::type_ref_for_spec(*class_spec)?;
                let io = ap_obj::PyObject::new(ap_obj::ObjKind::UserInstance, t.name.clone());
                *(io.type_ref.write().unwrap_or_else(|p| p.into_inner())) =
                    Some(std::sync::Arc::downgrade(&t));
                *(io.class_ref.write().unwrap_or_else(|p| p.into_inner())) = Some(t.clone());
                Some(Value::Obj(io))
            }
            CePayload::Opaque(v) => Some(Value::Obj(v.clone())),
        }
    }
}

/// Is `h` a bit pattern that can be one of our handles at all?
///
/// G11 (2026-11-28): a C extension may pass any pointer, including NULL and
/// small integers that leaked out of a header field (the G1 abort was a
/// `0x2` handle read out of a tuple handle's ob_refcnt). Every real handle is
/// `Box::into_raw`'d, hence non-null and `align_of::<CeObject>()`-aligned
/// (8); rejecting everything else turns a deref abort into the "no value"
/// answer the callers already map to a Python exception.
///
/// DIVERGENCE: CPython dereferences the pointer and dies (SIGSEGV/SIGBUS).
/// We cannot tell a garbage-but-aligned pointer from a real one (that would
/// need a live-handle registry), so aligned garbage still faults exactly as
/// CPython does — the guarantee here is NULL + misaligned, which is what the
/// C-API surfaces in the tree actually produced.
fn is_plausible_handle(h: crate::state::CeHandle) -> bool {
    let a = h as usize;
    // Power-of-two alignment: the mask form is exact for align_of() and keeps
    // the predicate branch-free for every C entry point that calls it.
    let align_mask = std::mem::align_of::<crate::state::CeObject>() - 1;
    a != 0 && (a & align_mask) == 0
}

/// The runtime-object address behind a handle's Opaque payload (0 when
/// the payload is not an Opaque) — the transient-note key.
fn opaque_payload_addr(h: crate::state::CeHandle) -> usize {
    // T5-CPPFN: the funcrec/str/pystr BLOCK faces are NOT CeObjects — the
    // CeObject deref below would read pybind's cpp_func_rec word (or the
    // str length word) as a payload guard (the gh #63 band discriminators).
    // G1/G5 (bughunt): plus the plausibility gate — a non-handle never derefs.
    // T5-PYIDENT: ALL heaptype blocks (spec-keyed AND the metaclass-route
    // type blocks) are layout-backed PyTypeObjects — +0x10 is tp_name, not
    // a RefCell flag; a deref reads a C-string pointer as payload state.
    if !is_plausible_handle(h)
        || crate::state::is_funcrec_block(h)
        || crate::exports_pyfunc::is_pystr_block(h)
        || crate::exports_pyfunc::is_pyfunc_block(h)
        || crate::exports_pyfunc::is_pymodule_block(h)
        // gh #100: tuple blocks are layout-backed PyTupleObjects — +0x10 is
        // ob_size, never a RefCell flag.
        || crate::exports_pyfunc::is_pytuple_block(h)
        || crate::state::is_heaptype_block(h)
        || crate::exports_pyfunc::spec_of_heaptype_block(h).is_some()
    {
        return 0;
    }
    // SAFETY: caller precondition — h is a live minted ce handle.
    unsafe {
        let o = &*h;
        match o.payload.borrow().as_ref() {
            Some(CePayload::Opaque(v)) => std::sync::Arc::as_ptr(v) as *const u8 as usize,
            _ => 0,
        }
    }
}

/// The instance dict of a CeHandle::Instance (bridges setattr from the
/// runtime side into C-visible state when needed later).
pub fn instance_state(h: crate::state::CeHandle) -> Option<Gc<PyDict>> {
    instance_state_impl(h)
}

/// The deref lives in a private helper (issue #27, same shape as to_value_impl).
fn instance_state_impl(h: crate::state::CeHandle) -> Option<Gc<PyDict>> {
    if !is_plausible_handle(h)
        // T5-PYIDENT: heaptype blocks are layout-backed PyTypeObjects — no
        // CeObject payload; the deref below would read tp_name as a flag.
        || crate::state::is_heaptype_block(h)
    {
        return None;
    }
    // SAFETY: caller precondition — h is a live minted ce handle (the C callers
    // null-check per the apx header contract; handles are Box::into_raw'd and
    // never freed), so the deref is valid; the payload borrow is short.
    unsafe {
        let o = &*h;
        match o.payload.borrow().as_ref()? {
            CePayload::Instance { state, .. } => Some(state.clone()),
            _ => None,
        }
    }
}

/// int payload read (PyLong_AsSsize_t route in the dispatcher).
pub fn as_i64(h: crate::state::CeHandle) -> Option<i64> {
    as_i64_impl(h)
}

/// The deref lives in a private helper (issue #27, same shape as to_value_impl).
fn as_i64_impl(h: crate::state::CeHandle) -> Option<i64> {
    // T5-CPPFN round-3: BLOCK faces (str/pyfunc/module/funcrec) are NOT
    // CeObjects — the deref below would read the caller's data word as a
    // payload guard (the gp18 SIGBUS: add3(1,2,"x") passes a str handle and
    // PyLong_AsLong's error path type_name_of'd it). G1/G5 (bughunt): plus the
    // plausibility gate — a non-handle never derefs.
    if !is_plausible_handle(h)
        || crate::exports_pyfunc::is_pystr_block(h)
        || crate::exports_pyfunc::is_pyfunc_block(h)
        || crate::exports_pyfunc::is_pymodule_block(h)
        || crate::state::is_funcrec_block(h)
        // gh #100: tuple blocks are layout-backed PyTupleObjects — +0x10 is
        // ob_size, never a RefCell flag.
        || crate::exports_pyfunc::is_pytuple_block(h)
        // T5-PYIDENT: heaptype blocks (spec-keyed or metaclass-route) are
        // layout-backed PyTypeObjects — +0x10 is tp_name, never a RefCell flag.
        || crate::state::is_heaptype_block(h)
        || crate::exports_pyfunc::spec_of_heaptype_block(h).is_some()
    {
        return None;
    }
    // SAFETY: caller precondition — h is a live minted ce handle (the C callers
    // null-check per the apx header contract; handles are Box::into_raw'd and
    // never freed), so the deref is valid; the payload borrow is short.
    unsafe {
        let o = &*h;
        match o.payload.borrow().as_ref()? {
            CePayload::Int(i) => i.to_i64(),
            CePayload::Bool(b) => Some(if *b { 1 } else { 0 }),
            _ => None,
        }
    }
}

/// Int::from_i64 shorthand re-export for the FFI layer.
pub fn int_from_i64(n: i64) -> Int {
    Int::from_i64(n)
}
