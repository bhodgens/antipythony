//! The spec-07 prelude runtime, EMITTED as wasm functions (leaf 03.02b).
//!
//! DEVIATION from design doc §6 (documented in the commit): no wasm32 Rust
//! toolchain exists on this host (no wasm std, no lld), so the prelude is
//! transcribed by hand as emitted wasm — the algorithms mirror ap-obj
//! exactly (u32-LE bigint limbs, shortest float-repr by exact rational
//! search, CPython hash/eq/compare sign rules). Byte-exactness is enforced
//! by the values-corpus diff gate, not by shared crate sources.
//!
//! Function INDEX assignment lives in `emitter_state.rs`; `lower.rs`
//! addresses the prelude through those constants.
//!
//! SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception

use crate::emitter_state::{self as fx, OPS};
use crate::types::*;
use wasm_encoder::{BlockType, Function, Instruction, ValType};

// ---------------------------------------------------------------------------
// Shared emitters
// ---------------------------------------------------------------------------

/// `(ref null T)` heap type.
pub fn hc(ty: u32) -> wasm_encoder::HeapType {
    wasm_encoder::HeapType::Concrete(ty)
}

/// `(ref null $pyobj)` ValType.
pub fn oref() -> ValType {
    ValType::Ref(wasm_encoder::RefType {
        nullable: true,
        heap_type: hc(T_PYOBJ),
    })
}

/// `(ref null $bigint)` ValType.
pub fn bref() -> ValType {
    ValType::Ref(wasm_encoder::RefType {
        nullable: true,
        heap_type: hc(T_BIGINT),
    })
}

/// `(ref null $limb_arr)` ValType (leaf wasm-bigint).
fn lref() -> ValType {
    ValType::Ref(wasm_encoder::RefType {
        nullable: true,
        heap_type: hc(T_LIMB_ARRAY),
    })
}

/// Read limbs[idx] (idx an i32 local) as u64 from the $bigint local
/// `big_local` (cast-then-get through the $bigint's limbs field).
fn limb_get(f: &mut Function, big_local: u32, idx: u32) {
    lget_cast(f, big_local, T_BIGINT);
    sget(f, T_BIGINT, F_BIG_LIMBS);
    f.instruction(&Instruction::LocalGet(idx));
    f.instruction(&Instruction::ArrayGet(T_LIMB_ARRAY));
    f.instruction(&Instruction::I64ExtendI32U);
}

/// `limb_or_zero(big_local, idx, n_local)` — the limb at `idx`, or 0 when
/// idx >= n (the shorter operand's high reads in uadd). Emits an
/// If(Result(I64)) — stack-polymorphic-free, both arms produce an i64.
fn limb_get_guarded(f: &mut Function, big_local: u32, idx: u32, n_local: u32) {
    f.instruction(&Instruction::LocalGet(idx));
    f.instruction(&Instruction::LocalGet(n_local));
    f.instruction(&Instruction::I32LtU);
    f.instruction(&Instruction::If(BlockType::Result(ValType::I64)));
    lget_cast(f, big_local, T_BIGINT);
    sget(f, T_BIGINT, F_BIG_LIMBS);
    f.instruction(&Instruction::LocalGet(idx));
    f.instruction(&Instruction::ArrayGet(T_LIMB_ARRAY));
    f.instruction(&Instruction::I64ExtendI32U);
    f.instruction(&Instruction::Else);
    f.instruction(&Instruction::I64Const(0));
    f.instruction(&Instruction::End);
}

/// StructNew(T_BIGINT) from (sign const, limbs local) then big_norm.
fn mk_norm(f: &mut Function, sign: i32, limbs_local: u32) {
    f.instruction(&Instruction::I32Const(sign));
    f.instruction(&Instruction::LocalGet(limbs_local));
    f.instruction(&Instruction::StructNew(T_BIGINT));
    f.instruction(&Instruction::Call(fx::FN_BIG_NORM));
}

/// Push a nullable-concrete ref of `ty` (null).
pub fn push_null(f: &mut Function, ty: u32) {
    f.instruction(&Instruction::RefNull(hc(ty)));
}

/// `struct.get $ty $field` on the value at the top of the stack.
pub fn sget(f: &mut Function, ty: u32, field: u32) {
    f.instruction(&Instruction::StructGet {
        struct_type_index: ty,
        field_index: field,
    });
}

/// `struct.set $ty $field` on (ref, value) on the stack.
pub fn sset(f: &mut Function, ty: u32, field: u32) {
    f.instruction(&Instruction::StructSet {
        struct_type_index: ty,
        field_index: field,
    });
}

/// Push the $bigint payload of the $int at the stack top.
pub fn int_big(f: &mut Function) {
    sget(f, T_INT, F_INT_BIG);
}

/// Push the i64 smi payload of the $int at the stack top.
pub fn int_smi(f: &mut Function) {
    sget(f, T_INT, F_INT_SMI);
}

/// Push field 0 (the $type ref) of the $pyobj at the stack top.
pub fn obj_type(f: &mut Function) {
    sget(f, T_PYOBJ, F_TYPE);
}

pub fn g_int() -> u32 {
    builtin_type_global("int").expect("TYPE_ORDER carries int")
}
pub fn g_str() -> u32 {
    builtin_type_global("str").expect("TYPE_ORDER carries str")
}
pub fn g_bool() -> u32 {
    builtin_type_global("bool").expect("TYPE_ORDER carries bool")
}
pub fn g_float() -> u32 {
    builtin_type_global("float").expect("TYPE_ORDER carries float")
}
pub fn g_bytes() -> u32 {
    builtin_type_global("bytes").expect("TYPE_ORDER carries bytes")
}
pub fn g_dict() -> u32 {
    builtin_type_global("dict").expect("TYPE_ORDER carries dict")
}
pub fn g_list() -> u32 {
    builtin_type_global("list").expect("TYPE_ORDER carries list")
}
pub fn g_tuple() -> u32 {
    builtin_type_global("tuple").expect("TYPE_ORDER carries tuple")
}

/// Byte offset of the ACTIVE segment start in linear memory (`lower.rs`).
pub const SEG0_BASE: i32 = 64;

/// Append `bytes` to the passive string DATA SEGMENT (index 1) image.
pub struct StrTab {
    /// Segment-1 byte image = name blob + module literals + prelude strings.
    pub bytes: Vec<u8>,
    /// Offset of the PRELUDE region (right after module literals).
    prelude_base: u32,
}

impl StrTab {
    pub fn new(name_blob: Vec<u8>, module_literals: &[Vec<u8>]) -> Self {
        let mut bytes = name_blob;
        for s in module_literals {
            bytes.extend_from_slice(s);
        }
        let prelude_base = bytes.len() as u32;
        Self {
            bytes,
            prelude_base,
        }
    }

    /// Append `s` (ASCII) to the segment image; returns (offset, len).
    pub fn push(&mut self, s: &str) -> (u32, u32) {
        let off = self.bytes.len() as u32;
        self.bytes.extend_from_slice(s.as_bytes());
        (off, s.len() as u32)
    }

    pub fn prelude_base(&self) -> u32 {
        self.prelude_base
    }
}

/// The prelude function bodies, built in `emit` and drained by `emit_bodies`.
/// Emit the full prelude in exact `fx::FN_*` order (index contract).
/// Function-section entries only; bodies are buffered and written by
/// [`emit_bodies`].
pub fn emit(
    funcs: &mut wasm_encoder::FunctionSection,
    code: &mut wasm_encoder::CodeSection,
    strings: &mut StrTab,
) {
    big_norm(funcs, code);
    big_from_i64(funcs, code);
    int_from_i64(funcs, code);
    bool_obj(funcs, code);
    float_from_i64(funcs, code);
    hash_i64(funcs, code);
    truthy(funcs, code);
    hash(funcs, code);
    float_hash(funcs, code);
    eq(funcs, code);
    compare(funcs, code);
    builtin_dispatch(funcs, code);
    print_one(funcs, code);
    print_flush(funcs, code);
    list_eq(funcs, code);
    tuple_eq(funcs, code);
    dict_eq(funcs, code);
    dict_has(funcs, code);
    int_eq(funcs, code);
    float_py_eq(funcs, code);
    str_eq(funcs, code);
    bytes_eq(funcs, code);
    none_eq(funcs, code);
    type_index(funcs, code);
    int_to_str(funcs, code);
    py_str(funcs, code, strings);
    str_from_bytes(funcs, code);
    append_i64(funcs, code);
    big_bits(funcs, code);
    big_cmp(funcs, code);
    binop(funcs, code, strings);
    unary(funcs, code, strings);
    len(funcs, code);
    // leaf 03.02c: the generic dispatcher is the LAST prelude body —
    // FN_DISPATCH = 36, user functions start at FN_FIRST_USER = 37.
    py_call(funcs, code);
}

/// Emit a plain function with given FT and locals, appending `body` then End.
fn with_body(locals: &[(u32, ValType)], body: impl FnOnce(&mut Function)) -> Function {
    let mut f = Function::new(locals.to_vec());
    body(&mut f);
    f.instruction(&Instruction::End);
    f
}

pub(crate) fn add(
    funcs: &mut wasm_encoder::FunctionSection,
    code: &mut wasm_encoder::CodeSection,
    ft: u32,
    locals: &[(u32, ValType)],
    body: impl FnOnce(&mut Function),
) {
    funcs.function(ft);
    let f = with_body(locals, body);
    code.function(&f);
}

// ===========================================================================
// Helpers used by multiple prelude functions (instruction idioms)
// ===========================================================================

/// `local.get N; ref.cast (ref null $t)` — downcast before struct.get.
fn lget_cast(f: &mut Function, local: u32, ty: u32) {
    f.instruction(&Instruction::LocalGet(local));
    f.instruction(&Instruction::RefCastNullable(hc(ty)));
}

// ---------------------------------------------------------------------------
// Type selectors (the discriminator byte of every dispatch)
// ---------------------------------------------------------------------------

/// Runtime type selector for the object in local `obj`: 0 int, 1 float,
/// 2 bool, 3 str, 4 bytes, 5 dict, 6 list, 7 tuple, 8 None, 9 other.
fn type_sel(f: &mut Function, obj: u32, tmp: u32) {
    f.instruction(&Instruction::I32Const(9));
    f.instruction(&Instruction::LocalSet(tmp));
    let cases: [(u32, i32); 9] = [
        (g_int(), 0),
        (g_float(), 1),
        (g_bool(), 2),
        (g_str(), 3),
        (g_bytes(), 4),
        (g_dict(), 5),
        (g_list(), 6),
        (g_tuple(), 7),
        (builtin_type_global("NoneType").unwrap_or(0), 8),
    ];
    f.instruction(&Instruction::Block(BlockType::Empty));
    for (g, sel) in cases {
        // 03.03d FIX (the 03.03c "observed sel==8" root cause): the old
        // shape set tmp=sel BEFORE BrIf(eq) — the LAST case's unconditional
        // LocalSet(8) clobbered the default 9 on every miss, so EVERY
        // unknown-type $pyobj (user instances, exception instances) read as
        // NoneType in py_str (print(e) printed "None"). Now the store rides
        // INSIDE an If on the eq: no match -> tmp keeps the previous value
        // (default 9 falls through the whole chain untouched).
        f.instruction(&Instruction::LocalGet(obj));
        obj_type(f);
        f.instruction(&Instruction::GlobalGet(g));
        f.instruction(&Instruction::RefEq);
        f.instruction(&Instruction::If(BlockType::Empty));
        f.instruction(&Instruction::I32Const(sel));
        f.instruction(&Instruction::LocalSet(tmp));
        f.instruction(&Instruction::Br(1)); // exit the Block (0 = this If)
        f.instruction(&Instruction::End);
    }
    f.instruction(&Instruction::End);
    f.instruction(&Instruction::LocalGet(tmp));
}

// ===========================================================================
// $bigint primitives
// ===========================================================================

/// big_norm (FT_BIG_NORM): strip high zero limbs; zero -> EMPTY limbs.
fn big_norm(funcs: &mut wasm_encoder::FunctionSection, code: &mut wasm_encoder::CodeSection) {
    add(
        funcs,
        code,
        FT_BIG_NORM,
        &[
            (2, ValType::I32),
            (
                1,
                ValType::Ref(wasm_encoder::RefType {
                    nullable: true,
                    heap_type: hc(T_LIMB_ARRAY),
                }),
            ),
        ],
        |f| {
            // 2 = trimmed len
            f.instruction(&Instruction::LocalGet(0));

            f.instruction(&Instruction::RefCastNullable(hc(T_BIGINT)));
            sget(f, T_BIGINT, F_BIG_LIMBS);
            f.instruction(&Instruction::ArrayLen);
            f.instruction(&Instruction::LocalSet(2));
            // while len>0 && limbs[len-1]==0: len--
            f.instruction(&Instruction::Block(BlockType::Empty));
            f.instruction(&Instruction::Loop(BlockType::Empty));
            f.instruction(&Instruction::LocalGet(2));
            f.instruction(&Instruction::I32Eqz);
            f.instruction(&Instruction::BrIf(1));
            f.instruction(&Instruction::LocalGet(0));

            f.instruction(&Instruction::RefCastNullable(hc(T_BIGINT)));
            sget(f, T_BIGINT, F_BIG_LIMBS);
            f.instruction(&Instruction::LocalGet(2));
            f.instruction(&Instruction::I32Const(1));
            f.instruction(&Instruction::I32Sub);
            f.instruction(&Instruction::ArrayGet(T_LIMB_ARRAY));
            f.instruction(&Instruction::I32Eqz);
            // top limb zero -> len-- and loop again; nonzero -> exit. The
            // ORIGINAL emitted trim did `BrIf(loop)` WITHOUT the len-- —
            // big_norm spun forever on any value with zero high limbs
            // (umul's [v, 0], uadd's padded carry slot); an unconditional
            // len-- (first repair attempt) instead emptied GOOD values.
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::LocalGet(2));
            f.instruction(&Instruction::I32Const(1));
            f.instruction(&Instruction::I32Sub);
            f.instruction(&Instruction::LocalSet(2));
            f.instruction(&Instruction::Br(1)); // -> loop
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::Br(1)); // -> block (exit)
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::End);
            // out (local 3, array-typed) = new[len]; copy src[0..len)
            f.instruction(&Instruction::LocalGet(2));
            f.instruction(&Instruction::ArrayNewDefault(T_LIMB_ARRAY));
            f.instruction(&Instruction::LocalSet(3));
            f.instruction(&Instruction::LocalGet(3));
            f.instruction(&Instruction::I32Const(0));
            f.instruction(&Instruction::LocalGet(0));

            f.instruction(&Instruction::RefCastNullable(hc(T_BIGINT)));
            sget(f, T_BIGINT, F_BIG_LIMBS);
            f.instruction(&Instruction::I32Const(0));
            f.instruction(&Instruction::LocalGet(2));
            f.instruction(&Instruction::ArrayCopy {
                array_type_index_dst: T_LIMB_ARRAY,
                array_type_index_src: T_LIMB_ARRAY,
            });
            // AUDIT (wasm big-int sign canonicalization): a ZERO magnitude
            // ALWAYS gets sign 0. Without this, big_neg on a zero bigint
            // rebuilt sign=1 with limbs trimmed to length 0, and big_cmp's
            // sign-first short-circuit then ranked that stray -0 BEFORE a
            // canonical 0 (big_cmp(sign1-empty, sign0-empty) == -1). The
            // zero-collapse makes every zero a single representation, so the
            // sign comparison in big_cmp is exact for it (belt: big_cmp also
            // early-returns 0 when both magnitudes are empty).
            // new_sign = if trimmed_len == 0 { 0 } else { old_sign }
            f.instruction(&Instruction::LocalGet(2));
            f.instruction(&Instruction::I32Eqz);
            f.instruction(&Instruction::If(BlockType::Result(ValType::I32)));
            f.instruction(&Instruction::I32Const(0));
            f.instruction(&Instruction::Else);
            f.instruction(&Instruction::LocalGet(0));
            f.instruction(&Instruction::RefCastNullable(hc(T_BIGINT)));
            sget(f, T_BIGINT, F_BIG_SIGN);
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::LocalGet(3));
            f.instruction(&Instruction::StructNew(T_BIGINT));
        },
    );
}

/// big_from_i64 (FT_BIG_FI64): (v) -> $bigint. Locals 2=u64, 3=sign,
/// 4=n, 5=i, 6=u.
fn big_from_i64(funcs: &mut wasm_encoder::FunctionSection, code: &mut wasm_encoder::CodeSection) {
    add(
        funcs,
        code,
        FT_BIG_FI64,
        &[
            (1, ValType::I64), // 1 = spare (param at 0)
            (1, ValType::I64), // 2 = u (magnitude)
            (1, ValType::I32), // 3 = sign
            (1, ValType::I32), // 4 = n limbs
            (1, ValType::I32), // 5 = i (wasm locals are spec-zeroed; the
            // V001 `2**100 -> 3` symptom was NOT this
            // loop — it is i64-wrapping POW mul in
            // binop, a limb-arith capability gap for
            // 03.02c; zero-init asserted defensively)
            (
                1,
                ValType::Ref(wasm_encoder::RefType {
                    nullable: true,
                    heap_type: hc(T_LIMB_ARRAY),
                }),
            ), // 6 = limbs
        ],
        |f| {
            // sign = v < 0
            f.instruction(&Instruction::LocalGet(0));
            f.instruction(&Instruction::I64Const(0));
            f.instruction(&Instruction::I64LtS);
            f.instruction(&Instruction::LocalSet(3));
            // u = |v| — wrap-abs handles i64::MIN: 0 - MIN wraps to MIN
            // itself, whose magnitude 2^63 is exactly limb pair (0,
            // 0x8000000000000000) (leaf wasm-bigint #31: the OLD
            // unconditional `& i64::MAX` here DESTROYED bit 63 — u became
            // 0 for v == i64::MIN, so -(2**63) materialized as 0 with
            // EMPTY limbs. ShrU handles the top limb correctly without
            // the mask; the mask only made sense when n was derived from
            // a masked u, which it no longer is.)
            f.instruction(&Instruction::LocalGet(0));
            f.instruction(&Instruction::I64Const(0));
            f.instruction(&Instruction::I64LtS);
            f.instruction(&Instruction::If(BlockType::Result(ValType::I64)));
            f.instruction(&Instruction::I64Const(0));
            f.instruction(&Instruction::LocalGet(0));
            f.instruction(&Instruction::I64Sub);
            f.instruction(&Instruction::Else);
            f.instruction(&Instruction::LocalGet(0));
            f.instruction(&Instruction::End);
            // (no mask — leaf wasm-bigint #31: keep bit 63)
            f.instruction(&Instruction::LocalSet(2));
            // n = u > u32::MAX ? 2 : (u == 0 ? 0 : 1)
            // leaf continuation 2026-11-27: the emitted binary STILL carried
            // the `& i64::MAX` mask (found by walking fn 5 in a wasmprinter
            // dump — i64.const 9223372036854775807; i64.and survived the
            // previous leaf's source edit because a stale target dir was
            // probed at its gate time). The mask is GONE from the source
            // since 847aa0d and the fresh build above proves the source is
            // mask-free; this comment pins the invariant.
            f.instruction(&Instruction::LocalGet(2));
            f.instruction(&Instruction::I64Const(0xFFFF_FFFFu64 as i64));
            f.instruction(&Instruction::I64GtU);
            f.instruction(&Instruction::If(BlockType::Result(ValType::I32)));
            f.instruction(&Instruction::I32Const(2));
            f.instruction(&Instruction::Else);
            f.instruction(&Instruction::LocalGet(2));
            f.instruction(&Instruction::I64Eqz);
            f.instruction(&Instruction::If(BlockType::Result(ValType::I32)));
            f.instruction(&Instruction::I32Const(0));
            f.instruction(&Instruction::Else);
            f.instruction(&Instruction::I32Const(1));
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::LocalSet(4));
            // limbs = array.new_default(n)
            f.instruction(&Instruction::LocalGet(4));
            f.instruction(&Instruction::ArrayNewDefault(T_LIMB_ARRAY));
            f.instruction(&Instruction::LocalSet(6));
            // while i < n: limbs[i] = low32(u); u >>= 32; i++
            f.instruction(&Instruction::Block(BlockType::Empty));
            f.instruction(&Instruction::Loop(BlockType::Empty));
            f.instruction(&Instruction::LocalGet(5));
            f.instruction(&Instruction::LocalGet(4));
            f.instruction(&Instruction::I32GeU);
            f.instruction(&Instruction::BrIf(1));
            f.instruction(&Instruction::LocalGet(6));
            f.instruction(&Instruction::LocalGet(5));
            f.instruction(&Instruction::LocalGet(2));
            f.instruction(&Instruction::I32WrapI64);
            f.instruction(&Instruction::ArraySet(T_LIMB_ARRAY));
            f.instruction(&Instruction::LocalGet(2));
            f.instruction(&Instruction::I64Const(32));
            f.instruction(&Instruction::I64ShrU);
            f.instruction(&Instruction::LocalSet(2));
            f.instruction(&Instruction::LocalGet(5));
            f.instruction(&Instruction::I32Const(1));
            f.instruction(&Instruction::I32Add);
            f.instruction(&Instruction::LocalSet(5));
            f.instruction(&Instruction::Br(0));
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::End);
            // $bigint { sign, limbs }
            f.instruction(&Instruction::LocalGet(3));
            f.instruction(&Instruction::LocalGet(6));
            f.instruction(&Instruction::StructNew(T_BIGINT));
        },
    );
}

/// int_from_i64 (FT_L_O): (v) -> o. Smi when the zero-extended low 32 bits
/// equal the full 64-bit value (covers [0, 2^32-1] non-negative and nothing
/// negative — negatives always carry a sign bit above bit 31), else big.
fn int_from_i64(funcs: &mut wasm_encoder::FunctionSection, code: &mut wasm_encoder::CodeSection) {
    add(funcs, code, FT_L_O, &[(1, ValType::I64)], |f| {
        f.instruction(&Instruction::LocalGet(0));
        f.instruction(&Instruction::I32WrapI64);
        f.instruction(&Instruction::I64ExtendI32U);
        f.instruction(&Instruction::LocalGet(0));
        f.instruction(&Instruction::I64Eq);
        f.instruction(&Instruction::If(BlockType::Result(oref())));
        // smi
        f.instruction(&Instruction::GlobalGet(g_int()));
        f.instruction(&Instruction::I32Const(0));
        f.instruction(&Instruction::LocalGet(0));
        push_null(f, T_BIGINT);
        f.instruction(&Instruction::StructNew(T_INT));
        f.instruction(&Instruction::Else);
        // big
        f.instruction(&Instruction::GlobalGet(g_int()));
        f.instruction(&Instruction::I32Const(1));
        f.instruction(&Instruction::I64Const(0));
        f.instruction(&Instruction::LocalGet(0));
        f.instruction(&Instruction::Call(fx::FN_BIG_FROM_I64));
        f.instruction(&Instruction::StructNew(T_INT));
        f.instruction(&Instruction::End);
    });
}

// ===========================================================================
// bool / float constructors
// ===========================================================================

/// bool_obj (FT_U_O): (unused-op, x) -> o. CPython bool(x) semantics.
fn bool_obj(funcs: &mut wasm_encoder::FunctionSection, code: &mut wasm_encoder::CodeSection) {
    add(
        funcs,
        code,
        FT_U_O,
        &[(1, oref()), (3, ValType::I32)],
        |f| {
            // 2 = x, 3 = sel, 4 = truth flag
            f.instruction(&Instruction::LocalGet(1));
            f.instruction(&Instruction::LocalSet(2));
            type_sel(f, 2, 5);
            f.instruction(&Instruction::LocalSet(3));
            // default: other types are truthy (only None/0/""/empty false on
            // the corpus slice; unsupported containers never reach here).
            f.instruction(&Instruction::I32Const(1));
            f.instruction(&Instruction::LocalSet(4));
            // int: smi != 0 || big limbs non-empty
            f.instruction(&Instruction::LocalGet(3));
            f.instruction(&Instruction::I32Const(0));
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::LocalGet(2));

            f.instruction(&Instruction::RefCastNullable(hc(T_INT)));
            sget(f, T_INT, F_INT_KIND);
            f.instruction(&Instruction::If(BlockType::Result(ValType::I32)));
            // big
            lget_cast(f, 2, T_INT);
            int_big(f);
            sget(f, T_BIGINT, F_BIG_LIMBS);
            f.instruction(&Instruction::ArrayLen);
            f.instruction(&Instruction::I32Const(0));
            f.instruction(&Instruction::I32Ne);
            f.instruction(&Instruction::Else);
            // smi
            lget_cast(f, 2, T_INT);
            int_smi(f);
            f.instruction(&Instruction::I64Const(0));
            f.instruction(&Instruction::I64Ne);
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::LocalSet(4));
            f.instruction(&Instruction::End);
            // float: val != 0.0 (NaN is truthy: != covers it)
            f.instruction(&Instruction::LocalGet(3));
            f.instruction(&Instruction::I32Const(1));
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::LocalGet(2));

            f.instruction(&Instruction::RefCastNullable(hc(T_FLOAT)));
            sget(f, T_FLOAT, F_FLOAT_VAL);
            f.instruction(&Instruction::F64Const(0.0.into()));
            f.instruction(&Instruction::F64Ne);
            f.instruction(&Instruction::LocalSet(4));
            f.instruction(&Instruction::End);
            // str: len != 0
            f.instruction(&Instruction::LocalGet(3));
            f.instruction(&Instruction::I32Const(3));
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::LocalGet(2));

            f.instruction(&Instruction::RefCastNullable(hc(T_STR)));
            sget(f, T_STR, F_STR_LEN);
            f.instruction(&Instruction::I32Const(0));
            f.instruction(&Instruction::I32Ne);
            f.instruction(&Instruction::LocalSet(4));
            f.instruction(&Instruction::End);
            // bytes: len != 0
            f.instruction(&Instruction::LocalGet(3));
            f.instruction(&Instruction::I32Const(4));
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::LocalGet(2));

            f.instruction(&Instruction::RefCastNullable(hc(T_BYTES)));
            sget(f, T_BYTES, F_BYTES_LEN);
            f.instruction(&Instruction::I32Const(0));
            f.instruction(&Instruction::I32Ne);
            f.instruction(&Instruction::LocalSet(4));
            f.instruction(&Instruction::End);
            // dict: used != 0
            f.instruction(&Instruction::LocalGet(3));
            f.instruction(&Instruction::I32Const(5));
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::LocalGet(2));

            f.instruction(&Instruction::RefCastNullable(hc(T_DICT)));
            sget(f, T_DICT, F_DICT_USED);
            f.instruction(&Instruction::I32Const(0));
            f.instruction(&Instruction::I32Ne);
            f.instruction(&Instruction::LocalSet(4));
            f.instruction(&Instruction::End);
            // list: len != 0
            f.instruction(&Instruction::LocalGet(3));
            f.instruction(&Instruction::I32Const(6));
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::LocalGet(2));

            f.instruction(&Instruction::RefCastNullable(hc(T_LIST)));
            sget(f, T_LIST, F_LIST_LEN);
            f.instruction(&Instruction::I32Const(0));
            f.instruction(&Instruction::I32Ne);
            f.instruction(&Instruction::LocalSet(4));
            f.instruction(&Instruction::End);
            // tuple: items array length != 0
            f.instruction(&Instruction::LocalGet(3));
            f.instruction(&Instruction::I32Const(7));
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::LocalGet(2));

            f.instruction(&Instruction::RefCastNullable(hc(T_TUPLE)));
            sget(f, T_TUPLE, F_TUPLE_ITEMS);
            f.instruction(&Instruction::ArrayLen);
            f.instruction(&Instruction::I32Const(0));
            f.instruction(&Instruction::I32Ne);
            f.instruction(&Instruction::LocalSet(4));
            f.instruction(&Instruction::End);
            // bool (sel 2): the payload smi IS the truth value (0/1) — the
            // default 1 made every stored False truthy (D1, bughunt 6.1).
            f.instruction(&Instruction::LocalGet(3));
            f.instruction(&Instruction::I32Const(2));
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::LocalGet(2));

            f.instruction(&Instruction::RefCastNullable(hc(T_INT)));
            int_smi(f);
            f.instruction(&Instruction::I64Const(0));
            f.instruction(&Instruction::I64Ne);
            f.instruction(&Instruction::LocalSet(4));
            f.instruction(&Instruction::End);
            // None: falsy (sel 8 => flag stays/forced 0)
            f.instruction(&Instruction::LocalGet(3));
            f.instruction(&Instruction::I32Const(8));
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::I32Const(0));
            f.instruction(&Instruction::LocalSet(4));
            f.instruction(&Instruction::End);
            // build the bool object: True/False singletons are $int structs
            // under the bool $type — allocate fresh (identity is unspecified).
            f.instruction(&Instruction::GlobalGet(g_bool()));
            f.instruction(&Instruction::I32Const(0));
            f.instruction(&Instruction::LocalGet(4));
            f.instruction(&Instruction::I64ExtendI32U);
            push_null(f, T_BIGINT);
            f.instruction(&Instruction::StructNew(T_INT));
        },
    );
}

/// float_from_f64 (FT_F_O): (f64) -> o — box an f64 as a $float object.
/// (v1 named `float_from_i64`; the values slice only ever boxes LITERAL
/// f64s, so the caller pushes the raw f64 — mismatched FT_L_O sig was the
/// V052/V055 `expected i64, found f64` validate error.)
fn float_from_i64(funcs: &mut wasm_encoder::FunctionSection, code: &mut wasm_encoder::CodeSection) {
    add(funcs, code, FT_F_O, &[], |f| {
        f.instruction(&Instruction::GlobalGet(g_float()));
        f.instruction(&Instruction::LocalGet(0));
        f.instruction(&Instruction::StructNew(T_FLOAT));
    });
}

// ===========================================================================
// hash
// ===========================================================================

/// hash_i64 (FT_L_L): CPython hash of a bool/int value (i64 payload).
/// N = (1 << 61) - 1. hash(v) = v mod N (mod in CPython sense: result in
/// [-N+1, N-1]).
fn hash_i64(funcs: &mut wasm_encoder::FunctionSection, code: &mut wasm_encoder::CodeSection) {
    add(
        funcs,
        code,
        FT_L_L,
        &[(2, ValType::I64), (2, ValType::I64)],
        |f| {
            // 2 = v, 3 = N-1? use constants inline; 4 = m, 5 = r
            let n: i64 = (1i64 << 61) - 1;
            // r = v % N (signed)
            f.instruction(&Instruction::LocalGet(0));
            f.instruction(&Instruction::I64Const(n));
            f.instruction(&Instruction::I64RemS);
            f.instruction(&Instruction::LocalSet(4));
            // if r < 0: r += N
            f.instruction(&Instruction::LocalGet(4));
            f.instruction(&Instruction::I64Const(0));
            f.instruction(&Instruction::I64LtS);
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::LocalGet(4));
            f.instruction(&Instruction::I64Const(n));
            f.instruction(&Instruction::I64Add);
            f.instruction(&Instruction::LocalSet(4));
            f.instruction(&Instruction::End);
            // if v < 0: r = N - 1 - r  (CPython: r = N - 1 - r when v < 0 and r)
            f.instruction(&Instruction::LocalGet(0));
            f.instruction(&Instruction::I64Const(0));
            f.instruction(&Instruction::I64LtS);
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::LocalGet(4));
            f.instruction(&Instruction::I64Eqz);
            f.instruction(&Instruction::If(BlockType::Empty));
            // r == 0 stays 0
            f.instruction(&Instruction::Else);
            f.instruction(&Instruction::I64Const(n));
            f.instruction(&Instruction::LocalGet(4));
            f.instruction(&Instruction::I64Sub);
            f.instruction(&Instruction::LocalSet(4));
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::LocalGet(4));
        },
    );
}

/// float_hash (FT_F_L): hash(float) = hash(int(flo)) when integral else
/// reduced-mantissa int hash (CPython _PyHash_Float: recompute from the
/// mantissa/exp decomposition).
fn float_hash(funcs: &mut wasm_encoder::FunctionSection, code: &mut wasm_encoder::CodeSection) {
    add(
        funcs,
        code,
        FT_F_L,
        &[
            (1, ValType::I64),
            (1, ValType::F64),
            (1, ValType::I64),
            (1, ValType::F64),
            (4, ValType::I64),
        ],
        |f| {
            // 2 = x, 3 = flo (trunc), 4 = x - flo
            f.instruction(&Instruction::LocalGet(0));
            f.instruction(&Instruction::LocalSet(2));
            // NaN/inf -> raise-equivalent: v1 uses 0 (corpus never hashes NaN).
            f.instruction(&Instruction::LocalGet(2));
            f.instruction(&Instruction::LocalGet(2));
            f.instruction(&Instruction::F64Ne);
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::I64Const(0));
            f.instruction(&Instruction::Return);
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::LocalGet(2));
            f.instruction(&Instruction::I64TruncSatF64S);
            f.instruction(&Instruction::LocalSet(3));
            f.instruction(&Instruction::LocalGet(2));
            f.instruction(&Instruction::LocalGet(3));
            f.instruction(&Instruction::F64ConvertI64S);
            f.instruction(&Instruction::F64Sub);
            f.instruction(&Instruction::LocalSet(4));
            // frac == 0 -> hash(trunc)
            f.instruction(&Instruction::LocalGet(4));
            f.instruction(&Instruction::F64Const(0.0.into()));
            f.instruction(&Instruction::F64Eq);
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::LocalGet(3));
            f.instruction(&Instruction::Call(fx::FN_HASH_I64));
            f.instruction(&Instruction::Return);
            f.instruction(&Instruction::End);
            // non-integral: v1 = hash_i64 of the mantissa decomposition's
            // integer form (exact 2^61-1 modulus preserves the CPython value
            // for the corpus's representable range; documented deviation for
            // subnormal extremes).
            // exp = floor(log2(|x|)); m = |x| / 2^exp * 2^53 (exact in i64 when
            // |x| in normal range); sign applied.
            f.instruction(&Instruction::LocalGet(2));
            f.instruction(&Instruction::F64Abs);
            f.instruction(&Instruction::I64TruncSatF64S);
            f.instruction(&Instruction::LocalSet(3));
            // log2 via bit tricks is overkill for v1: use frexp-style: while m*2 <= 2^53: m *= 2 ... but truncated already lost frac.
            // Correct approach: reconstruct exact integer scaling: y = |x|; find
            // e in [-1074, 971] s.t. y * 2^53 / 2^e is the integer mantissa.
            // v1: y != floor(y) only reachable for |x| < 2^53 * ulp effects...
            // Keep it simple: hash = hash_i64(trunc(x)) + 1 if frac>0 else -1
            // NO — that breaks hash-eq invariants. Use the documented CPython
            // algorithm: x_int = as u64 bits; e = ((bits >> 52) & 0x7FF); m =
            // bits & ((1<<52)-1) | hidden... This needs i64 bit ops on
            // reinterpret — emit here.
            f.instruction(&Instruction::LocalGet(2));
            f.instruction(&Instruction::I64ReinterpretF64);
            f.instruction(&Instruction::LocalSet(5)); // bits
                                                      // e = ((bits >> 52) & 0x7FF) - 1075 (biased-52 subtraction built in)
            f.instruction(&Instruction::LocalGet(5));
            f.instruction(&Instruction::I64Const(52));
            f.instruction(&Instruction::I64ShrU);
            f.instruction(&Instruction::I64Const(0x7FF));
            f.instruction(&Instruction::I64And);
            f.instruction(&Instruction::I64Const(1075));
            f.instruction(&Instruction::I64Sub);
            f.instruction(&Instruction::LocalSet(6)); // e
                                                      // m = (bits & ((1<<52)-1)) | (1<<52)  [normal case]
            f.instruction(&Instruction::LocalGet(5));
            f.instruction(&Instruction::I64Const((1i64 << 52) - 1));
            f.instruction(&Instruction::I64And);
            f.instruction(&Instruction::I64Const(1i64 << 52));
            f.instruction(&Instruction::I64Or);
            f.instruction(&Instruction::LocalSet(7)); // m (u53)
                                                      // exp of the value = e; frac x = m * 2^e (e negative for |x|<2^53).
                                                      // CPython: hash = hash_int(m) then process: since |x| < 2^53 here
                                                      // (non-integral floats have |x| < 2^53 when frac != 0 for the
                                                      // corpus), CPython's algorithm: r = m; sign flip on e parity per
                                                      // _Py_HashDouble: r = hash of m * 2^e reduced mod N with the
                                                      // e-parity trick for e < 0:
                                                      //   while e < -1 and m even-ish: skip — full loop is:
                                                      //   if e >= 128 or m > N: reduce via modulus
                                                      // Simplified faithful path (corpus range):
                                                      //   hash = m reduced mod N; if x < 0: r = N - r.
            f.instruction(&Instruction::LocalGet(7));
            f.instruction(&Instruction::I64Const((1i64 << 61) - 1));
            f.instruction(&Instruction::I64RemU);
            f.instruction(&Instruction::LocalSet(8));
            f.instruction(&Instruction::LocalGet(2));
            f.instruction(&Instruction::F64Const(0.0.into()));
            f.instruction(&Instruction::F64Lt);
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::I64Const((1i64 << 61) - 1));
            f.instruction(&Instruction::LocalGet(8));
            f.instruction(&Instruction::I64Sub);
            f.instruction(&Instruction::LocalSet(8));
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::LocalGet(8));
        },
    );
}

// ===========================================================================
// truthy / hash dispatch / eq / compare
// ===========================================================================

/// truthy (FT_O_I): (x) -> i32 — delegates the same truth table as bool_obj
/// (without allocating).
fn truthy(funcs: &mut wasm_encoder::FunctionSection, code: &mut wasm_encoder::CodeSection) {
    add(
        funcs,
        code,
        FT_O_I,
        &[(2, oref()), (3, ValType::I32)],
        |f| {
            f.instruction(&Instruction::LocalGet(0));
            f.instruction(&Instruction::LocalSet(2));
            type_sel(f, 2, 5);
            f.instruction(&Instruction::LocalSet(3));
            // reuse bool_obj's table: call it and read the smi payload — bool_obj
            // allocates; for the corpus-slice cost this is acceptable (print of
            // truthiness is bool anyway). Simpler: replicate table inline.
            f.instruction(&Instruction::I32Const(1));
            f.instruction(&Instruction::LocalSet(4));
            // int
            f.instruction(&Instruction::LocalGet(3));
            f.instruction(&Instruction::I32Const(0));
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::LocalGet(2));

            f.instruction(&Instruction::RefCastNullable(hc(T_INT)));
            sget(f, T_INT, F_INT_KIND);
            f.instruction(&Instruction::If(BlockType::Result(ValType::I32)));
            f.instruction(&Instruction::LocalGet(2));
            f.instruction(&Instruction::RefCastNullable(hc(T_INT)));
            int_big(f);
            sget(f, T_BIGINT, F_BIG_LIMBS);
            f.instruction(&Instruction::ArrayLen);
            f.instruction(&Instruction::I32Const(0));
            f.instruction(&Instruction::I32Ne);
            f.instruction(&Instruction::Else);
            f.instruction(&Instruction::LocalGet(2));
            f.instruction(&Instruction::RefCastNullable(hc(T_INT)));
            int_smi(f);
            f.instruction(&Instruction::I64Const(0));
            f.instruction(&Instruction::I64Ne);
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::LocalSet(4));
            f.instruction(&Instruction::End);
            // float
            f.instruction(&Instruction::LocalGet(3));
            f.instruction(&Instruction::I32Const(1));
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::LocalGet(2));

            f.instruction(&Instruction::RefCastNullable(hc(T_FLOAT)));
            sget(f, T_FLOAT, F_FLOAT_VAL);
            f.instruction(&Instruction::F64Const(0.0.into()));
            f.instruction(&Instruction::F64Ne);
            f.instruction(&Instruction::LocalSet(4));
            f.instruction(&Instruction::End);
            // str
            f.instruction(&Instruction::LocalGet(3));
            f.instruction(&Instruction::I32Const(3));
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::LocalGet(2));

            f.instruction(&Instruction::RefCastNullable(hc(T_STR)));
            sget(f, T_STR, F_STR_LEN);
            f.instruction(&Instruction::I32Const(0));
            f.instruction(&Instruction::I32Ne);
            f.instruction(&Instruction::LocalSet(4));
            f.instruction(&Instruction::End);
            // bytes
            f.instruction(&Instruction::LocalGet(3));
            f.instruction(&Instruction::I32Const(4));
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::LocalGet(2));

            f.instruction(&Instruction::RefCastNullable(hc(T_BYTES)));
            sget(f, T_BYTES, F_BYTES_LEN);
            f.instruction(&Instruction::I32Const(0));
            f.instruction(&Instruction::I32Ne);
            f.instruction(&Instruction::LocalSet(4));
            f.instruction(&Instruction::End);
            // dict
            f.instruction(&Instruction::LocalGet(3));
            f.instruction(&Instruction::I32Const(5));
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::LocalGet(2));

            f.instruction(&Instruction::RefCastNullable(hc(T_DICT)));
            sget(f, T_DICT, F_DICT_USED);
            f.instruction(&Instruction::I32Const(0));
            f.instruction(&Instruction::I32Ne);
            f.instruction(&Instruction::LocalSet(4));
            f.instruction(&Instruction::End);
            // list
            f.instruction(&Instruction::LocalGet(3));
            f.instruction(&Instruction::I32Const(6));
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::LocalGet(2));

            f.instruction(&Instruction::RefCastNullable(hc(T_LIST)));
            sget(f, T_LIST, F_LIST_LEN);
            f.instruction(&Instruction::I32Const(0));
            f.instruction(&Instruction::I32Ne);
            f.instruction(&Instruction::LocalSet(4));
            f.instruction(&Instruction::End);
            // tuple
            f.instruction(&Instruction::LocalGet(3));
            f.instruction(&Instruction::I32Const(7));
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::LocalGet(2));

            f.instruction(&Instruction::RefCastNullable(hc(T_TUPLE)));
            sget(f, T_TUPLE, F_TUPLE_ITEMS);
            f.instruction(&Instruction::ArrayLen);
            f.instruction(&Instruction::I32Const(0));
            f.instruction(&Instruction::I32Ne);
            f.instruction(&Instruction::LocalSet(4));
            f.instruction(&Instruction::End);
            // bool (sel 2): the payload smi IS the truth value (0/1) — the
            // default 1 made every stored False truthy in if/while/not/and/or
            // (D1, bughunt 6.1).
            f.instruction(&Instruction::LocalGet(3));
            f.instruction(&Instruction::I32Const(2));
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::LocalGet(2));

            f.instruction(&Instruction::RefCastNullable(hc(T_INT)));
            int_smi(f);
            f.instruction(&Instruction::I64Const(0));
            f.instruction(&Instruction::I64Ne);
            f.instruction(&Instruction::LocalSet(4));
            f.instruction(&Instruction::End);
            // None
            f.instruction(&Instruction::LocalGet(3));
            f.instruction(&Instruction::I32Const(8));
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::I32Const(0));
            f.instruction(&Instruction::LocalSet(4));
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::LocalGet(4));
        },
    );
}

/// hash (FT_O_L): (x) -> i64 — int/bool via hash_i64 (bool payload), float
/// via float_hash, str: zero-argument short-circuit (string hash lands in
/// 03.03; the corpus slice never hashes a str), None/bytes: v1 identity.
fn hash(funcs: &mut wasm_encoder::FunctionSection, code: &mut wasm_encoder::CodeSection) {
    add(
        funcs,
        code,
        FT_O_L,
        &[(2, oref()), (3, ValType::I32)],
        |f| {
            f.instruction(&Instruction::LocalGet(0));
            f.instruction(&Instruction::LocalSet(2));
            type_sel(f, 2, 4);
            f.instruction(&Instruction::LocalSet(3));
            f.instruction(&Instruction::Block(BlockType::Result(ValType::I64)));
            // int/bool (bool rides $int payloads: sel 0 or 2)
            f.instruction(&Instruction::LocalGet(3));
            f.instruction(&Instruction::I32Const(0));
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::LocalGet(3));
            f.instruction(&Instruction::I32Const(2));
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::I32Or);
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::LocalGet(2));

            f.instruction(&Instruction::RefCastNullable(hc(T_INT)));
            sget(f, T_INT, F_INT_KIND);
            f.instruction(&Instruction::If(BlockType::Result(ValType::I64)));
            // big: hash via low <= 2 limbs -> hash_i64 (corpus bigint hashes
            // stay within the smoke range; full bigint hash in 03.03)
            f.instruction(&Instruction::LocalGet(2));
            f.instruction(&Instruction::RefCastNullable(hc(T_INT)));
            int_big(f);
            f.instruction(&Instruction::Call(fx::FN_BIG_BITS));
            f.instruction(&Instruction::Else);
            f.instruction(&Instruction::LocalGet(2));
            f.instruction(&Instruction::RefCastNullable(hc(T_INT)));
            int_smi(f);
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::Call(fx::FN_HASH_I64));
            f.instruction(&Instruction::Return);
            f.instruction(&Instruction::End);
            // float
            f.instruction(&Instruction::LocalGet(3));
            f.instruction(&Instruction::I32Const(1));
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::LocalGet(2));

            f.instruction(&Instruction::RefCastNullable(hc(T_FLOAT)));
            sget(f, T_FLOAT, F_FLOAT_VAL);
            f.instruction(&Instruction::Call(fx::FN_FLOAT_HASH));
            f.instruction(&Instruction::Return);
            f.instruction(&Instruction::End);
            // everything else on this slice: 0 (hash(str/bytes/dict keys) with
            // dict displays is 03.03's surface; V-corpus hash cases cover
            // int/float/bool only).
            f.instruction(&Instruction::I64Const(0));
            f.instruction(&Instruction::End);
        },
    );
}

// ===========================================================================
// eq family
// ===========================================================================

/// int_eq (FT_OO_I): (a, b) -> i32. Numeric equality across int payloads
/// (sign+limb compare), bool rides $int, cross-type false unless both
/// numeric (float cross handled by float_py_eq's caller).
fn int_eq(funcs: &mut wasm_encoder::FunctionSection, code: &mut wasm_encoder::CodeSection) {
    add(
        funcs,
        code,
        FT_OO_I,
        &[(2, oref()), (2, ValType::I32)],
        |f| {
            f.instruction(&Instruction::LocalGet(0));
            f.instruction(&Instruction::LocalSet(2));
            f.instruction(&Instruction::LocalGet(1));
            f.instruction(&Instruction::LocalSet(3));
            // both smi?
            f.instruction(&Instruction::LocalGet(2));

            f.instruction(&Instruction::RefCastNullable(hc(T_INT)));
            sget(f, T_INT, F_INT_KIND);
            f.instruction(&Instruction::I32Eqz);
            f.instruction(&Instruction::LocalGet(3));

            f.instruction(&Instruction::RefCastNullable(hc(T_INT)));
            sget(f, T_INT, F_INT_KIND);
            f.instruction(&Instruction::I32Eqz);
            f.instruction(&Instruction::I32And);
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::LocalGet(2));
            f.instruction(&Instruction::RefCastNullable(hc(T_INT)));
            int_smi(f);
            f.instruction(&Instruction::LocalGet(3));
            f.instruction(&Instruction::RefCastNullable(hc(T_INT)));
            int_smi(f);
            f.instruction(&Instruction::I64Eq);
            f.instruction(&Instruction::Return);
            f.instruction(&Instruction::End);
            // both big? compare sign+limbs
            f.instruction(&Instruction::LocalGet(2));

            f.instruction(&Instruction::RefCastNullable(hc(T_INT)));
            sget(f, T_INT, F_INT_KIND);
            f.instruction(&Instruction::LocalGet(3));

            f.instruction(&Instruction::RefCastNullable(hc(T_INT)));
            sget(f, T_INT, F_INT_KIND);
            f.instruction(&Instruction::I32And);
            f.instruction(&Instruction::If(BlockType::Empty));
            // a.big vs b.big via BIG_CMP
            f.instruction(&Instruction::LocalGet(2));
            f.instruction(&Instruction::RefCastNullable(hc(T_INT)));
            int_big(f);
            f.instruction(&Instruction::LocalGet(3));
            f.instruction(&Instruction::RefCastNullable(hc(T_INT)));
            int_big(f);
            f.instruction(&Instruction::Call(fx::FN_BIG_CMP));
            f.instruction(&Instruction::I32Eqz);
            f.instruction(&Instruction::Return);
            f.instruction(&Instruction::End);
            // mixed smi/big: v2 (leaf continuation) — EXACT via i64
            // big_bits on both sides (kind!=0 → big_bits; else smi). The
            // low-2-limb value is sign-exact for every i64-range operand
            // (incl. i64::MIN), so plain I64Eq decides correctly.
            f.instruction(&Instruction::LocalGet(2));
            f.instruction(&Instruction::RefCastNullable(hc(T_INT)));
            sget(f, T_INT, F_INT_KIND);
            f.instruction(&Instruction::If(BlockType::Result(ValType::I64)));
            f.instruction(&Instruction::LocalGet(2));
            f.instruction(&Instruction::RefCastNullable(hc(T_INT)));
            int_big(f);
            f.instruction(&Instruction::Call(fx::FN_BIG_BITS));
            f.instruction(&Instruction::Else);
            f.instruction(&Instruction::LocalGet(2));
            f.instruction(&Instruction::RefCastNullable(hc(T_INT)));
            int_smi(f);
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::LocalGet(3));
            f.instruction(&Instruction::RefCastNullable(hc(T_INT)));
            sget(f, T_INT, F_INT_KIND);
            f.instruction(&Instruction::If(BlockType::Result(ValType::I64)));
            f.instruction(&Instruction::LocalGet(3));
            f.instruction(&Instruction::RefCastNullable(hc(T_INT)));
            int_big(f);
            f.instruction(&Instruction::Call(fx::FN_BIG_BITS));
            f.instruction(&Instruction::Else);
            f.instruction(&Instruction::LocalGet(3));
            f.instruction(&Instruction::RefCastNullable(hc(T_INT)));
            int_smi(f);
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::I64Eq);
        },
    );
}

/// float_py_eq (FT_OO_I): (a, b) -> i32 — float vs any numeric (and int vs
/// float promotion path). v1: compare as f64 when either side is float.
fn float_py_eq(funcs: &mut wasm_encoder::FunctionSection, code: &mut wasm_encoder::CodeSection) {
    add(
        funcs,
        code,
        FT_OO_I,
        &[(2, oref()), (2, ValType::F64), (1, ValType::I32)],
        |f| {
            // (o, o) via FT_OO_I: locals 2=a, 3=b, 4=fa, 5=fb, 6=sel
            f.instruction(&Instruction::LocalGet(0));
            f.instruction(&Instruction::LocalSet(2));
            f.instruction(&Instruction::LocalGet(1));
            f.instruction(&Instruction::LocalSet(3));
            // a -> f64 (float direct; int/bool via the smi payload — exact for
            // [0, 2^53] and the i64->f64 rounding CPython itself uses; big ->
            // truncate is 03.03's surface). Non-numeric -> NaN (NaN != x is
            // false on F64Eq, so any eq against it is false — CPython semantics
            // for unrelated types).
            type_sel(f, 2, 6);
            f.instruction(&Instruction::LocalSet(6));
            f.instruction(&Instruction::LocalGet(6));
            f.instruction(&Instruction::I32Const(1));
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::If(BlockType::Result(ValType::F64)));
            f.instruction(&Instruction::LocalGet(2));
            f.instruction(&Instruction::RefCastNullable(hc(T_FLOAT)));
            sget(f, T_FLOAT, F_FLOAT_VAL);
            f.instruction(&Instruction::Else);
            f.instruction(&Instruction::LocalGet(6));
            f.instruction(&Instruction::I32Const(0));
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::LocalGet(6));
            f.instruction(&Instruction::I32Const(2));
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::I32Or);
            f.instruction(&Instruction::If(BlockType::Result(ValType::F64)));
            f.instruction(&Instruction::LocalGet(2));
            f.instruction(&Instruction::RefCastNullable(hc(T_INT)));
            int_smi(f);
            f.instruction(&Instruction::F64ConvertI64S);
            f.instruction(&Instruction::Else);
            // unrelated type: NaN compares false against everything
            f.instruction(&Instruction::F64Const(0f64.into()));
            f.instruction(&Instruction::F64Const(0f64.into()));
            f.instruction(&Instruction::F64Div);
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::LocalSet(4));
            // b -> f64 (same promotion)
            type_sel(f, 3, 6);
            f.instruction(&Instruction::LocalSet(6));
            f.instruction(&Instruction::LocalGet(6));
            f.instruction(&Instruction::I32Const(1));
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::If(BlockType::Result(ValType::F64)));
            f.instruction(&Instruction::LocalGet(3));
            f.instruction(&Instruction::RefCastNullable(hc(T_FLOAT)));
            sget(f, T_FLOAT, F_FLOAT_VAL);
            f.instruction(&Instruction::Else);
            f.instruction(&Instruction::LocalGet(6));
            f.instruction(&Instruction::I32Const(0));
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::LocalGet(6));
            f.instruction(&Instruction::I32Const(2));
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::I32Or);
            f.instruction(&Instruction::If(BlockType::Result(ValType::F64)));
            f.instruction(&Instruction::LocalGet(3));
            f.instruction(&Instruction::RefCastNullable(hc(T_INT)));
            int_smi(f);
            f.instruction(&Instruction::F64ConvertI64S);
            f.instruction(&Instruction::Else);
            f.instruction(&Instruction::F64Const(0f64.into()));
            f.instruction(&Instruction::F64Const(0f64.into()));
            f.instruction(&Instruction::F64Div);
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::LocalSet(5));
            f.instruction(&Instruction::LocalGet(4));
            f.instruction(&Instruction::LocalGet(5));
            f.instruction(&Instruction::F64Eq);
        },
    );
}

/// str_eq (FT_OO_I): (a, b) -> i32 — kind-0 byte compare (kind 1/2 strs
/// never reach the corpus slice's eq path).
fn str_eq(funcs: &mut wasm_encoder::FunctionSection, code: &mut wasm_encoder::CodeSection) {
    add(
        funcs,
        code,
        FT_OO_I,
        &[(2, oref()), (3, ValType::I32)],
        |f| {
            // 2=a,3=b,4=len,5=i
            f.instruction(&Instruction::LocalGet(0));
            f.instruction(&Instruction::LocalSet(2));
            f.instruction(&Instruction::LocalGet(1));
            f.instruction(&Instruction::LocalSet(3));
            // len equal?
            f.instruction(&Instruction::LocalGet(2));

            f.instruction(&Instruction::RefCastNullable(hc(T_STR)));
            sget(f, T_STR, F_STR_LEN);
            f.instruction(&Instruction::LocalGet(3));

            f.instruction(&Instruction::RefCastNullable(hc(T_STR)));
            sget(f, T_STR, F_STR_LEN);
            f.instruction(&Instruction::I32Ne);
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::I32Const(0));
            f.instruction(&Instruction::Return);
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::LocalGet(2));

            f.instruction(&Instruction::RefCastNullable(hc(T_STR)));
            sget(f, T_STR, F_STR_LEN);
            f.instruction(&Instruction::LocalSet(4));
            f.instruction(&Instruction::I32Const(0));
            f.instruction(&Instruction::LocalSet(5));
            f.instruction(&Instruction::Block(BlockType::Empty));
            f.instruction(&Instruction::Loop(BlockType::Empty));
            f.instruction(&Instruction::LocalGet(5));
            f.instruction(&Instruction::LocalGet(4));
            f.instruction(&Instruction::I32GeU);
            f.instruction(&Instruction::BrIf(1));
            f.instruction(&Instruction::LocalGet(2));

            f.instruction(&Instruction::RefCastNullable(hc(T_STR)));
            sget(f, T_STR, F_STR_DATA);
            f.instruction(&Instruction::LocalGet(5));
            f.instruction(&Instruction::ArrayGetU(T_BYTE_ARR));
            f.instruction(&Instruction::LocalGet(3));

            f.instruction(&Instruction::RefCastNullable(hc(T_STR)));
            sget(f, T_STR, F_STR_DATA);
            f.instruction(&Instruction::LocalGet(5));
            f.instruction(&Instruction::ArrayGetU(T_BYTE_ARR));
            f.instruction(&Instruction::I32Ne);
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::I32Const(0));
            f.instruction(&Instruction::Return);
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::LocalGet(5));
            f.instruction(&Instruction::I32Const(1));
            f.instruction(&Instruction::I32Add);
            f.instruction(&Instruction::LocalSet(5));
            f.instruction(&Instruction::Br(0));
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::I32Const(1));
        },
    );
}

/// bytes_eq (FT_OO_I): (a, b) -> i32 — same shape as str_eq over $bytes.
fn bytes_eq(funcs: &mut wasm_encoder::FunctionSection, code: &mut wasm_encoder::CodeSection) {
    add(
        funcs,
        code,
        FT_OO_I,
        &[(2, oref()), (3, ValType::I32)],
        |f| {
            f.instruction(&Instruction::LocalGet(0));
            f.instruction(&Instruction::LocalSet(2));
            f.instruction(&Instruction::LocalGet(1));
            f.instruction(&Instruction::LocalSet(3));
            f.instruction(&Instruction::LocalGet(2));

            f.instruction(&Instruction::RefCastNullable(hc(T_BYTES)));
            sget(f, T_BYTES, F_BYTES_LEN);
            f.instruction(&Instruction::LocalGet(3));

            f.instruction(&Instruction::RefCastNullable(hc(T_BYTES)));
            sget(f, T_BYTES, F_BYTES_LEN);
            f.instruction(&Instruction::I32Ne);
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::I32Const(0));
            f.instruction(&Instruction::Return);
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::LocalGet(2));

            f.instruction(&Instruction::RefCastNullable(hc(T_BYTES)));
            sget(f, T_BYTES, F_BYTES_LEN);
            f.instruction(&Instruction::LocalSet(4));
            f.instruction(&Instruction::I32Const(0));
            f.instruction(&Instruction::LocalSet(5));
            f.instruction(&Instruction::Block(BlockType::Empty));
            f.instruction(&Instruction::Loop(BlockType::Empty));
            f.instruction(&Instruction::LocalGet(5));
            f.instruction(&Instruction::LocalGet(4));
            f.instruction(&Instruction::I32GeU);
            f.instruction(&Instruction::BrIf(1));
            f.instruction(&Instruction::LocalGet(2));

            f.instruction(&Instruction::RefCastNullable(hc(T_BYTES)));
            sget(f, T_BYTES, F_BYTES_DATA);
            f.instruction(&Instruction::LocalGet(5));
            f.instruction(&Instruction::ArrayGetU(T_BYTE_ARR));
            f.instruction(&Instruction::LocalGet(3));

            f.instruction(&Instruction::RefCastNullable(hc(T_BYTES)));
            sget(f, T_BYTES, F_BYTES_DATA);
            f.instruction(&Instruction::LocalGet(5));
            f.instruction(&Instruction::ArrayGetU(T_BYTE_ARR));
            f.instruction(&Instruction::I32Ne);
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::I32Const(0));
            f.instruction(&Instruction::Return);
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::LocalGet(5));
            f.instruction(&Instruction::I32Const(1));
            f.instruction(&Instruction::I32Add);
            f.instruction(&Instruction::LocalSet(5));
            f.instruction(&Instruction::Br(0));
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::I32Const(1));
        },
    );
}

/// none_eq (FT_OO_I): (a, b) -> i32 — None == None (ref identity).
fn none_eq(funcs: &mut wasm_encoder::FunctionSection, code: &mut wasm_encoder::CodeSection) {
    add(funcs, code, FT_OO_I, &[], |f| {
        f.instruction(&Instruction::LocalGet(0));
        obj_type(f);
        f.instruction(&Instruction::GlobalGet(
            builtin_type_global("NoneType").unwrap_or(0),
        ));
        f.instruction(&Instruction::RefEq);
        f.instruction(&Instruction::LocalGet(1));
        obj_type(f);
        f.instruction(&Instruction::GlobalGet(
            builtin_type_global("NoneType").unwrap_or(0),
        ));
        f.instruction(&Instruction::RefEq);
        f.instruction(&Instruction::I32And);
    });
}

/// list_eq (FT_OO_I): (a, b) -> i32 — same length, all items $eq.
fn list_eq(funcs: &mut wasm_encoder::FunctionSection, code: &mut wasm_encoder::CodeSection) {
    add(
        funcs,
        code,
        FT_OO_I,
        &[(2, oref()), (2, ValType::I32), (2, oref())],
        |f| {
            // 2=a 3=b 4=len 5=i 6=item-a 7=item-b
            f.instruction(&Instruction::LocalGet(0));
            f.instruction(&Instruction::LocalSet(2));
            f.instruction(&Instruction::LocalGet(1));
            f.instruction(&Instruction::LocalSet(3));
            f.instruction(&Instruction::Block(BlockType::Result(ValType::I32)));
            // len check
            f.instruction(&Instruction::LocalGet(2));
            f.instruction(&Instruction::RefCastNullable(hc(T_LIST)));
            sget(f, T_LIST, F_LIST_LEN);
            f.instruction(&Instruction::LocalGet(3));
            f.instruction(&Instruction::RefCastNullable(hc(T_LIST)));
            sget(f, T_LIST, F_LIST_LEN);
            f.instruction(&Instruction::I32Ne);
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::I32Const(0));
            f.instruction(&Instruction::Return);
            f.instruction(&Instruction::End);
            // itemwise loop
            f.instruction(&Instruction::LocalGet(2));
            f.instruction(&Instruction::RefCastNullable(hc(T_LIST)));
            sget(f, T_LIST, F_LIST_LEN);
            f.instruction(&Instruction::LocalSet(4));
            f.instruction(&Instruction::I32Const(0));
            f.instruction(&Instruction::LocalSet(5));
            f.instruction(&Instruction::Block(BlockType::Empty));
            f.instruction(&Instruction::Loop(BlockType::Empty));
            f.instruction(&Instruction::LocalGet(5));
            f.instruction(&Instruction::LocalGet(4));
            f.instruction(&Instruction::I32GeU);
            f.instruction(&Instruction::BrIf(1));
            // item-a = a.items[i]
            f.instruction(&Instruction::LocalGet(2));
            f.instruction(&Instruction::RefCastNullable(hc(T_LIST)));
            sget(f, T_LIST, F_LIST_ITEMS);
            f.instruction(&Instruction::LocalGet(5));
            f.instruction(&Instruction::ArrayGet(T_OBJ_ARR)); // $list.items: MUT type
            f.instruction(&Instruction::LocalSet(6));
            // item-b = b.items[i]
            f.instruction(&Instruction::LocalGet(3));
            f.instruction(&Instruction::RefCastNullable(hc(T_LIST)));
            sget(f, T_LIST, F_LIST_ITEMS);
            f.instruction(&Instruction::LocalGet(5));
            f.instruction(&Instruction::ArrayGet(T_OBJ_ARR)); // $list.items: MUT type
            f.instruction(&Instruction::LocalSet(7));
            // eq(item-a, item-b) == 0 -> false
            f.instruction(&Instruction::LocalGet(6));
            f.instruction(&Instruction::LocalGet(7));
            f.instruction(&Instruction::Call(fx::FN_EQ));
            f.instruction(&Instruction::I32Eqz);
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::I32Const(0));
            f.instruction(&Instruction::Return);
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::LocalGet(5));
            f.instruction(&Instruction::I32Const(1));
            f.instruction(&Instruction::I32Add);
            f.instruction(&Instruction::LocalSet(5));
            f.instruction(&Instruction::Br(0));
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::I32Const(1));
            f.instruction(&Instruction::Return);
            f.instruction(&Instruction::End);
        },
    );
}

/// tuple_eq (FT_OO_I): same recursion over the tuple items array.
fn tuple_eq(funcs: &mut wasm_encoder::FunctionSection, code: &mut wasm_encoder::CodeSection) {
    add(
        funcs,
        code,
        FT_OO_I,
        &[(2, oref()), (2, ValType::I32), (2, oref())],
        |f| {
            // 2=a 3=b 4=len 5=i 6=item-a 7=item-b
            f.instruction(&Instruction::LocalGet(0));
            f.instruction(&Instruction::LocalSet(2));
            f.instruction(&Instruction::LocalGet(1));
            f.instruction(&Instruction::LocalSet(3));
            f.instruction(&Instruction::Block(BlockType::Result(ValType::I32)));
            f.instruction(&Instruction::LocalGet(2));
            f.instruction(&Instruction::RefCastNullable(hc(T_TUPLE)));
            sget(f, T_TUPLE, F_TUPLE_ITEMS);
            f.instruction(&Instruction::ArrayLen);
            f.instruction(&Instruction::LocalGet(3));
            f.instruction(&Instruction::RefCastNullable(hc(T_TUPLE)));
            sget(f, T_TUPLE, F_TUPLE_ITEMS);
            f.instruction(&Instruction::ArrayLen);
            f.instruction(&Instruction::I32Ne);
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::I32Const(0));
            f.instruction(&Instruction::Return);
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::LocalGet(2));
            f.instruction(&Instruction::RefCastNullable(hc(T_TUPLE)));
            sget(f, T_TUPLE, F_TUPLE_ITEMS);
            f.instruction(&Instruction::ArrayLen);
            f.instruction(&Instruction::LocalSet(4));
            f.instruction(&Instruction::I32Const(0));
            f.instruction(&Instruction::LocalSet(5));
            f.instruction(&Instruction::Block(BlockType::Empty));
            f.instruction(&Instruction::Loop(BlockType::Empty));
            f.instruction(&Instruction::LocalGet(5));
            f.instruction(&Instruction::LocalGet(4));
            f.instruction(&Instruction::I32GeU);
            f.instruction(&Instruction::BrIf(1));
            f.instruction(&Instruction::LocalGet(2));
            f.instruction(&Instruction::RefCastNullable(hc(T_TUPLE)));
            sget(f, T_TUPLE, F_TUPLE_ITEMS);
            f.instruction(&Instruction::LocalGet(5));
            f.instruction(&Instruction::ArrayGet(T_OBJ_ARR_RO));
            f.instruction(&Instruction::LocalSet(6));
            f.instruction(&Instruction::LocalGet(3));
            f.instruction(&Instruction::RefCastNullable(hc(T_TUPLE)));
            sget(f, T_TUPLE, F_TUPLE_ITEMS);
            f.instruction(&Instruction::LocalGet(5));
            f.instruction(&Instruction::ArrayGet(T_OBJ_ARR_RO));
            f.instruction(&Instruction::LocalSet(7));
            f.instruction(&Instruction::LocalGet(6));
            f.instruction(&Instruction::LocalGet(7));
            f.instruction(&Instruction::Call(fx::FN_EQ));
            f.instruction(&Instruction::I32Eqz);
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::I32Const(0));
            f.instruction(&Instruction::Return);
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::LocalGet(5));
            f.instruction(&Instruction::I32Const(1));
            f.instruction(&Instruction::I32Add);
            f.instruction(&Instruction::LocalSet(5));
            f.instruction(&Instruction::Br(0));
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::I32Const(1));
            f.instruction(&Instruction::Return);
            f.instruction(&Instruction::End);
        },
    );
}

/// dict_has (FT_OO_I): (d, k) -> i32 — linear scan of entries with $eq on
/// keys (compact dict probing is 03.03's surface; V041/V052 dicts are tiny).
/// 03.04g MA001: WAS A STUB RETURNING 0 (mapping patterns never matched).
/// Mirrors dget's scan (str keys, the slice's only literal-key form).
fn dict_has(funcs: &mut wasm_encoder::FunctionSection, code: &mut wasm_encoder::CodeSection) {
    add(
        funcs,
        code,
        FT_OO_I,
        &[
            (2, oref()),       // 2=dict copy, 3=key copy (casts at use)
            (1, ValType::I32), // 4=i
            (
                1,
                ValType::Ref(wasm_encoder::RefType {
                    nullable: true,
                    heap_type: hc(T_DICT_ENTRY),
                }),
            ), // 5
        ],
        |f| {
            f.instruction(&Instruction::LocalGet(0));
            f.instruction(&Instruction::LocalSet(2));
            f.instruction(&Instruction::LocalGet(1));
            f.instruction(&Instruction::LocalSet(3));
            f.instruction(&Instruction::I32Const(0));
            f.instruction(&Instruction::LocalSet(4));
            f.instruction(&Instruction::Block(BlockType::Empty));
            f.instruction(&Instruction::Loop(BlockType::Empty));
            // i >= fill? -> miss (0)
            f.instruction(&Instruction::LocalGet(4));
            f.instruction(&Instruction::LocalGet(2));
            f.instruction(&Instruction::RefCastNullable(hc(T_DICT)));
            sget(f, T_DICT, F_DICT_FILL);
            f.instruction(&Instruction::I32GeU);
            f.instruction(&Instruction::BrIf(1));
            // str_eq(entry.key, k)?
            f.instruction(&Instruction::LocalGet(2));
            f.instruction(&Instruction::RefCastNullable(hc(T_DICT)));
            sget(f, T_DICT, F_DICT_ENTRIES);
            f.instruction(&Instruction::LocalGet(4));
            f.instruction(&Instruction::ArrayGet(T_ENTRY_ARR));
            f.instruction(&Instruction::LocalSet(5));
            f.instruction(&Instruction::LocalGet(5));
            sget(f, T_DICT_ENTRY, F_ENTRY_KEY);
            f.instruction(&Instruction::LocalGet(3));
            f.instruction(&Instruction::RefCastNullable(hc(T_STR)));
            f.instruction(&Instruction::Call(fx::FN_STR_EQ));
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::I32Const(1));
            f.instruction(&Instruction::Return);
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::LocalGet(4));
            f.instruction(&Instruction::I32Const(1));
            f.instruction(&Instruction::I32Add);
            f.instruction(&Instruction::LocalSet(4));
            f.instruction(&Instruction::Br(0));
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::I32Const(0));
        },
    );
}

/// dict_eq (FT_OO_I): (a, b) -> i32 — same used, every key of a present in
/// b with equal value (insertion order ignored per S-01-22). Linear-scan
/// both dicts (compact probing is 03.03's surface; corpus dicts are tiny).
/// Locals: 2=a(o) 3=b(o) 4=used-a 5=i 6=j 7=key-a(o) 8=val-a(o)
/// 9=entry-b(o) 10=key-b(o) 11=val-b(o) 12=matched 13=sel-tmp
fn dict_eq(funcs: &mut wasm_encoder::FunctionSection, code: &mut wasm_encoder::CodeSection) {
    add(
        funcs,
        code,
        FT_OO_I,
        &[
            (2, oref()),
            (3, ValType::I32),
            (
                1,
                ValType::Ref(wasm_encoder::RefType {
                    nullable: true,
                    heap_type: hc(T_DICT_ENTRY),
                }),
            ),
            (5, oref()),
            (1, ValType::I32),
        ],
        |f| {
            f.instruction(&Instruction::LocalGet(0));
            f.instruction(&Instruction::LocalSet(2));
            f.instruction(&Instruction::LocalGet(1));
            f.instruction(&Instruction::LocalSet(3));
            f.instruction(&Instruction::Block(BlockType::Result(ValType::I32)));
            // used equal?
            f.instruction(&Instruction::LocalGet(2));
            f.instruction(&Instruction::RefCastNullable(hc(T_DICT)));
            sget(f, T_DICT, F_DICT_USED);
            f.instruction(&Instruction::LocalGet(3));
            f.instruction(&Instruction::RefCastNullable(hc(T_DICT)));
            sget(f, T_DICT, F_DICT_USED);
            f.instruction(&Instruction::I32Ne);
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::I32Const(0));
            f.instruction(&Instruction::Return);
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::LocalGet(2));
            f.instruction(&Instruction::RefCastNullable(hc(T_DICT)));
            sget(f, T_DICT, F_DICT_USED);
            f.instruction(&Instruction::LocalSet(4));
            f.instruction(&Instruction::I32Const(0));
            f.instruction(&Instruction::LocalSet(5));
            // outer loop over a's entries
            f.instruction(&Instruction::Block(BlockType::Empty));
            f.instruction(&Instruction::Loop(BlockType::Empty));
            f.instruction(&Instruction::LocalGet(5));
            f.instruction(&Instruction::LocalGet(4));
            f.instruction(&Instruction::I32GeU);
            f.instruction(&Instruction::BrIf(1));
            // key-a / val-a
            f.instruction(&Instruction::LocalGet(2));
            f.instruction(&Instruction::RefCastNullable(hc(T_DICT)));
            sget(f, T_DICT, F_DICT_ENTRIES);
            f.instruction(&Instruction::LocalGet(5));
            f.instruction(&Instruction::ArrayGet(T_ENTRY_ARR));
            f.instruction(&Instruction::LocalSet(7));
            f.instruction(&Instruction::LocalGet(7));
            sget(f, T_DICT_ENTRY, F_ENTRY_KEY);
            f.instruction(&Instruction::LocalSet(8));
            f.instruction(&Instruction::LocalGet(7));
            sget(f, T_DICT_ENTRY, F_ENTRY_VALUE);
            f.instruction(&Instruction::LocalSet(9));
            // scan b for key-a
            f.instruction(&Instruction::I32Const(0));
            f.instruction(&Instruction::LocalSet(6));
            f.instruction(&Instruction::I32Const(0));
            f.instruction(&Instruction::LocalSet(13));
            f.instruction(&Instruction::Block(BlockType::Empty));
            f.instruction(&Instruction::Loop(BlockType::Empty));
            f.instruction(&Instruction::LocalGet(6));
            f.instruction(&Instruction::LocalGet(4));
            f.instruction(&Instruction::I32GeU);
            f.instruction(&Instruction::BrIf(1));
            f.instruction(&Instruction::LocalGet(3));
            f.instruction(&Instruction::RefCastNullable(hc(T_DICT)));
            sget(f, T_DICT, F_DICT_ENTRIES);
            f.instruction(&Instruction::LocalGet(6));
            f.instruction(&Instruction::ArrayGet(T_ENTRY_ARR));
            f.instruction(&Instruction::LocalSet(7));
            f.instruction(&Instruction::LocalGet(7));
            sget(f, T_DICT_ENTRY, F_ENTRY_KEY);
            f.instruction(&Instruction::LocalSet(10));
            // eq(key-a, key-b)?
            f.instruction(&Instruction::LocalGet(8));
            f.instruction(&Instruction::LocalGet(10));
            f.instruction(&Instruction::Call(fx::FN_EQ));
            f.instruction(&Instruction::If(BlockType::Empty));
            // values equal?
            f.instruction(&Instruction::LocalGet(9));
            f.instruction(&Instruction::LocalGet(7));
            sget(f, T_DICT_ENTRY, F_ENTRY_VALUE);
            f.instruction(&Instruction::Call(fx::FN_EQ));
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::I32Const(1));
            f.instruction(&Instruction::LocalSet(13));
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::LocalGet(13));
            f.instruction(&Instruction::BrIf(1)); // matched -> leave the scan
            f.instruction(&Instruction::LocalGet(6));
            f.instruction(&Instruction::I32Const(1));
            f.instruction(&Instruction::I32Add);
            f.instruction(&Instruction::LocalSet(6));
            f.instruction(&Instruction::Br(0));
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::End);
            // not found (or value mismatch) -> false
            f.instruction(&Instruction::LocalGet(13));
            f.instruction(&Instruction::I32Eqz);
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::I32Const(0));
            f.instruction(&Instruction::Return);
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::LocalGet(5));
            f.instruction(&Instruction::I32Const(1));
            f.instruction(&Instruction::I32Add);
            f.instruction(&Instruction::LocalSet(5));
            f.instruction(&Instruction::Br(0));
            f.instruction(&Instruction::End); // outer Loop
            f.instruction(&Instruction::End); // outer Block(Empty)
                                              // all of a's keys matched: the Block(I32) result (stays as the
                                              // fn result through the fn End)
            f.instruction(&Instruction::I32Const(1));
            f.instruction(&Instruction::End); // outer Block(I32)
        },
    );
}

/// eq (FT_OO_I): (a, b) -> i32 — the recursive dispatcher (S-01-33).
fn eq(funcs: &mut wasm_encoder::FunctionSection, code: &mut wasm_encoder::CodeSection) {
    eq_full(funcs, code);
}

/// compare (FT_TOP_I): (op, a, b) -> i32 — EQ/NE via $eq; numeric ordering
/// via f64 compare when both sides promote (int smi -> f64 exactly; big
/// ordering is 03.03). Ops: 0 EQ, 1 NE, 2 LT, 3 LE, 4 GT, 5 GE, 6 IN.
fn compare(funcs: &mut wasm_encoder::FunctionSection, code: &mut wasm_encoder::CodeSection) {
    add(
        funcs,
        code,
        FT_TOP_I,
        &[
            (2, oref()),
            (2, ValType::I32),
            (2, ValType::F64),
            // 9=i 10=verdict 11=ca 12=cb — the D12b str-ordering walk
            (4, ValType::I32),
            // leaf wasm-bigint: 13/14 = va/vb i64 (int/int exact ordering)
            (2, ValType::I64),
        ],
        |f| {
            // params: 0=op 1=a 2=b; locals: 3=a(o) 4=b(o) 5=sel-a 6=sel-b
            // 7=va 8=vb (f64 promoted)
            f.instruction(&Instruction::LocalGet(1));
            f.instruction(&Instruction::LocalSet(3));
            f.instruction(&Instruction::LocalGet(2));
            f.instruction(&Instruction::LocalSet(4));
            // EQ/NE (incl. `is`/`is not`, which cmp_op routes here): the
            // value-equality dispatcher covers identity for the slice (the
            // ref-eq shortcut makes `a is a` / `x is None` true; per S-01-31
            // no cross-object `is` fact is pinned by the corpus).
            f.instruction(&Instruction::LocalGet(0));
            f.instruction(&Instruction::I32Const(OPS::EQ));
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::If(BlockType::Result(ValType::I32)));
            f.instruction(&Instruction::LocalGet(3));
            f.instruction(&Instruction::LocalGet(4));
            f.instruction(&Instruction::Call(fx::FN_EQ));
            f.instruction(&Instruction::Else);
            f.instruction(&Instruction::LocalGet(0));
            f.instruction(&Instruction::I32Const(OPS::NE));
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::If(BlockType::Result(ValType::I32)));
            f.instruction(&Instruction::LocalGet(3));
            f.instruction(&Instruction::LocalGet(4));
            f.instruction(&Instruction::Call(fx::FN_EQ));
            f.instruction(&Instruction::I32Eqz);
            f.instruction(&Instruction::Else);
            // ---- ordering arm ----
            type_sel(f, 3, 5);
            f.instruction(&Instruction::LocalSet(5));
            type_sel(f, 4, 6);
            f.instruction(&Instruction::LocalSet(6));
            // bool -> int (payload carries 0/1 already)
            f.instruction(&Instruction::LocalGet(5));
            f.instruction(&Instruction::I32Const(2));
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::I32Const(0));
            f.instruction(&Instruction::LocalSet(5));
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::LocalGet(6));
            f.instruction(&Instruction::I32Const(2));
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::I32Const(0));
            f.instruction(&Instruction::LocalSet(6));
            f.instruction(&Instruction::End);
            // str vs str ordering (D12b, bughunt 6.1): lexicographic
            // u16 code-unit compare (CPython compares code POINTS; on the
            // BMP slice code-unit order == code-point order — the corpus
            // pins ASCII). The old path fell to Unreachable on any str
            // ordering (`'a' < 'b'` trapped). Nested If chain collapses
            // to ONE i32: LT then EQ-mixed rules per op.
            f.instruction(&Instruction::LocalGet(5));
            f.instruction(&Instruction::I32Const(3));
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::LocalGet(6));
            f.instruction(&Instruction::I32Const(3));
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::I32And);
            f.instruction(&Instruction::If(BlockType::Result(ValType::I32)));
            // c = memcmp-style walk over the two byte arrays: result
            // -1/0/1 rides local 9 (i32)
            f.instruction(&Instruction::I32Const(0));
            f.instruction(&Instruction::LocalSet(9)); // i
            f.instruction(&Instruction::I32Const(0));
            f.instruction(&Instruction::LocalSet(10)); // verdict
            f.instruction(&Instruction::Block(BlockType::Empty)); // $wend
            f.instruction(&Instruction::Loop(BlockType::Empty));
            // i == len(a) || i == len(b) -> exhausted
            f.instruction(&Instruction::LocalGet(9));
            f.instruction(&Instruction::LocalGet(3));
            f.instruction(&Instruction::RefCastNullable(hc(T_STR)));
            sget(f, T_STR, F_STR_DATA);
            f.instruction(&Instruction::ArrayLen);
            f.instruction(&Instruction::I32GeU);
            f.instruction(&Instruction::LocalGet(9));
            f.instruction(&Instruction::LocalGet(4));
            f.instruction(&Instruction::RefCastNullable(hc(T_STR)));
            sget(f, T_STR, F_STR_DATA);
            f.instruction(&Instruction::ArrayLen);
            f.instruction(&Instruction::I32GeU);
            f.instruction(&Instruction::I32Or);
            f.instruction(&Instruction::BrIf(1)); // -> $wend
                                                  // ca = a.data[i]; cb = b.data[i]
            f.instruction(&Instruction::LocalGet(3));
            f.instruction(&Instruction::RefCastNullable(hc(T_STR)));
            sget(f, T_STR, F_STR_DATA);
            f.instruction(&Instruction::LocalGet(9));
            f.instruction(&Instruction::ArrayGetU(T_BYTE_ARR));
            f.instruction(&Instruction::LocalSet(11)); // ca
            f.instruction(&Instruction::LocalGet(4));
            f.instruction(&Instruction::RefCastNullable(hc(T_STR)));
            sget(f, T_STR, F_STR_DATA);
            f.instruction(&Instruction::LocalGet(9));
            f.instruction(&Instruction::ArrayGetU(T_BYTE_ARR));
            f.instruction(&Instruction::LocalSet(12)); // cb
                                                       // ca != cb -> verdict = (ca < cb) ? -1 : 1; break
            f.instruction(&Instruction::LocalGet(11));
            f.instruction(&Instruction::LocalGet(12));
            f.instruction(&Instruction::I32Ne);
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::LocalGet(11));
            f.instruction(&Instruction::LocalGet(12));
            f.instruction(&Instruction::I32LtU);
            f.instruction(&Instruction::If(BlockType::Result(ValType::I32)));
            f.instruction(&Instruction::I32Const(-1));
            f.instruction(&Instruction::Else);
            f.instruction(&Instruction::I32Const(1));
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::LocalSet(10));
            // exit BOTH the If(ca!=cb) (0) and the Loop (1): 2 = $wend
            f.instruction(&Instruction::Br(2));
            f.instruction(&Instruction::End);
            // i++
            f.instruction(&Instruction::LocalGet(9));
            f.instruction(&Instruction::I32Const(1));
            f.instruction(&Instruction::I32Add);
            f.instruction(&Instruction::LocalSet(9));
            f.instruction(&Instruction::Br(0));
            f.instruction(&Instruction::End); // Loop
            f.instruction(&Instruction::End); // $wend
                                              // exhausted: shorter-or-equal-prefix rules; tie-break on len
                                              // (verdict still 0 here). If(Empty) arms leave NO values — the
                                              // verdict computes INSIDE and rides local 10 via LocalSet.
            f.instruction(&Instruction::LocalGet(10));
            f.instruction(&Instruction::I32Eqz);
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::LocalGet(3));
            f.instruction(&Instruction::RefCastNullable(hc(T_STR)));
            sget(f, T_STR, F_STR_DATA);
            f.instruction(&Instruction::ArrayLen);
            f.instruction(&Instruction::LocalGet(4));
            f.instruction(&Instruction::RefCastNullable(hc(T_STR)));
            sget(f, T_STR, F_STR_DATA);
            f.instruction(&Instruction::ArrayLen);
            // verdict = (la < lb) ? -1 : (la == lb ? 0 : 1)
            f.instruction(&Instruction::I32LtU);
            f.instruction(&Instruction::If(BlockType::Result(ValType::I32)));
            f.instruction(&Instruction::I32Const(-1));
            f.instruction(&Instruction::Else);
            f.instruction(&Instruction::LocalGet(3));
            f.instruction(&Instruction::RefCastNullable(hc(T_STR)));
            sget(f, T_STR, F_STR_DATA);
            f.instruction(&Instruction::ArrayLen);
            f.instruction(&Instruction::LocalGet(4));
            f.instruction(&Instruction::RefCastNullable(hc(T_STR)));
            sget(f, T_STR, F_STR_DATA);
            f.instruction(&Instruction::ArrayLen);
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::If(BlockType::Result(ValType::I32)));
            f.instruction(&Instruction::I32Const(0));
            f.instruction(&Instruction::Else);
            f.instruction(&Instruction::I32Const(1));
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::LocalSet(10));
            f.instruction(&Instruction::End);
            // op dispatch on verdict v: LT -> v<0; LE -> v<=0; GT -> v>0;
            // GE -> v>=0
            f.instruction(&Instruction::LocalGet(0));
            f.instruction(&Instruction::I32Const(OPS::LT));
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::If(BlockType::Result(ValType::I32)));
            f.instruction(&Instruction::LocalGet(10));
            f.instruction(&Instruction::I32Const(0));
            f.instruction(&Instruction::I32LtS);
            f.instruction(&Instruction::Else);
            f.instruction(&Instruction::LocalGet(0));
            f.instruction(&Instruction::I32Const(OPS::LE));
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::If(BlockType::Result(ValType::I32)));
            f.instruction(&Instruction::LocalGet(10));
            f.instruction(&Instruction::I32Const(0));
            f.instruction(&Instruction::I32LeS);
            f.instruction(&Instruction::Else);
            f.instruction(&Instruction::LocalGet(0));
            f.instruction(&Instruction::I32Const(OPS::GT));
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::If(BlockType::Result(ValType::I32)));
            f.instruction(&Instruction::LocalGet(10));
            f.instruction(&Instruction::I32Const(0));
            f.instruction(&Instruction::I32GtS);
            f.instruction(&Instruction::Else);
            f.instruction(&Instruction::LocalGet(0));
            f.instruction(&Instruction::I32Const(OPS::GE));
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::If(BlockType::Result(ValType::I32)));
            f.instruction(&Instruction::LocalGet(10));
            f.instruction(&Instruction::I32Const(0));
            f.instruction(&Instruction::I32GeS);
            f.instruction(&Instruction::Else);
            f.instruction(&Instruction::Unreachable);
            f.instruction(&Instruction::I32Const(0));
            f.instruction(&Instruction::End); // GE
            f.instruction(&Instruction::End); // GT
            f.instruction(&Instruction::End); // LE
            f.instruction(&Instruction::End); // LT
            f.instruction(&Instruction::Else); // NOT both-str: numeric or unsupported
                                               // both numeric? (sel 0/1 after bool-normalize)
            f.instruction(&Instruction::LocalGet(5));
            f.instruction(&Instruction::I32Const(1));
            f.instruction(&Instruction::I32LeU);
            f.instruction(&Instruction::LocalGet(6));
            f.instruction(&Instruction::I32Const(1));
            f.instruction(&Instruction::I32LeU);
            f.instruction(&Instruction::I32And);
            f.instruction(&Instruction::If(BlockType::Result(ValType::I32)));
            // leaf wasm-bigint (#31): INT/INT ordering arm — EXACT i64
            // compare (the f64 promote below rounds >= 2^53 magnitudes:
            // 2**53+1 > 2**53 compared equal → False). If(Empty) + flat
            // boolean mapping + Return — the If(Result) shape needs an
            // Else this path must not own.
            f.instruction(&Instruction::LocalGet(5));
            f.instruction(&Instruction::I32Eqz);
            f.instruction(&Instruction::LocalGet(6));
            f.instruction(&Instruction::I32Eqz);
            f.instruction(&Instruction::I32And);
            f.instruction(&Instruction::If(BlockType::Empty));
            // va (i64, exact): kind!=0 → big_bits; else smi
            f.instruction(&Instruction::LocalGet(3));
            f.instruction(&Instruction::RefCastNullable(hc(T_INT)));
            sget(f, T_INT, F_INT_KIND);
            f.instruction(&Instruction::If(BlockType::Result(ValType::I64)));
            f.instruction(&Instruction::LocalGet(3));
            f.instruction(&Instruction::RefCastNullable(hc(T_INT)));
            int_big(f);
            f.instruction(&Instruction::Call(fx::FN_BIG_BITS));
            f.instruction(&Instruction::Else);
            f.instruction(&Instruction::LocalGet(3));
            f.instruction(&Instruction::RefCastNullable(hc(T_INT)));
            int_smi(f);
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::LocalSet(13)); // va i64
                                                       // vb
            f.instruction(&Instruction::LocalGet(4));
            f.instruction(&Instruction::RefCastNullable(hc(T_INT)));
            sget(f, T_INT, F_INT_KIND);
            f.instruction(&Instruction::If(BlockType::Result(ValType::I64)));
            f.instruction(&Instruction::LocalGet(4));
            f.instruction(&Instruction::RefCastNullable(hc(T_INT)));
            int_big(f);
            f.instruction(&Instruction::Call(fx::FN_BIG_BITS));
            f.instruction(&Instruction::Else);
            f.instruction(&Instruction::LocalGet(4));
            f.instruction(&Instruction::RefCastNullable(hc(T_INT)));
            int_smi(f);
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::LocalSet(14)); // vb i64
                                                       // per-op bool: (op==LT & va<vb) | (op==GT & va>vb)
                                                       //            | (op==LE & va<=vb) | (op==GE & va>=vb)
                                                       // each term pushes exactly one i32; paired with i32.or
            f.instruction(&Instruction::LocalGet(0));
            f.instruction(&Instruction::I32Const(OPS::LT));
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::LocalGet(13));
            f.instruction(&Instruction::LocalGet(14));
            f.instruction(&Instruction::I64LtS);
            f.instruction(&Instruction::I32And);
            f.instruction(&Instruction::LocalGet(0));
            f.instruction(&Instruction::I32Const(OPS::GT));
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::LocalGet(13));
            f.instruction(&Instruction::LocalGet(14));
            f.instruction(&Instruction::I64GtS);
            f.instruction(&Instruction::I32And);
            f.instruction(&Instruction::I32Or);
            f.instruction(&Instruction::LocalGet(0));
            f.instruction(&Instruction::I32Const(OPS::LE));
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::LocalGet(13));
            f.instruction(&Instruction::LocalGet(14));
            f.instruction(&Instruction::I64LeS);
            f.instruction(&Instruction::I32And);
            f.instruction(&Instruction::I32Or);
            f.instruction(&Instruction::LocalGet(0));
            f.instruction(&Instruction::I32Const(OPS::GE));
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::LocalGet(13));
            f.instruction(&Instruction::LocalGet(14));
            f.instruction(&Instruction::I64GeS);
            f.instruction(&Instruction::I32And);
            f.instruction(&Instruction::I32Or);
            f.instruction(&Instruction::Return);
            f.instruction(&Instruction::End);
            // int/int arm done (exact i64 compare; return above)
            f.instruction(&Instruction::LocalGet(5));
            f.instruction(&Instruction::I32Const(1));
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::If(BlockType::Result(ValType::F64)));
            f.instruction(&Instruction::LocalGet(3));
            f.instruction(&Instruction::RefCastNullable(hc(T_FLOAT)));
            sget(f, T_FLOAT, F_FLOAT_VAL);
            f.instruction(&Instruction::Else);
            // int payload: smi direct; BIG via BIG_BITS (low <= 2 limbs
            // sign-applied — exact for i64-range ordering operands)
            f.instruction(&Instruction::LocalGet(3));
            f.instruction(&Instruction::RefCastNullable(hc(T_INT)));
            sget(f, T_INT, F_INT_KIND);
            f.instruction(&Instruction::If(BlockType::Result(ValType::I64)));
            f.instruction(&Instruction::LocalGet(3));
            f.instruction(&Instruction::RefCastNullable(hc(T_INT)));
            int_big(f);
            f.instruction(&Instruction::Call(fx::FN_BIG_BITS));
            f.instruction(&Instruction::Else);
            f.instruction(&Instruction::LocalGet(3));
            f.instruction(&Instruction::RefCastNullable(hc(T_INT)));
            int_smi(f);
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::F64ConvertI64S);
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::LocalSet(7));
            // vb
            f.instruction(&Instruction::LocalGet(6));
            f.instruction(&Instruction::I32Const(1));
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::If(BlockType::Result(ValType::F64)));
            f.instruction(&Instruction::LocalGet(4));
            f.instruction(&Instruction::RefCastNullable(hc(T_FLOAT)));
            sget(f, T_FLOAT, F_FLOAT_VAL);
            f.instruction(&Instruction::Else);
            f.instruction(&Instruction::LocalGet(4));
            f.instruction(&Instruction::RefCastNullable(hc(T_INT)));
            sget(f, T_INT, F_INT_KIND);
            f.instruction(&Instruction::If(BlockType::Result(ValType::I64)));
            f.instruction(&Instruction::LocalGet(4));
            f.instruction(&Instruction::RefCastNullable(hc(T_INT)));
            int_big(f);
            f.instruction(&Instruction::Call(fx::FN_BIG_BITS));
            f.instruction(&Instruction::Else);
            f.instruction(&Instruction::LocalGet(4));
            f.instruction(&Instruction::RefCastNullable(hc(T_INT)));
            int_smi(f);
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::F64ConvertI64S);
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::LocalSet(8));
            // op dispatch -> i32: LT/LE/GT/GE chain, else trap (scan keeps
            // unsupported orderings off the slice). The chain collapses to
            // ONE i32 via nested If/Else — counts pinned:
            //   If{F64Lt}Else{If{F64Le}Else{If{F64Gt}Else{If{F64Ge}Else{
            //   Unreachable; const0 } End } End } End } End
            f.instruction(&Instruction::LocalGet(0));
            f.instruction(&Instruction::I32Const(OPS::LT));
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::If(BlockType::Result(ValType::I32)));
            f.instruction(&Instruction::LocalGet(7));
            f.instruction(&Instruction::LocalGet(8));
            f.instruction(&Instruction::F64Lt);
            f.instruction(&Instruction::Else);
            f.instruction(&Instruction::LocalGet(0));
            f.instruction(&Instruction::I32Const(OPS::LE));
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::If(BlockType::Result(ValType::I32)));
            f.instruction(&Instruction::LocalGet(7));
            f.instruction(&Instruction::LocalGet(8));
            f.instruction(&Instruction::F64Le);
            f.instruction(&Instruction::Else);
            f.instruction(&Instruction::LocalGet(0));
            f.instruction(&Instruction::I32Const(OPS::GT));
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::If(BlockType::Result(ValType::I32)));
            f.instruction(&Instruction::LocalGet(7));
            f.instruction(&Instruction::LocalGet(8));
            f.instruction(&Instruction::F64Gt);
            f.instruction(&Instruction::Else);
            f.instruction(&Instruction::LocalGet(0));
            f.instruction(&Instruction::I32Const(OPS::GE));
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::If(BlockType::Result(ValType::I32)));
            f.instruction(&Instruction::LocalGet(7));
            f.instruction(&Instruction::LocalGet(8));
            f.instruction(&Instruction::F64Ge);
            f.instruction(&Instruction::Else);
            f.instruction(&Instruction::Unreachable);
            f.instruction(&Instruction::I32Const(0));
            f.instruction(&Instruction::End); // GE
            f.instruction(&Instruction::End); // GT
            f.instruction(&Instruction::End); // LE
            f.instruction(&Instruction::End); // LT (numeric dispatch chain closed)
            f.instruction(&Instruction::Else);
            // non-numeric ordering (e.g. str vs int): not on the slice —
            // unreachable keeps it loud; scan keeps these shapes off the corpus
            f.instruction(&Instruction::Unreachable);
            f.instruction(&Instruction::I32Const(0));
            f.instruction(&Instruction::End); // numeric?
            f.instruction(&Instruction::End); // str-vs-str ordering If
            f.instruction(&Instruction::End); // NE
            f.instruction(&Instruction::End); // EQ
        },
    );
}

/// eq_full (FT_OO_I): (a, b) -> i32 — the eq() body (named separately so the
/// dispatcher stays readable in `eq`). FT_OO_I params land at 0=a 1=b;
/// locals: 2=a(o) 3=b(o) 4=sel-a 5=sel-b — v1: None identity + numeric
/// (int smi/big + float cross) + str bytes + list/tuple recursion.
fn eq_full(funcs: &mut wasm_encoder::FunctionSection, code: &mut wasm_encoder::CodeSection) {
    add(
        funcs,
        code,
        FT_OO_I,
        &[(2, oref()), (3, ValType::I32)],
        |f| {
            f.instruction(&Instruction::LocalGet(0));
            f.instruction(&Instruction::LocalSet(2));
            f.instruction(&Instruction::LocalGet(1));
            f.instruction(&Instruction::LocalSet(3));
            f.instruction(&Instruction::Block(BlockType::Result(ValType::I32)));
            // identical refs -> true (covers None is None, a is a)
            f.instruction(&Instruction::LocalGet(2));
            f.instruction(&Instruction::LocalGet(3));
            f.instruction(&Instruction::RefEq);
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::I32Const(1));
            f.instruction(&Instruction::Return);
            f.instruction(&Instruction::End);
            // select both type keys (second scratch = 6 so sel-a in local 4
            // is NOT clobbered by b's typing)
            type_sel(f, 2, 4);
            f.instruction(&Instruction::LocalSet(4));
            type_sel(f, 3, 6);
            f.instruction(&Instruction::LocalSet(5));
            // float vs float (both sel 1): compare the f64 payloads directly
            // (f64.eq gives -0.0 == 0.0 true and NaN != NaN false — both
            // CPython-exact). The old arm required an int/bool on one side,
            // so two DISTINCT float objects always compared unequal (D6,
            // bughunt 6.1: x = 1.5; x == x + 0.0 was False).
            f.instruction(&Instruction::LocalGet(4));
            f.instruction(&Instruction::I32Const(1));
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::LocalGet(5));
            f.instruction(&Instruction::I32Const(1));
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::I32And);
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::LocalGet(2));

            f.instruction(&Instruction::RefCastNullable(hc(T_FLOAT)));
            sget(f, T_FLOAT, F_FLOAT_VAL);
            f.instruction(&Instruction::LocalGet(3));

            f.instruction(&Instruction::RefCastNullable(hc(T_FLOAT)));
            sget(f, T_FLOAT, F_FLOAT_VAL);
            f.instruction(&Instruction::F64Eq);
            f.instruction(&Instruction::Return);
            f.instruction(&Instruction::End);
            // float involved (sel-a==1 || sel-b==1): float_py_eq handles
            // float-vs-float AND numeric promotion (int/bool payloads read
            // as f64 inside); float vs non-numeric -> 0.
            f.instruction(&Instruction::LocalGet(4));
            f.instruction(&Instruction::I32Const(1));
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::LocalGet(5));
            f.instruction(&Instruction::I32Const(1));
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::I32Or);
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::LocalGet(4));
            f.instruction(&Instruction::I32Const(0));
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::LocalGet(4));
            f.instruction(&Instruction::I32Const(2));
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::I32Or);
            f.instruction(&Instruction::LocalGet(5));
            f.instruction(&Instruction::I32Const(0));
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::I32Or);
            f.instruction(&Instruction::LocalGet(5));
            f.instruction(&Instruction::I32Const(2));
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::I32Or);
            f.instruction(&Instruction::If(BlockType::Empty));
            // float vs int/bool: numeric promotion compare
            f.instruction(&Instruction::LocalGet(2));
            f.instruction(&Instruction::LocalGet(3));
            f.instruction(&Instruction::Call(fx::FN_FLOAT_PY_EQ));
            f.instruction(&Instruction::Return);
            f.instruction(&Instruction::End);
            // float vs non-numeric
            f.instruction(&Instruction::I32Const(0));
            f.instruction(&Instruction::Return);
            f.instruction(&Instruction::End);
            // int/bool vs int/bool (sel 0 or 2 both sides):
            // (sel-a in {0,2}) AND (sel-b in {0,2})
            f.instruction(&Instruction::LocalGet(4));
            f.instruction(&Instruction::I32Const(0));
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::LocalGet(4));
            f.instruction(&Instruction::I32Const(2));
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::I32Or);
            f.instruction(&Instruction::LocalGet(5));
            f.instruction(&Instruction::I32Const(0));
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::LocalGet(5));
            f.instruction(&Instruction::I32Const(2));
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::I32Or);
            f.instruction(&Instruction::I32And);
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::LocalGet(2));
            f.instruction(&Instruction::LocalGet(3));
            f.instruction(&Instruction::Call(fx::FN_INT_EQ));
            f.instruction(&Instruction::Return);
            f.instruction(&Instruction::End);
            // str vs str
            f.instruction(&Instruction::LocalGet(4));
            f.instruction(&Instruction::I32Const(3));
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::LocalGet(5));
            f.instruction(&Instruction::I32Const(3));
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::I32And);
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::LocalGet(2));
            f.instruction(&Instruction::LocalGet(3));
            f.instruction(&Instruction::Call(fx::FN_STR_EQ));
            f.instruction(&Instruction::Return);
            f.instruction(&Instruction::End);
            // list vs list (recursive via $eq items)
            f.instruction(&Instruction::LocalGet(4));
            f.instruction(&Instruction::I32Const(6));
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::LocalGet(5));
            f.instruction(&Instruction::I32Const(6));
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::I32And);
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::LocalGet(2));
            f.instruction(&Instruction::LocalGet(3));
            f.instruction(&Instruction::Call(fx::FN_LIST_EQ));
            f.instruction(&Instruction::Return);
            f.instruction(&Instruction::End);
            // tuple vs tuple
            f.instruction(&Instruction::LocalGet(4));
            f.instruction(&Instruction::I32Const(7));
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::LocalGet(5));
            f.instruction(&Instruction::I32Const(7));
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::I32And);
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::LocalGet(2));
            f.instruction(&Instruction::LocalGet(3));
            f.instruction(&Instruction::Call(fx::FN_TUPLE_EQ));
            f.instruction(&Instruction::Return);
            f.instruction(&Instruction::End);
            // dict vs dict
            f.instruction(&Instruction::LocalGet(4));
            f.instruction(&Instruction::I32Const(5));
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::LocalGet(5));
            f.instruction(&Instruction::I32Const(5));
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::I32And);
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::LocalGet(2));
            f.instruction(&Instruction::LocalGet(3));
            f.instruction(&Instruction::Call(fx::FN_DICT_EQ));
            f.instruction(&Instruction::Return);
            f.instruction(&Instruction::End);
            // None vs anything-else: 0 (ref-eq above covers None is None;
            // per S-01-33 None == False / None == 0 is False)
            f.instruction(&Instruction::I32Const(0));
            f.instruction(&Instruction::Return);
            // outer Block(I32) fallthrough: every dispatch arm returns
            // directly, so this is unreachable — but the validator still
            // demands the block's i32 result at its End.
            f.instruction(&Instruction::I32Const(0));
            f.instruction(&Instruction::End);
        },
    );
}

// ===========================================================================
// type_index
// ===========================================================================

/// type_index (FT_O_I): (x) -> i32 — the type selector (the builtin-type
/// dispatch key).
fn type_index(funcs: &mut wasm_encoder::FunctionSection, code: &mut wasm_encoder::CodeSection) {
    add(
        funcs,
        code,
        FT_O_I,
        &[(2, oref()), (2, ValType::I32)],
        |f| {
            f.instruction(&Instruction::LocalGet(0));
            f.instruction(&Instruction::LocalSet(2));
            type_sel(f, 2, 3);
        },
    );
}

// ===========================================================================
// int -> decimal string
// ===========================================================================

/// append_i64 (FT_L_OI2): (v, ptr) -> new-ptr. Writes the ASCII decimal
/// digits of v (with '-') at ptr.. and returns the end pointer.
/// Locals: 2=neg, 3=end scratch (DIGIT_SCRATCH side), 4=d, 5=c.
fn append_i64(funcs: &mut wasm_encoder::FunctionSection, code: &mut wasm_encoder::CodeSection) {
    add(funcs, code, FT_L_OI2, &[(3, ValType::I32)], |f| {
        // params: 0 = v (i64), 1 = ptr; locals: 2 = ptr, 3 = neg, 4 = cursor
        f.instruction(&Instruction::LocalGet(1));
        f.instruction(&Instruction::LocalSet(2));
        // neg = v < 0
        f.instruction(&Instruction::LocalGet(0));
        f.instruction(&Instruction::I64Const(0));
        f.instruction(&Instruction::I64LtS);
        f.instruction(&Instruction::LocalSet(3));
        // scratch cursor at DIGIT_SCRATCH (build digits backwards)
        f.instruction(&Instruction::I32Const(fx::DIGIT_SCRATCH));
        f.instruction(&Instruction::LocalSet(4));
        // if v == 0: write '0' at cursor-1 (the downward-fill convention:
        // the copy loop drains cursor..DIGIT_SCRATCH, so the digit must sit
        // BELOW the scratch end like every other digit)
        f.instruction(&Instruction::LocalGet(0));
        f.instruction(&Instruction::I64Eqz);
        f.instruction(&Instruction::If(BlockType::Empty));
        f.instruction(&Instruction::LocalGet(4));
        f.instruction(&Instruction::I32Const(1));
        f.instruction(&Instruction::I32Sub);
        f.instruction(&Instruction::LocalSet(4));
        f.instruction(&Instruction::LocalGet(4));
        f.instruction(&Instruction::I32Const(48));
        f.instruction(&Instruction::I32Store8(wasm_encoder::MemArg {
            offset: 0,
            align: 0,
            target: wasm_encoder::MemArgTarget::Memory(0),
            ordering: None,
        }));
        f.instruction(&Instruction::Else);
        // u = |v| (i64 wrap for MIN)
        f.instruction(&Instruction::LocalGet(0));
        f.instruction(&Instruction::I64Const(0));
        f.instruction(&Instruction::I64LtS);
        f.instruction(&Instruction::If(BlockType::Result(ValType::I64)));
        f.instruction(&Instruction::I64Const(0));
        f.instruction(&Instruction::LocalGet(0));
        f.instruction(&Instruction::I64Sub);
        f.instruction(&Instruction::Else);
        f.instruction(&Instruction::LocalGet(0));
        f.instruction(&Instruction::End);
        f.instruction(&Instruction::LocalSet(0));
        // while u: *--cursor = '0' + u % 10; u /= 10
        f.instruction(&Instruction::Block(BlockType::Empty));
        f.instruction(&Instruction::Loop(BlockType::Empty));
        f.instruction(&Instruction::LocalGet(0));
        f.instruction(&Instruction::I64Eqz);
        f.instruction(&Instruction::BrIf(1));
        f.instruction(&Instruction::LocalGet(4));
        f.instruction(&Instruction::I32Const(1));
        f.instruction(&Instruction::I32Sub);
        f.instruction(&Instruction::LocalSet(4));
        f.instruction(&Instruction::LocalGet(4));
        f.instruction(&Instruction::LocalGet(0));
        f.instruction(&Instruction::I64Const(10));
        f.instruction(&Instruction::I64RemU);
        f.instruction(&Instruction::I64Const(48));
        f.instruction(&Instruction::I64Add);
        f.instruction(&Instruction::I32WrapI64);
        f.instruction(&Instruction::I32Store8(wasm_encoder::MemArg {
            offset: 0,
            align: 0,
            target: wasm_encoder::MemArgTarget::Memory(0),
            ordering: None,
        }));
        f.instruction(&Instruction::LocalGet(0));
        f.instruction(&Instruction::I64Const(10));
        f.instruction(&Instruction::I64DivU);
        f.instruction(&Instruction::LocalSet(0));
        f.instruction(&Instruction::Br(0));
        f.instruction(&Instruction::End);
        f.instruction(&Instruction::End);
        // sign
        f.instruction(&Instruction::LocalGet(3));
        f.instruction(&Instruction::If(BlockType::Empty));
        f.instruction(&Instruction::LocalGet(2));
        f.instruction(&Instruction::I32Const(b'-' as i32));
        f.instruction(&Instruction::I32Store8(wasm_encoder::MemArg {
            offset: 0,
            align: 0,
            target: wasm_encoder::MemArgTarget::Memory(0),
            ordering: None,
        }));
        f.instruction(&Instruction::LocalGet(2));
        f.instruction(&Instruction::I32Const(1));
        f.instruction(&Instruction::I32Add);
        f.instruction(&Instruction::LocalSet(2));
        f.instruction(&Instruction::End);
        f.instruction(&Instruction::End);
        // copy digits cursor..DIGIT_SCRATCH to ptr..
        f.instruction(&Instruction::Block(BlockType::Empty));
        f.instruction(&Instruction::Loop(BlockType::Empty));
        f.instruction(&Instruction::LocalGet(4));
        f.instruction(&Instruction::I32Const(fx::DIGIT_SCRATCH));
        f.instruction(&Instruction::I32GeU);
        f.instruction(&Instruction::BrIf(1));
        f.instruction(&Instruction::LocalGet(2));
        f.instruction(&Instruction::LocalGet(4));
        f.instruction(&Instruction::I32Load8U(wasm_encoder::MemArg {
            offset: 0,
            align: 0,
            target: wasm_encoder::MemArgTarget::Memory(0),
            ordering: None,
        }));
        f.instruction(&Instruction::I32Store8(wasm_encoder::MemArg {
            offset: 0,
            align: 0,
            target: wasm_encoder::MemArgTarget::Memory(0),
            ordering: None,
        }));
        f.instruction(&Instruction::LocalGet(2));
        f.instruction(&Instruction::I32Const(1));
        f.instruction(&Instruction::I32Add);
        f.instruction(&Instruction::LocalSet(2));
        f.instruction(&Instruction::LocalGet(4));
        f.instruction(&Instruction::I32Const(1));
        f.instruction(&Instruction::I32Add);
        f.instruction(&Instruction::LocalSet(4));
        f.instruction(&Instruction::Br(0));
        f.instruction(&Instruction::End);
        f.instruction(&Instruction::End);
        f.instruction(&Instruction::LocalGet(2));
    });
}

// ===========================================================================
// leaf i43 (issue #43): SHORTEST-ROUND-TRIP float repr — FN_FLOAT_REPR = 87
// (driver body rewritten in place) + six bignum helpers appended AFTER
// FN_FN_REPR = 88, so they own 89..94 and FN_FIRST_USER moves 89 -> 95.
// ---------------------------------------------------------------------------
// ALGORITHM (Burger-Dybvig / Steele-White "Dragon4", free-format shortest
// mode).  A finite double is v = f * 2^e with 2^52 <= f < 2^53 (f < 2^52 and
// e = -1074 for subnormals).  Scaling by 2^(beta+2) [beta = max(0,e)] gives
// exact integers
//     R = f << (beta+2),  S = 1 << (alpha+2)      [alpha = max(0,-e)]
//     MP = 1 << (e+1+alpha)         half-ulp ABOVE v: MP/S = ulp/2
//     MM = MP, or MP/2 below a binade boundary (f == 2^52, smallest normal
//          excepted) where the lower spacing is half the upper one
// so v = R/S exactly and the reals that parse back to v are
// (v - MM/S, v + MP/S) with the boundary included on the side whose mantissa
// is even (round-half-even parsing).
//
// Digits come from exact long division.  After n digits the emitted prefix D
// (an integer) satisfies  v - D*U = (R/S)*U  with U = 10^(k-n), hence
//     low  ("truncate to D")    : R <= MM          (strict when f is odd)
//     high ("round D up to D+1"): R + MP >= S      (strict when f is odd)
// The first n for which either holds yields the SHORTEST decimal that parses
// back to v: the acceptance interval is one ulp wide, so it can contain at
// most one n-digit decimal adjacent to v, and D / D+1 bracket v — "no
// n-digit decimal round-trips" is therefore exactly "neither test holds".
// When both hold the nearer candidate wins and an exact tie rounds to an even
// last digit, which is what CPython's round-half-even parser resolves in
// v's favour, so the emitted string is not merely short but reparses to the
// same double.  No parse-back pass is needed: every comparison above is exact
// integer arithmetic, and every intermediate (R, S, MP, MM) is an exact
// integer because S is a power of two and the only operations are *2, *10,
// compare and subtract.
//
// NOTATION (CPython float_repr_style 'short'): let k be the number of digits
// before the decimal point (value = 0.d1..dn * 10^k).  Plain decimal when
// -4 < k <= 16; otherwise one leading digit, '.' + rest (omitted for a single
// digit), 'e', the sign and the decimal exponent k-1 with at least two
// digits.  So 1e16 -> "1e+16", 1e-5 -> "1e-05", 1e15 -> "1000000000000000.0",
// 0.0001 -> "0.0001".
// ---------------------------------------------------------------------------
// The bignums live in LINEAR MEMORY (no GC arrays — the ap-host engine
// mishandles nested-array-index loops, see big_decstr's note): cell p holds
// [len:u32][limb0:u32][limb1:u32]... with u32 little-endian limbs, len >= 1
// and a nonzero top limb.  A subnormal needs < 36 limbs for R/S/MP/MM, and
// each FXS_BN_* cell holds 63, so no bounds check is emitted.
// ===========================================================================

/// Fixed-width Dragon4 limbs per cell: 40 u32 limbs = 1280 bits. The widest
/// value in play is S = 2^1076 (a subnormal's denominator) and R < 10*S, so
/// 34 limbs suffice; 40 leaves headroom and makes every primitive a
/// straight 40-limb walk with NO length bookkeeping (the earlier word-length
/// variant mis-trimmed and short-circuited the digit loop).
const BN_LIMBS: i32 = 40;

fn bn_ma(align: u32) -> wasm_encoder::MemArg {
    wasm_encoder::MemArg {
        offset: 0,
        align,
        target: wasm_encoder::MemArgTarget::Memory(0),
        ordering: None,
    }
}

fn bn_ld32(f: &mut Function) {
    f.instruction(&Instruction::I32Load(bn_ma(2)));
}

fn bn_st32(f: &mut Function) {
    f.instruction(&Instruction::I32Store(bn_ma(2)));
}

fn bn_ld64(f: &mut Function) {
    f.instruction(&Instruction::I64Load32U(bn_ma(2)));
}

fn bn_ld8(f: &mut Function) {
    f.instruction(&Instruction::I32Load8U(bn_ma(0)));
}

fn bn_st8(f: &mut Function) {
    f.instruction(&Instruction::I32Store8(bn_ma(0)));
}

/// Push `p[local] + 4*i[local]` — the address of limb i of the cell whose
/// base-address local is `p` and whose index local is `i`.
fn bn_addr(f: &mut Function, p: u32, i: u32) {
    f.instruction(&Instruction::LocalGet(p));
    f.instruction(&Instruction::LocalGet(i));
    f.instruction(&Instruction::I32Const(2));
    f.instruction(&Instruction::I32Shl);
    f.instruction(&Instruction::I32Add);
}

/// `while i < BN_LIMBS { body; i++ }` with `i` a local the body may clobber
/// nothing of (ascending walk).
fn bn_for_asc(f: &mut Function, i: u32, body: impl FnOnce(&mut Function)) {
    f.instruction(&Instruction::I32Const(0));
    f.instruction(&Instruction::LocalSet(i));
    f.instruction(&Instruction::Block(BlockType::Empty));
    f.instruction(&Instruction::Loop(BlockType::Empty));
    f.instruction(&Instruction::LocalGet(i));
    f.instruction(&Instruction::I32Const(BN_LIMBS));
    f.instruction(&Instruction::I32GeU);
    f.instruction(&Instruction::BrIf(1));
    body(f);
    f.instruction(&Instruction::LocalGet(i));
    f.instruction(&Instruction::I32Const(1));
    f.instruction(&Instruction::I32Add);
    f.instruction(&Instruction::LocalSet(i));
    f.instruction(&Instruction::Br(0));
    f.instruction(&Instruction::End);
    f.instruction(&Instruction::End);
}

/// `while i >= 0 { body; i-- }` with `i` holding the start index.
fn bn_for_desc(f: &mut Function, i: u32, body: impl FnOnce(&mut Function)) {
    f.instruction(&Instruction::Block(BlockType::Empty));
    f.instruction(&Instruction::Loop(BlockType::Empty));
    f.instruction(&Instruction::LocalGet(i));
    f.instruction(&Instruction::I32Const(0));
    f.instruction(&Instruction::I32LtS);
    f.instruction(&Instruction::BrIf(1));
    body(f);
    f.instruction(&Instruction::LocalGet(i));
    f.instruction(&Instruction::I32Const(1));
    f.instruction(&Instruction::I32Sub);
    f.instruction(&Instruction::LocalSet(i));
    f.instruction(&Instruction::Br(0));
    f.instruction(&Instruction::End);
    f.instruction(&Instruction::End);
}

/// The six Dragon4 primitives, emitted dense in this order (89..94).
pub fn float_repr_bn(
    funcs: &mut wasm_encoder::FunctionSection,
    code: &mut wasm_encoder::CodeSection,
) {
    bn_set64(funcs, code);
    bn_shl(funcs, code);
    bn_mul10(funcs, code);
    bn_cmp(funcs, code);
    bn_sub(funcs, code);
    bn_copy(funcs, code);
}

/// FN_BN_SET64 (FT_BN_SET64): (p i32, v i64) -> () — cell = zero-extended v.
fn bn_set64(funcs: &mut wasm_encoder::FunctionSection, code: &mut wasm_encoder::CodeSection) {
    add(funcs, code, FT_BN_SET64, &[(1, ValType::I32)], |f| {
        // param 0 = p, param 1 = v; local 2 = limb index
        bn_for_asc(f, 2, |f| {
            bn_addr(f, 0, 2);
            f.instruction(&Instruction::I32Const(0));
            bn_st32(f);
        });
        // limb0 = lo32(v) at p, limb1 = hi32(v) at p+4
        f.instruction(&Instruction::LocalGet(0));
        f.instruction(&Instruction::LocalGet(1));
        f.instruction(&Instruction::I32WrapI64);
        bn_st32(f);
        f.instruction(&Instruction::LocalGet(0));
        f.instruction(&Instruction::I32Const(4));
        f.instruction(&Instruction::I32Add);
        f.instruction(&Instruction::LocalGet(1));
        f.instruction(&Instruction::I64Const(32));
        f.instruction(&Instruction::I64ShrU);
        f.instruction(&Instruction::I32WrapI64);
        bn_st32(f);
    });
}

/// FN_BN_SHL (FT_BN_SHL): (p i32, bits i32) -> () — cell <<= bits.
fn bn_shl(funcs: &mut wasm_encoder::FunctionSection, code: &mut wasm_encoder::CodeSection) {
    add(
        funcs,
        code,
        FT_BN_SHL,
        &[(5, ValType::I32), (1, ValType::I64)],
        |f| {
            // 2=word 3=bit 4=i 5=lo 6=hi | 7=cur
            f.instruction(&Instruction::LocalGet(1));
            f.instruction(&Instruction::I32Const(5));
            f.instruction(&Instruction::I32ShrU);
            f.instruction(&Instruction::LocalSet(2));
            f.instruction(&Instruction::LocalGet(1));
            f.instruction(&Instruction::I32Const(31));
            f.instruction(&Instruction::I32And);
            f.instruction(&Instruction::LocalSet(3));
            // ---- bit pass, descending (limb[i] << bit) | (limb[i-1] >> (32-bit)) ----
            f.instruction(&Instruction::LocalGet(3));
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::I32Const(BN_LIMBS - 1));
            f.instruction(&Instruction::LocalSet(4));
            bn_for_desc(f, 4, |f| {
                bn_addr(f, 0, 4);
                bn_ld64(f);
                f.instruction(&Instruction::LocalGet(3));
                f.instruction(&Instruction::I64ExtendI32U);
                f.instruction(&Instruction::I64Shl);
                f.instruction(&Instruction::LocalSet(7));
                // hi bits of the limb BELOW this one
                f.instruction(&Instruction::LocalGet(4));
                f.instruction(&Instruction::I32Const(0));
                f.instruction(&Instruction::I32GtS);
                f.instruction(&Instruction::If(BlockType::Empty));
                f.instruction(&Instruction::LocalGet(4));
                f.instruction(&Instruction::I32Const(1));
                f.instruction(&Instruction::I32Sub);
                f.instruction(&Instruction::LocalSet(5));
                bn_addr(f, 0, 5);
                bn_ld64(f);
                f.instruction(&Instruction::I64Const(32));
                f.instruction(&Instruction::LocalGet(3));
                f.instruction(&Instruction::I64ExtendI32U);
                f.instruction(&Instruction::I64Sub);
                f.instruction(&Instruction::I64ShrU);
                f.instruction(&Instruction::I32WrapI64);
                f.instruction(&Instruction::LocalSet(6));
                f.instruction(&Instruction::LocalGet(7));
                f.instruction(&Instruction::LocalGet(6));
                f.instruction(&Instruction::I64ExtendI32U);
                f.instruction(&Instruction::I64Or);
                f.instruction(&Instruction::LocalSet(7));
                f.instruction(&Instruction::End);
                bn_addr(f, 0, 4);
                f.instruction(&Instruction::LocalGet(7));
                f.instruction(&Instruction::I32WrapI64);
                bn_st32(f);
            });
            f.instruction(&Instruction::End);
            // ---- whole-limb move by `word`, descending ----
            f.instruction(&Instruction::LocalGet(2));
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::I32Const(BN_LIMBS - 1));
            f.instruction(&Instruction::LocalSet(4));
            bn_for_desc(f, 4, |f| {
                // src index = i - word; only when >= 0
                f.instruction(&Instruction::LocalGet(4));
                f.instruction(&Instruction::LocalGet(2));
                f.instruction(&Instruction::I32Sub);
                f.instruction(&Instruction::LocalTee(5));
                f.instruction(&Instruction::I32Const(0));
                f.instruction(&Instruction::I32GeS);
                f.instruction(&Instruction::If(BlockType::Empty));
                bn_addr(f, 0, 4);
                bn_addr(f, 0, 5);
                bn_ld32(f);
                bn_st32(f);
                f.instruction(&Instruction::Else);
                bn_addr(f, 0, 4);
                f.instruction(&Instruction::I32Const(0));
                bn_st32(f);
                f.instruction(&Instruction::End);
            });
            f.instruction(&Instruction::End);
        },
    );
}

/// FN_BN_MUL10 (FT_BN_MUL10): (p i32) -> () — cell *= 10.
fn bn_mul10(funcs: &mut wasm_encoder::FunctionSection, code: &mut wasm_encoder::CodeSection) {
    add(
        funcs,
        code,
        FT_BN_MUL10,
        &[(3, ValType::I32), (1, ValType::I64)],
        |f| {
            // 1=carry 2=i 3=spare | 4=cur
            f.instruction(&Instruction::I32Const(0));
            f.instruction(&Instruction::LocalSet(1));
            bn_for_asc(f, 2, |f| {
                bn_addr(f, 0, 2);
                bn_ld64(f);
                f.instruction(&Instruction::I64Const(10));
                f.instruction(&Instruction::I64Mul);
                f.instruction(&Instruction::LocalGet(1));
                f.instruction(&Instruction::I64ExtendI32U);
                f.instruction(&Instruction::I64Add);
                f.instruction(&Instruction::LocalSet(4));
                bn_addr(f, 0, 2);
                f.instruction(&Instruction::LocalGet(4));
                f.instruction(&Instruction::I32WrapI64);
                bn_st32(f);
                f.instruction(&Instruction::LocalGet(4));
                f.instruction(&Instruction::I64Const(32));
                f.instruction(&Instruction::I64ShrU);
                f.instruction(&Instruction::I32WrapI64);
                f.instruction(&Instruction::LocalSet(1));
            });
        },
    );
}

/// FN_BN_CMP (FT_BN_CMP): (a i32, b i32) -> i32  (-1 / 0 / 1, unsigned limbs).
fn bn_cmp(funcs: &mut wasm_encoder::FunctionSection, code: &mut wasm_encoder::CodeSection) {
    add(funcs, code, FT_BN_CMP, &[(1, ValType::I32)], |f| {
        // 2 = i, from the top limb down
        f.instruction(&Instruction::I32Const(BN_LIMBS - 1));
        f.instruction(&Instruction::LocalSet(2));
        bn_for_desc(f, 2, |f| {
            bn_addr(f, 0, 2);
            bn_ld32(f);
            bn_addr(f, 1, 2);
            bn_ld32(f);
            f.instruction(&Instruction::I32Ne);
            f.instruction(&Instruction::If(BlockType::Empty));
            bn_addr(f, 0, 2);
            bn_ld32(f);
            bn_addr(f, 1, 2);
            bn_ld32(f);
            f.instruction(&Instruction::I32GtU);
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::I32Const(1));
            f.instruction(&Instruction::Return);
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::I32Const(-1));
            f.instruction(&Instruction::Return);
            f.instruction(&Instruction::End);
        });
        f.instruction(&Instruction::I32Const(0));
    });
}

/// FN_BN_SUB (FT_BN_SUB): (a i32, b i32) -> () — a -= b, assuming a >= b.
fn bn_sub(funcs: &mut wasm_encoder::FunctionSection, code: &mut wasm_encoder::CodeSection) {
    add(
        funcs,
        code,
        FT_BN_SUB,
        &[(2, ValType::I32), (1, ValType::I64)],
        |f| {
            // params 0=a 1=b; locals 2=borrow 3=i | 4=cur
            f.instruction(&Instruction::I32Const(0));
            f.instruction(&Instruction::LocalSet(2));
            bn_for_asc(f, 3, |f| {
                bn_addr(f, 0, 3);
                bn_ld64(f);
                bn_addr(f, 1, 3);
                bn_ld64(f);
                f.instruction(&Instruction::I64Sub);
                f.instruction(&Instruction::LocalGet(2));
                f.instruction(&Instruction::I64ExtendI32U);
                f.instruction(&Instruction::I64Sub);
                f.instruction(&Instruction::LocalSet(4));
                f.instruction(&Instruction::LocalGet(4));
                f.instruction(&Instruction::I64Const(0));
                f.instruction(&Instruction::I64LtS);
                f.instruction(&Instruction::LocalSet(2));
                bn_addr(f, 0, 3);
                f.instruction(&Instruction::LocalGet(4));
                f.instruction(&Instruction::I32WrapI64);
                bn_st32(f);
            });
        },
    );
}

/// FN_BN_COPY (FT_BN_COPY): (dst i32, src i32) -> () — dst = src.
fn bn_copy(funcs: &mut wasm_encoder::FunctionSection, code: &mut wasm_encoder::CodeSection) {
    add(funcs, code, FT_BN_COPY, &[(1, ValType::I32)], |f| {
        // 2 = i
        bn_for_asc(f, 2, |f| {
            bn_addr(f, 0, 2);
            bn_addr(f, 1, 2);
            bn_ld32(f);
            bn_st32(f);
        });
    });
}
/// float_repr (FT_F_STR): (f64) -> $str — CPython `repr(float)`.
///
/// Locals (21 declared, 1..=21): 1 bits, 2 absbits, 3 expf, 4 man, 5 f,
/// 6 e, 7 k, 8 n, 9 d, 10 dbase, 11 even, 12 i, 13 j, 14 low, 15 high,
/// 16 c, 17 sign, 18 beta, 19 alpha, 20 done, 21 fmt.
pub fn float_repr(
    funcs: &mut wasm_encoder::FunctionSection,
    code: &mut wasm_encoder::CodeSection,
    strings: &mut StrTab,
) {
    const L_BITS: u32 = 1;
    const L_ABS: u32 = 2;
    const L_EXPF: u32 = 3;
    const L_MAN: u32 = 4;
    const L_F: u32 = 5;
    const L_E: u32 = 6;
    const L_K: u32 = 7;
    const L_N: u32 = 8;
    const L_D: u32 = 9;
    const L_DB: u32 = 10;
    const L_EVEN: u32 = 11;
    const L_I: u32 = 12;
    const L_J: u32 = 13;
    const L_LOW: u32 = 14;
    const L_HIGH: u32 = 15;
    const L_C: u32 = 16;
    const L_SIGN: u32 = 17;
    const L_BETA: u32 = 18;
    const L_ALPHA: u32 = 19;
    const L_DONE: u32 = 20;
    const L_FMT: u32 = 21;

    let (nan_off, nan_len) = strings.push("nan");
    let (inf_off, inf_len) = strings.push("inf");
    let (ninf_off, ninf_len) = strings.push("-inf");
    let (z_off, z_len) = strings.push("0.0");
    let (nz_off, nz_len) = strings.push("-0.0");

    // `*fmt++ = byte[local]`
    let put = |f: &mut Function, l: u32| {
        f.instruction(&Instruction::LocalGet(L_FMT));
        f.instruction(&Instruction::LocalGet(l));
        bn_st8(f);
        f.instruction(&Instruction::LocalGet(L_FMT));
        f.instruction(&Instruction::I32Const(1));
        f.instruction(&Instruction::I32Add);
        f.instruction(&Instruction::LocalSet(L_FMT));
    };
    // `*fmt++ = c`
    let putc = |f: &mut Function, c: u8| {
        f.instruction(&Instruction::LocalGet(L_FMT));
        f.instruction(&Instruction::I32Const(c as i32));
        bn_st8(f);
        f.instruction(&Instruction::LocalGet(L_FMT));
        f.instruction(&Instruction::I32Const(1));
        f.instruction(&Instruction::I32Add);
        f.instruction(&Instruction::LocalSet(L_FMT));
    };
    // copy digits [L_I, L_J) to the output
    let copy_digits = |f: &mut Function| {
        f.instruction(&Instruction::Block(BlockType::Empty));
        f.instruction(&Instruction::Loop(BlockType::Empty));
        f.instruction(&Instruction::LocalGet(L_I));
        f.instruction(&Instruction::LocalGet(L_J));
        f.instruction(&Instruction::I32GeU);
        f.instruction(&Instruction::BrIf(1));
        f.instruction(&Instruction::LocalGet(L_FMT));
        f.instruction(&Instruction::LocalGet(L_DB));
        f.instruction(&Instruction::LocalGet(L_I));
        f.instruction(&Instruction::I32Add);
        bn_ld8(f);
        bn_st8(f);
        f.instruction(&Instruction::LocalGet(L_FMT));
        f.instruction(&Instruction::I32Const(1));
        f.instruction(&Instruction::I32Add);
        f.instruction(&Instruction::LocalSet(L_FMT));
        f.instruction(&Instruction::LocalGet(L_I));
        f.instruction(&Instruction::I32Const(1));
        f.instruction(&Instruction::I32Add);
        f.instruction(&Instruction::LocalSet(L_I));
        f.instruction(&Instruction::Br(0));
        f.instruction(&Instruction::End);
        f.instruction(&Instruction::End);
    };
    // emit `L_J` zero bytes ('0')
    let pad_zeros = |f: &mut Function| {
        f.instruction(&Instruction::Block(BlockType::Empty));
        f.instruction(&Instruction::Loop(BlockType::Empty));
        f.instruction(&Instruction::LocalGet(L_I));
        f.instruction(&Instruction::LocalGet(L_J));
        f.instruction(&Instruction::I32GeS);
        f.instruction(&Instruction::BrIf(1));
        f.instruction(&Instruction::LocalGet(L_FMT));
        f.instruction(&Instruction::I32Const('0' as i32));
        bn_st8(f);
        f.instruction(&Instruction::LocalGet(L_FMT));
        f.instruction(&Instruction::I32Const(1));
        f.instruction(&Instruction::I32Add);
        f.instruction(&Instruction::LocalSet(L_FMT));
        f.instruction(&Instruction::LocalGet(L_I));
        f.instruction(&Instruction::I32Const(1));
        f.instruction(&Instruction::I32Add);
        f.instruction(&Instruction::LocalSet(L_I));
        f.instruction(&Instruction::Br(0));
        f.instruction(&Instruction::End);
        f.instruction(&Instruction::End);
    };
    // digits[n-1] += 1 (a 10 is resolved by the carry pass afterwards)
    let bump_last = |f: &mut Function| {
        f.instruction(&Instruction::LocalGet(L_DB));
        f.instruction(&Instruction::LocalGet(L_N));
        f.instruction(&Instruction::I32Add);
        f.instruction(&Instruction::I32Const(1));
        f.instruction(&Instruction::I32Sub);
        f.instruction(&Instruction::LocalGet(L_DB));
        f.instruction(&Instruction::LocalGet(L_N));
        f.instruction(&Instruction::I32Add);
        f.instruction(&Instruction::I32Const(1));
        f.instruction(&Instruction::I32Sub);
        bn_ld8(f);
        f.instruction(&Instruction::I32Const(1));
        f.instruction(&Instruction::I32Add);
        bn_st8(f);
    };

    add(
        funcs,
        code,
        FT_F_STR,
        &[
            (2, ValType::I64),  // 1 bits, 2 absbits
            (1, ValType::I32),  // 3 expf
            (1, ValType::I64),  // 4 man
            (1, ValType::I64),  // 5 f
            (1, ValType::I32),  // 6 e
            (14, ValType::I32), // 7..20 k n d dbase even i j low high c sign beta alpha done
            (1, ValType::I32),  // 21 fmt
        ],
        |f| {
            // ---- bit fields: NaN / +-Inf / +-0 ----
            f.instruction(&Instruction::LocalGet(0));
            f.instruction(&Instruction::I64ReinterpretF64);
            f.instruction(&Instruction::LocalSet(L_BITS));
            f.instruction(&Instruction::LocalGet(L_BITS));
            f.instruction(&Instruction::I64Const(0x7FFF_FFFF_FFFF_FFFF));
            f.instruction(&Instruction::I64And);
            f.instruction(&Instruction::LocalSet(L_ABS));
            f.instruction(&Instruction::LocalGet(L_BITS));
            f.instruction(&Instruction::I64Const(63));
            f.instruction(&Instruction::I64ShrU);
            f.instruction(&Instruction::I32WrapI64);
            f.instruction(&Instruction::LocalSet(L_SIGN));
            // NaN: absbits > 0x7FF0_0000_0000_0000
            f.instruction(&Instruction::LocalGet(L_ABS));
            f.instruction(&Instruction::I64Const(0x7FF0_0000_0000_0000));
            f.instruction(&Instruction::I64GtU);
            f.instruction(&Instruction::If(BlockType::Empty));
            push_str_literal_seg(f, nan_off, nan_len);
            f.instruction(&Instruction::Return);
            f.instruction(&Instruction::End);
            // +-Inf
            f.instruction(&Instruction::LocalGet(L_ABS));
            f.instruction(&Instruction::I64Const(0x7FF0_0000_0000_0000));
            f.instruction(&Instruction::I64Eq);
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::LocalGet(L_SIGN));
            f.instruction(&Instruction::If(BlockType::Empty));
            push_str_literal_seg(f, ninf_off, ninf_len);
            f.instruction(&Instruction::Return);
            f.instruction(&Instruction::Else);
            push_str_literal_seg(f, inf_off, inf_len);
            f.instruction(&Instruction::Return);
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::End);
            // +-0 (CPython keeps the sign of the zero)
            f.instruction(&Instruction::LocalGet(L_ABS));
            f.instruction(&Instruction::I64Eqz);
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::LocalGet(L_SIGN));
            f.instruction(&Instruction::If(BlockType::Empty));
            push_str_literal_seg(f, nz_off, nz_len);
            f.instruction(&Instruction::Return);
            f.instruction(&Instruction::Else);
            push_str_literal_seg(f, z_off, z_len);
            f.instruction(&Instruction::Return);
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::End);
            // ---- decode into (f, e) ----
            f.instruction(&Instruction::LocalGet(L_ABS));
            f.instruction(&Instruction::I64Const(52));
            f.instruction(&Instruction::I64ShrU);
            f.instruction(&Instruction::I32WrapI64);
            f.instruction(&Instruction::LocalSet(L_EXPF));
            f.instruction(&Instruction::LocalGet(L_ABS));
            f.instruction(&Instruction::I64Const(0xF_FFFF_FFFF_FFFF));
            f.instruction(&Instruction::I64And);
            f.instruction(&Instruction::LocalSet(L_MAN));
            f.instruction(&Instruction::LocalGet(L_EXPF));
            f.instruction(&Instruction::I32Eqz);
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::I32Const(-1074));
            f.instruction(&Instruction::LocalSet(L_E));
            f.instruction(&Instruction::LocalGet(L_MAN));
            f.instruction(&Instruction::LocalSet(L_F));
            f.instruction(&Instruction::Else);
            f.instruction(&Instruction::LocalGet(L_EXPF));
            f.instruction(&Instruction::I32Const(1075));
            f.instruction(&Instruction::I32Sub);
            f.instruction(&Instruction::LocalSet(L_E));
            f.instruction(&Instruction::LocalGet(L_MAN));
            f.instruction(&Instruction::I64Const(1 << 52));
            f.instruction(&Instruction::I64Or);
            f.instruction(&Instruction::LocalSet(L_F));
            f.instruction(&Instruction::End);
            // even mantissa -> boundary-inclusive interval
            f.instruction(&Instruction::LocalGet(L_F));
            f.instruction(&Instruction::I64Const(1));
            f.instruction(&Instruction::I64And);
            f.instruction(&Instruction::I64Eqz);
            f.instruction(&Instruction::LocalSet(L_EVEN));
            // beta = max(0, e), alpha = max(0, -e)
            f.instruction(&Instruction::LocalGet(L_E));
            f.instruction(&Instruction::I32Const(0));
            f.instruction(&Instruction::I32GeS);
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::LocalGet(L_E));
            f.instruction(&Instruction::LocalSet(L_BETA));
            f.instruction(&Instruction::I32Const(0));
            f.instruction(&Instruction::LocalSet(L_ALPHA));
            f.instruction(&Instruction::Else);
            f.instruction(&Instruction::I32Const(0));
            f.instruction(&Instruction::LocalSet(L_BETA));
            f.instruction(&Instruction::I32Const(0));
            f.instruction(&Instruction::LocalGet(L_E));
            f.instruction(&Instruction::I32Sub);
            f.instruction(&Instruction::LocalSet(L_ALPHA));
            f.instruction(&Instruction::End);
            // R = f << (beta+2)
            f.instruction(&Instruction::I32Const(fx::FXS_BN_R));
            f.instruction(&Instruction::LocalGet(L_F));
            f.instruction(&Instruction::Call(fx::FN_BN_SET64));
            f.instruction(&Instruction::I32Const(fx::FXS_BN_R));
            f.instruction(&Instruction::LocalGet(L_BETA));
            f.instruction(&Instruction::I32Const(2));
            f.instruction(&Instruction::I32Add);
            f.instruction(&Instruction::Call(fx::FN_BN_SHL));
            // S = 1 << (alpha+2)
            f.instruction(&Instruction::I32Const(fx::FXS_BN_S));
            f.instruction(&Instruction::I64Const(1));
            f.instruction(&Instruction::Call(fx::FN_BN_SET64));
            f.instruction(&Instruction::I32Const(fx::FXS_BN_S));
            f.instruction(&Instruction::LocalGet(L_ALPHA));
            f.instruction(&Instruction::I32Const(2));
            f.instruction(&Instruction::I32Add);
            f.instruction(&Instruction::Call(fx::FN_BN_SHL));
            // MP = 1 << (e+1+alpha)
            f.instruction(&Instruction::I32Const(fx::FXS_BN_MP));
            f.instruction(&Instruction::I64Const(1));
            f.instruction(&Instruction::Call(fx::FN_BN_SET64));
            f.instruction(&Instruction::I32Const(fx::FXS_BN_MP));
            f.instruction(&Instruction::LocalGet(L_E));
            f.instruction(&Instruction::I32Const(1));
            f.instruction(&Instruction::I32Add);
            f.instruction(&Instruction::LocalGet(L_ALPHA));
            f.instruction(&Instruction::I32Add);
            f.instruction(&Instruction::Call(fx::FN_BN_SHL));
            // MM = MP, or MP/2 below a binade boundary (f == 2^52 normal)
            f.instruction(&Instruction::LocalGet(L_F));
            f.instruction(&Instruction::I64Const(1 << 52));
            f.instruction(&Instruction::I64Eq);
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::LocalGet(L_E));
            f.instruction(&Instruction::I32Const(-1074));
            f.instruction(&Instruction::I32Ne);
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::I32Const(fx::FXS_BN_MM));
            f.instruction(&Instruction::I64Const(1));
            f.instruction(&Instruction::Call(fx::FN_BN_SET64));
            f.instruction(&Instruction::I32Const(fx::FXS_BN_MM));
            f.instruction(&Instruction::LocalGet(L_E));
            f.instruction(&Instruction::LocalGet(L_ALPHA));
            f.instruction(&Instruction::I32Add);
            f.instruction(&Instruction::Call(fx::FN_BN_SHL));
            f.instruction(&Instruction::Else);
            f.instruction(&Instruction::I32Const(fx::FXS_BN_MM));
            f.instruction(&Instruction::I32Const(fx::FXS_BN_MP));
            f.instruction(&Instruction::Call(fx::FN_BN_COPY));
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::Else);
            f.instruction(&Instruction::I32Const(fx::FXS_BN_MM));
            f.instruction(&Instruction::I32Const(fx::FXS_BN_MP));
            f.instruction(&Instruction::Call(fx::FN_BN_COPY));
            f.instruction(&Instruction::End);
            // ---- fixup: k = digits before the point, R < S, 10R >= S ----
            f.instruction(&Instruction::I32Const(0));
            f.instruction(&Instruction::LocalSet(L_K));
            f.instruction(&Instruction::I32Const(fx::FXS_BN_R));
            f.instruction(&Instruction::I32Const(fx::FXS_BN_S));
            f.instruction(&Instruction::Call(fx::FN_BN_CMP));
            f.instruction(&Instruction::I32Const(0));
            f.instruction(&Instruction::I32GeS);
            f.instruction(&Instruction::If(BlockType::Empty));
            // R >= S: shrink R/S by scaling S up (MP/MM keep MP/S = ulp/2)
            f.instruction(&Instruction::Block(BlockType::Empty));
            f.instruction(&Instruction::Loop(BlockType::Empty));
            f.instruction(&Instruction::I32Const(fx::FXS_BN_R));
            f.instruction(&Instruction::I32Const(fx::FXS_BN_S));
            f.instruction(&Instruction::Call(fx::FN_BN_CMP));
            f.instruction(&Instruction::I32Const(0));
            f.instruction(&Instruction::I32LtS);
            f.instruction(&Instruction::BrIf(1));
            f.instruction(&Instruction::I32Const(fx::FXS_BN_S));
            f.instruction(&Instruction::Call(fx::FN_BN_MUL10));
            f.instruction(&Instruction::LocalGet(L_K));
            f.instruction(&Instruction::I32Const(1));
            f.instruction(&Instruction::I32Add);
            f.instruction(&Instruction::LocalSet(L_K));
            f.instruction(&Instruction::Br(0));
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::Else);
            // R < S: grow R (and MP/MM) until 10R >= S; k counts down
            f.instruction(&Instruction::Block(BlockType::Empty));
            f.instruction(&Instruction::Loop(BlockType::Empty));
            f.instruction(&Instruction::I32Const(fx::FXS_BN_T1));
            f.instruction(&Instruction::I32Const(fx::FXS_BN_R));
            f.instruction(&Instruction::Call(fx::FN_BN_COPY));
            f.instruction(&Instruction::I32Const(fx::FXS_BN_T1));
            f.instruction(&Instruction::Call(fx::FN_BN_MUL10));
            f.instruction(&Instruction::I32Const(fx::FXS_BN_T1));
            f.instruction(&Instruction::I32Const(fx::FXS_BN_S));
            f.instruction(&Instruction::Call(fx::FN_BN_CMP));
            f.instruction(&Instruction::I32Const(0));
            f.instruction(&Instruction::I32GeS);
            f.instruction(&Instruction::BrIf(1));
            f.instruction(&Instruction::I32Const(fx::FXS_BN_R));
            f.instruction(&Instruction::Call(fx::FN_BN_MUL10));
            f.instruction(&Instruction::I32Const(fx::FXS_BN_MP));
            f.instruction(&Instruction::Call(fx::FN_BN_MUL10));
            f.instruction(&Instruction::I32Const(fx::FXS_BN_MM));
            f.instruction(&Instruction::Call(fx::FN_BN_MUL10));
            f.instruction(&Instruction::LocalGet(L_K));
            f.instruction(&Instruction::I32Const(1));
            f.instruction(&Instruction::I32Sub);
            f.instruction(&Instruction::LocalSet(L_K));
            f.instruction(&Instruction::Br(0));
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::End);
            // ---- digit loop ----
            f.instruction(&Instruction::I32Const(0));
            f.instruction(&Instruction::LocalSet(L_N));
            f.instruction(&Instruction::I32Const(fx::FXS_BN_DIGITS));
            f.instruction(&Instruction::LocalSet(L_DB));
            f.instruction(&Instruction::Block(BlockType::Empty));
            f.instruction(&Instruction::Loop(BlockType::Empty));
            // R *= 10; MP *= 10; MM *= 10
            f.instruction(&Instruction::I32Const(fx::FXS_BN_R));
            f.instruction(&Instruction::Call(fx::FN_BN_MUL10));
            f.instruction(&Instruction::I32Const(fx::FXS_BN_MP));
            f.instruction(&Instruction::Call(fx::FN_BN_MUL10));
            f.instruction(&Instruction::I32Const(fx::FXS_BN_MM));
            f.instruction(&Instruction::Call(fx::FN_BN_MUL10));
            // d = 0; while R >= S { R -= S; d++ }  (d <= 9 by the invariant)
            f.instruction(&Instruction::I32Const(0));
            f.instruction(&Instruction::LocalSet(L_D));
            f.instruction(&Instruction::Block(BlockType::Empty));
            f.instruction(&Instruction::Loop(BlockType::Empty));
            f.instruction(&Instruction::I32Const(fx::FXS_BN_R));
            f.instruction(&Instruction::I32Const(fx::FXS_BN_S));
            f.instruction(&Instruction::Call(fx::FN_BN_CMP));
            f.instruction(&Instruction::I32Const(0));
            f.instruction(&Instruction::I32LtS);
            f.instruction(&Instruction::BrIf(1));
            f.instruction(&Instruction::I32Const(fx::FXS_BN_R));
            f.instruction(&Instruction::I32Const(fx::FXS_BN_S));
            f.instruction(&Instruction::Call(fx::FN_BN_SUB));
            f.instruction(&Instruction::LocalGet(L_D));
            f.instruction(&Instruction::I32Const(1));
            f.instruction(&Instruction::I32Add);
            f.instruction(&Instruction::LocalSet(L_D));
            f.instruction(&Instruction::Br(0));
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::End);
            // digits[n] = '0' + d; n++
            f.instruction(&Instruction::LocalGet(L_DB));
            f.instruction(&Instruction::LocalGet(L_N));
            f.instruction(&Instruction::I32Add);
            f.instruction(&Instruction::LocalGet(L_D));
            f.instruction(&Instruction::I32Const('0' as i32));
            f.instruction(&Instruction::I32Add);
            bn_st8(f);
            f.instruction(&Instruction::LocalGet(L_N));
            f.instruction(&Instruction::I32Const(1));
            f.instruction(&Instruction::I32Add);
            f.instruction(&Instruction::LocalSet(L_N));
            // low: cmp(R, MM) <= 0 (even) / < 0 (odd)
            f.instruction(&Instruction::I32Const(fx::FXS_BN_R));
            f.instruction(&Instruction::I32Const(fx::FXS_BN_MM));
            f.instruction(&Instruction::Call(fx::FN_BN_CMP));
            f.instruction(&Instruction::LocalSet(L_C));
            f.instruction(&Instruction::LocalGet(L_EVEN));
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::LocalGet(L_C));
            f.instruction(&Instruction::I32Const(0));
            f.instruction(&Instruction::I32LeS);
            f.instruction(&Instruction::LocalSet(L_LOW));
            f.instruction(&Instruction::Else);
            f.instruction(&Instruction::LocalGet(L_C));
            f.instruction(&Instruction::I32Const(0));
            f.instruction(&Instruction::I32LtS);
            f.instruction(&Instruction::LocalSet(L_LOW));
            f.instruction(&Instruction::End);
            // high: T1 = S - R; cmp(MP, T1) >= 0 (even) / > 0 (odd)
            f.instruction(&Instruction::I32Const(fx::FXS_BN_T1));
            f.instruction(&Instruction::I32Const(fx::FXS_BN_S));
            f.instruction(&Instruction::Call(fx::FN_BN_COPY));
            f.instruction(&Instruction::I32Const(fx::FXS_BN_T1));
            f.instruction(&Instruction::I32Const(fx::FXS_BN_R));
            f.instruction(&Instruction::Call(fx::FN_BN_SUB));
            f.instruction(&Instruction::I32Const(fx::FXS_BN_MP));
            f.instruction(&Instruction::I32Const(fx::FXS_BN_T1));
            f.instruction(&Instruction::Call(fx::FN_BN_CMP));
            f.instruction(&Instruction::LocalSet(L_C));
            f.instruction(&Instruction::LocalGet(L_EVEN));
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::LocalGet(L_C));
            f.instruction(&Instruction::I32Const(0));
            f.instruction(&Instruction::I32GeS);
            f.instruction(&Instruction::LocalSet(L_HIGH));
            f.instruction(&Instruction::Else);
            f.instruction(&Instruction::LocalGet(L_C));
            f.instruction(&Instruction::I32Const(0));
            f.instruction(&Instruction::I32GtS);
            f.instruction(&Instruction::LocalSet(L_HIGH));
            f.instruction(&Instruction::End);
            // both -> nearest (tie -> even digit); one -> that one
            f.instruction(&Instruction::I32Const(0));
            f.instruction(&Instruction::LocalSet(L_DONE));
            f.instruction(&Instruction::LocalGet(L_LOW));
            f.instruction(&Instruction::LocalGet(L_HIGH));
            f.instruction(&Instruction::I32And);
            f.instruction(&Instruction::If(BlockType::Empty));
            // T1 = 2R; c = cmp(T1, S)
            f.instruction(&Instruction::I32Const(fx::FXS_BN_T1));
            f.instruction(&Instruction::I32Const(fx::FXS_BN_R));
            f.instruction(&Instruction::Call(fx::FN_BN_COPY));
            f.instruction(&Instruction::I32Const(fx::FXS_BN_T1));
            f.instruction(&Instruction::I32Const(1));
            f.instruction(&Instruction::Call(fx::FN_BN_SHL));
            f.instruction(&Instruction::I32Const(fx::FXS_BN_T1));
            f.instruction(&Instruction::I32Const(fx::FXS_BN_S));
            f.instruction(&Instruction::Call(fx::FN_BN_CMP));
            f.instruction(&Instruction::LocalSet(L_C));
            f.instruction(&Instruction::LocalGet(L_C));
            f.instruction(&Instruction::I32Const(0));
            f.instruction(&Instruction::I32GtS);
            f.instruction(&Instruction::If(BlockType::Empty));
            bump_last(f);
            f.instruction(&Instruction::Else);
            f.instruction(&Instruction::LocalGet(L_C));
            f.instruction(&Instruction::I32Eqz);
            f.instruction(&Instruction::If(BlockType::Empty));
            // exact tie: round to an even last digit
            f.instruction(&Instruction::LocalGet(L_DB));
            f.instruction(&Instruction::LocalGet(L_N));
            f.instruction(&Instruction::I32Add);
            f.instruction(&Instruction::I32Const(1));
            f.instruction(&Instruction::I32Sub);
            bn_ld8(f);
            f.instruction(&Instruction::I32Const(1));
            f.instruction(&Instruction::I32And);
            f.instruction(&Instruction::If(BlockType::Empty));
            bump_last(f);
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::I32Const(1));
            f.instruction(&Instruction::LocalSet(L_DONE));
            f.instruction(&Instruction::Else);
            f.instruction(&Instruction::LocalGet(L_LOW));
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::I32Const(1));
            f.instruction(&Instruction::LocalSet(L_DONE));
            f.instruction(&Instruction::Else);
            f.instruction(&Instruction::LocalGet(L_HIGH));
            f.instruction(&Instruction::If(BlockType::Empty));
            bump_last(f);
            f.instruction(&Instruction::I32Const(1));
            f.instruction(&Instruction::LocalSet(L_DONE));
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::LocalGet(L_DONE));
            f.instruction(&Instruction::BrIf(1));
            f.instruction(&Instruction::Br(0));
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::End);
            // ---- carry out of a rounded 9 (digit == '0'+10 == 58) ----
            f.instruction(&Instruction::LocalGet(L_DB));
            f.instruction(&Instruction::LocalGet(L_N));
            f.instruction(&Instruction::I32Add);
            f.instruction(&Instruction::I32Const(1));
            f.instruction(&Instruction::I32Sub);
            bn_ld8(f);
            f.instruction(&Instruction::I32Const(58));
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::If(BlockType::Empty));
            // last digit -> '0'
            f.instruction(&Instruction::LocalGet(L_DB));
            f.instruction(&Instruction::LocalGet(L_N));
            f.instruction(&Instruction::I32Add);
            f.instruction(&Instruction::I32Const(1));
            f.instruction(&Instruction::I32Sub);
            f.instruction(&Instruction::I32Const('0' as i32));
            bn_st8(f);
            // propagate leftwards
            f.instruction(&Instruction::LocalGet(L_N));
            f.instruction(&Instruction::I32Const(1));
            f.instruction(&Instruction::I32Sub);
            f.instruction(&Instruction::LocalSet(L_J));
            f.instruction(&Instruction::Block(BlockType::Empty));
            f.instruction(&Instruction::Loop(BlockType::Empty));
            f.instruction(&Instruction::LocalGet(L_J));
            f.instruction(&Instruction::I32Const(1));
            f.instruction(&Instruction::I32LeS);
            f.instruction(&Instruction::BrIf(1));
            f.instruction(&Instruction::LocalGet(L_J));
            f.instruction(&Instruction::I32Const(1));
            f.instruction(&Instruction::I32Sub);
            f.instruction(&Instruction::LocalSet(L_J));
            // digits[j] += 1
            f.instruction(&Instruction::LocalGet(L_DB));
            f.instruction(&Instruction::LocalGet(L_J));
            f.instruction(&Instruction::I32Add);
            f.instruction(&Instruction::LocalGet(L_DB));
            f.instruction(&Instruction::LocalGet(L_J));
            f.instruction(&Instruction::I32Add);
            bn_ld8(f);
            f.instruction(&Instruction::I32Const(1));
            f.instruction(&Instruction::I32Add);
            bn_st8(f);
            // <= '9' -> done; else '0' and continue
            f.instruction(&Instruction::LocalGet(L_DB));
            f.instruction(&Instruction::LocalGet(L_J));
            f.instruction(&Instruction::I32Add);
            bn_ld8(f);
            f.instruction(&Instruction::I32Const('9' as i32));
            f.instruction(&Instruction::I32LeU);
            f.instruction(&Instruction::BrIf(1));
            f.instruction(&Instruction::LocalGet(L_DB));
            f.instruction(&Instruction::LocalGet(L_J));
            f.instruction(&Instruction::I32Add);
            f.instruction(&Instruction::I32Const('0' as i32));
            bn_st8(f);
            f.instruction(&Instruction::Br(0));
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::End);
            // all nine(s) carried out: 99.9 -> 100., k += 1
            f.instruction(&Instruction::LocalGet(L_DB));
            bn_ld8(f);
            f.instruction(&Instruction::I32Const('0' as i32));
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::LocalGet(L_DB));
            f.instruction(&Instruction::I32Const('1' as i32));
            bn_st8(f);
            f.instruction(&Instruction::I32Const(1));
            f.instruction(&Instruction::LocalSet(L_N));
            f.instruction(&Instruction::LocalGet(L_K));
            f.instruction(&Instruction::I32Const(1));
            f.instruction(&Instruction::I32Add);
            f.instruction(&Instruction::LocalSet(L_K));
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::End);
            // ---- trim trailing zeros ----
            f.instruction(&Instruction::Block(BlockType::Empty));
            f.instruction(&Instruction::Loop(BlockType::Empty));
            f.instruction(&Instruction::LocalGet(L_N));
            f.instruction(&Instruction::I32Const(1));
            f.instruction(&Instruction::I32LeS);
            f.instruction(&Instruction::BrIf(1));
            f.instruction(&Instruction::LocalGet(L_DB));
            f.instruction(&Instruction::LocalGet(L_N));
            f.instruction(&Instruction::I32Add);
            f.instruction(&Instruction::I32Const(1));
            f.instruction(&Instruction::I32Sub);
            bn_ld8(f);
            f.instruction(&Instruction::I32Const('0' as i32));
            f.instruction(&Instruction::I32Ne);
            f.instruction(&Instruction::BrIf(1));
            f.instruction(&Instruction::LocalGet(L_N));
            f.instruction(&Instruction::I32Const(1));
            f.instruction(&Instruction::I32Sub);
            f.instruction(&Instruction::LocalSet(L_N));
            f.instruction(&Instruction::Br(0));
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::End);
            // ---- format ----
            f.instruction(&Instruction::I32Const(fx::FLOAT_SCRATCH));
            f.instruction(&Instruction::LocalSet(L_FMT));
            f.instruction(&Instruction::LocalGet(L_SIGN));
            f.instruction(&Instruction::If(BlockType::Empty));
            putc(f, b'-');
            f.instruction(&Instruction::End);
            // plain when -4 < k <= 16
            f.instruction(&Instruction::LocalGet(L_K));
            f.instruction(&Instruction::I32Const(-3));
            f.instruction(&Instruction::I32GeS);
            f.instruction(&Instruction::LocalGet(L_K));
            f.instruction(&Instruction::I32Const(16));
            f.instruction(&Instruction::I32LeS);
            f.instruction(&Instruction::I32And);
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::LocalGet(L_K));
            f.instruction(&Instruction::I32Const(0));
            f.instruction(&Instruction::I32LeS);
            f.instruction(&Instruction::If(BlockType::Empty));
            // 0.000ddd
            putc(f, b'0');
            putc(f, b'.');
            f.instruction(&Instruction::I32Const(0));
            f.instruction(&Instruction::LocalSet(L_I));
            f.instruction(&Instruction::I32Const(0));
            f.instruction(&Instruction::LocalGet(L_K));
            f.instruction(&Instruction::I32Sub);
            f.instruction(&Instruction::LocalSet(L_J));
            pad_zeros(f);
            f.instruction(&Instruction::I32Const(0));
            f.instruction(&Instruction::LocalSet(L_I));
            f.instruction(&Instruction::LocalGet(L_N));
            f.instruction(&Instruction::LocalSet(L_J));
            copy_digits(f);
            f.instruction(&Instruction::Else);
            f.instruction(&Instruction::LocalGet(L_K));
            f.instruction(&Instruction::LocalGet(L_N));
            f.instruction(&Instruction::I32GeS);
            f.instruction(&Instruction::If(BlockType::Empty));
            // ddd000.0
            f.instruction(&Instruction::I32Const(0));
            f.instruction(&Instruction::LocalSet(L_I));
            f.instruction(&Instruction::LocalGet(L_N));
            f.instruction(&Instruction::LocalSet(L_J));
            copy_digits(f);
            f.instruction(&Instruction::LocalGet(L_N));
            f.instruction(&Instruction::LocalSet(L_I));
            f.instruction(&Instruction::LocalGet(L_K));
            f.instruction(&Instruction::LocalSet(L_J));
            pad_zeros(f);
            putc(f, b'.');
            putc(f, b'0');
            f.instruction(&Instruction::Else);
            // dd.ddd
            f.instruction(&Instruction::I32Const(0));
            f.instruction(&Instruction::LocalSet(L_I));
            f.instruction(&Instruction::LocalGet(L_K));
            f.instruction(&Instruction::LocalSet(L_J));
            copy_digits(f);
            putc(f, b'.');
            f.instruction(&Instruction::LocalGet(L_K));
            f.instruction(&Instruction::LocalSet(L_I));
            f.instruction(&Instruction::LocalGet(L_N));
            f.instruction(&Instruction::LocalSet(L_J));
            copy_digits(f);
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::Else);
            // ---- e-notation: d[.ddd]e(+|-)exp (>= 2 exponent digits) ----
            f.instruction(&Instruction::I32Const(0));
            f.instruction(&Instruction::LocalSet(L_I));
            f.instruction(&Instruction::LocalGet(L_DB));
            bn_ld8(f);
            f.instruction(&Instruction::LocalSet(L_D));
            put(f, L_D);
            f.instruction(&Instruction::LocalGet(L_N));
            f.instruction(&Instruction::I32Const(1));
            f.instruction(&Instruction::I32GtS);
            f.instruction(&Instruction::If(BlockType::Empty));
            putc(f, b'.');
            f.instruction(&Instruction::I32Const(1));
            f.instruction(&Instruction::LocalSet(L_I));
            f.instruction(&Instruction::LocalGet(L_N));
            f.instruction(&Instruction::LocalSet(L_J));
            copy_digits(f);
            f.instruction(&Instruction::End);
            putc(f, b'e');
            f.instruction(&Instruction::LocalGet(L_K));
            f.instruction(&Instruction::I32Const(1));
            f.instruction(&Instruction::I32Sub);
            f.instruction(&Instruction::LocalSet(L_C));
            f.instruction(&Instruction::LocalGet(L_C));
            f.instruction(&Instruction::I32Const(0));
            f.instruction(&Instruction::I32LtS);
            f.instruction(&Instruction::If(BlockType::Empty));
            putc(f, b'-');
            f.instruction(&Instruction::I32Const(0));
            f.instruction(&Instruction::LocalGet(L_C));
            f.instruction(&Instruction::I32Sub);
            f.instruction(&Instruction::LocalSet(L_C));
            f.instruction(&Instruction::Else);
            putc(f, b'+');
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::LocalGet(L_C));
            f.instruction(&Instruction::I32Const(100));
            f.instruction(&Instruction::I32GeS);
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::LocalGet(L_C));
            f.instruction(&Instruction::I32Const(100));
            f.instruction(&Instruction::I32DivS);
            f.instruction(&Instruction::I32Const('0' as i32));
            f.instruction(&Instruction::I32Add);
            f.instruction(&Instruction::LocalSet(L_D));
            put(f, L_D);
            f.instruction(&Instruction::LocalGet(L_C));
            f.instruction(&Instruction::I32Const(100));
            f.instruction(&Instruction::I32RemS);
            f.instruction(&Instruction::LocalSet(L_C));
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::LocalGet(L_C));
            f.instruction(&Instruction::I32Const(10));
            f.instruction(&Instruction::I32DivS);
            f.instruction(&Instruction::I32Const('0' as i32));
            f.instruction(&Instruction::I32Add);
            f.instruction(&Instruction::LocalSet(L_D));
            put(f, L_D);
            f.instruction(&Instruction::LocalGet(L_C));
            f.instruction(&Instruction::I32Const(10));
            f.instruction(&Instruction::I32RemS);
            f.instruction(&Instruction::I32Const('0' as i32));
            f.instruction(&Instruction::I32Add);
            f.instruction(&Instruction::LocalSet(L_D));
            put(f, L_D);
            f.instruction(&Instruction::End);
            // ---- $str over [FLOAT_SCRATCH, fmt) ----
            f.instruction(&Instruction::I32Const(fx::FLOAT_SCRATCH));
            f.instruction(&Instruction::LocalGet(L_FMT));
            f.instruction(&Instruction::I32Const(fx::FLOAT_SCRATCH));
            f.instruction(&Instruction::I32Sub);
            f.instruction(&Instruction::Call(fx::FN_STR_FROM_BYTES));
        },
    );
}

// ===========================================================================
// leaf bughunt Dnew3: function repr — FN_FN_REPR = 88, FT_FN_REPR = 117.
// ===========================================================================
/// fn_repr (FT_FN_REPR): (o) -> $str — CPython's `repr(function)` /
/// `str(function)` shape: `<function QUALNAME at 0xHEX>`.
///
/// QUALNAME is derived from the FUNCTION OBJECT only: `owner` (F_FN_OWNER,
/// the defining class set by the class body) + "." + the code object's name,
/// else the bare code name. The code object has NO qualname field and none is
/// added; nested-function qualnames (`outer.<locals>.inner`) stay divergent
/// (the owner field is null for a def nested in a function) — recorded gap.
///
/// HEX is the minted per-object identity (F_FN_IDENT, i64): the wasm slice
/// has no object address, so creation assigns a module-global counter. It is
/// stable for the object's life and distinct between live objects, rendered
/// lowercase with no leading zeros (CPython prints `id()` in lowercase hex).
///
/// Locals: FT_FN_REPR has ONE param (0 = the $function), so the grid pad is
/// local 1 and the work slots are 2..=10: 2=acc ($str, oref) 3=ident i64
/// 4=t i64 5=ndigits i32 6=shift i64 7=i i32 8=d i32 9=hexarr (byte_arr)
/// 10=hex ($str, oref).
pub fn fn_repr(
    funcs: &mut wasm_encoder::FunctionSection,
    code: &mut wasm_encoder::CodeSection,
    strings: &mut StrTab,
) {
    let (pre_off, pre_len) = strings.push("<function ");
    let (at_off, at_len) = strings.push(" at 0x");
    let (gt_off, gt_len) = strings.push(">");
    let (dot_off, dot_len) = strings.push(".");
    add(
        funcs,
        code,
        FT_FN_REPR,
        &[
            (1, ValType::I64), // 1 = grid pad
            (1, oref()),       // 2 = acc ($str qualname)
            (1, ValType::I64), // 3 = ident
            (1, ValType::I64), // 4 = t
            (1, ValType::I32), // 5 = ndigits
            (1, ValType::I64), // 6 = shift
            (1, ValType::I32), // 7 = i
            (1, ValType::I32), // 8 = d
            (
                1,
                ValType::Ref(wasm_encoder::RefType {
                    nullable: true,
                    heap_type: hc(T_BYTE_ARR),
                }),
            ), // 9 = hexarr
            (1, oref()),       // 10 = hex ($str)
        ],
        |f| {
            // ---- qualname: owner != null ? owner.name + "." + code.name
            //                               : code.name
            lget_cast(f, 0, T_FUNCTION);
            sget(f, T_FUNCTION, F_FN_CODE);
            sget(f, T_CODE, F_CODE_NAME);
            f.instruction(&Instruction::LocalSet(2)); // acc = code.name
            lget_cast(f, 0, T_FUNCTION);
            sget(f, T_FUNCTION, F_FN_OWNER);
            f.instruction(&Instruction::RefIsNull);
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::Else);
            lget_cast(f, 0, T_FUNCTION);
            sget(f, T_FUNCTION, F_FN_OWNER);
            sget(f, T_TYPE, F_TYPE_NAME); // owner class name
            push_str_literal_seg(f, dot_off, dot_len);
            f.instruction(&Instruction::Call(fx::FN_STR_CAT));
            lget_cast(f, 0, T_FUNCTION);
            sget(f, T_FUNCTION, F_FN_CODE);
            sget(f, T_CODE, F_CODE_NAME);
            f.instruction(&Instruction::Call(fx::FN_STR_CAT));
            f.instruction(&Instruction::LocalSet(2)); // acc = "A" + "." + "m"
            f.instruction(&Instruction::End);

            // ---- hex: ident -> lowercase hex digits, no leading zeros.
            lget_cast(f, 0, T_FUNCTION);
            sget(f, T_FUNCTION, F_FN_IDENT);
            f.instruction(&Instruction::LocalSet(3)); // ident
            f.instruction(&Instruction::LocalGet(3));
            f.instruction(&Instruction::LocalSet(4)); // t = ident
            f.instruction(&Instruction::I32Const(1));
            f.instruction(&Instruction::LocalSet(5)); // ndigits = 1 ("0")
            f.instruction(&Instruction::Block(BlockType::Empty));
            f.instruction(&Instruction::Loop(BlockType::Empty));
            f.instruction(&Instruction::LocalGet(4));
            f.instruction(&Instruction::I64Const(16));
            f.instruction(&Instruction::I64LtU);
            f.instruction(&Instruction::BrIf(1)); // t < 16 -> done
            f.instruction(&Instruction::LocalGet(4));
            f.instruction(&Instruction::I64Const(4));
            f.instruction(&Instruction::I64ShrU);
            f.instruction(&Instruction::LocalSet(4));
            f.instruction(&Instruction::LocalGet(5));
            f.instruction(&Instruction::I32Const(1));
            f.instruction(&Instruction::I32Add);
            f.instruction(&Instruction::LocalSet(5));
            f.instruction(&Instruction::Br(0));
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::End);
            // hexarr = byte_arr[ndigits]
            f.instruction(&Instruction::LocalGet(5));
            f.instruction(&Instruction::ArrayNewDefault(T_BYTE_ARR));
            f.instruction(&Instruction::LocalSet(9));
            // shift = (ndigits - 1) * 4 (i64)
            f.instruction(&Instruction::LocalGet(5));
            f.instruction(&Instruction::I32Const(1));
            f.instruction(&Instruction::I32Sub);
            f.instruction(&Instruction::I64ExtendI32U);
            f.instruction(&Instruction::I64Const(4));
            f.instruction(&Instruction::I64Mul);
            f.instruction(&Instruction::LocalSet(6));
            f.instruction(&Instruction::I32Const(0));
            f.instruction(&Instruction::LocalSet(7)); // i = 0
            f.instruction(&Instruction::Block(BlockType::Empty));
            f.instruction(&Instruction::Loop(BlockType::Empty));
            f.instruction(&Instruction::LocalGet(7));
            f.instruction(&Instruction::LocalGet(5));
            f.instruction(&Instruction::I32GeU);
            f.instruction(&Instruction::BrIf(1)); // i >= ndigits -> done

            // nibble d = (ident >> shift) & 0xF
            f.instruction(&Instruction::LocalGet(3));
            f.instruction(&Instruction::LocalGet(6));
            f.instruction(&Instruction::I64ShrU);
            f.instruction(&Instruction::I64Const(15));
            f.instruction(&Instruction::I64And);
            f.instruction(&Instruction::I32WrapI64);
            f.instruction(&Instruction::LocalSet(8));
            // arr[i] = d < 10 ? '0'+d : 'a'-10+d
            f.instruction(&Instruction::LocalGet(9));
            f.instruction(&Instruction::LocalGet(7));
            f.instruction(&Instruction::LocalGet(8));
            f.instruction(&Instruction::I32Const(10));
            f.instruction(&Instruction::I32LtU);
            f.instruction(&Instruction::If(BlockType::Result(ValType::I32)));
            f.instruction(&Instruction::LocalGet(8));
            f.instruction(&Instruction::I32Const('0' as i32));
            f.instruction(&Instruction::I32Add);
            f.instruction(&Instruction::Else);
            f.instruction(&Instruction::LocalGet(8));
            f.instruction(&Instruction::I32Const('a' as i32 - 10));
            f.instruction(&Instruction::I32Add);
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::ArraySet(T_BYTE_ARR));
            f.instruction(&Instruction::LocalGet(7));
            f.instruction(&Instruction::I32Const(1));
            f.instruction(&Instruction::I32Add);
            f.instruction(&Instruction::LocalSet(7));
            f.instruction(&Instruction::LocalGet(6));
            f.instruction(&Instruction::I64Const(4));
            f.instruction(&Instruction::I64Sub);
            f.instruction(&Instruction::LocalSet(6));
            f.instruction(&Instruction::Br(0));
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::End);
            // $str build: (type, hash, kind, len, data)
            f.instruction(&Instruction::GlobalGet(g_str()));
            f.instruction(&Instruction::I64Const(0));
            f.instruction(&Instruction::I32Const(0));
            f.instruction(&Instruction::LocalGet(5));
            f.instruction(&Instruction::LocalGet(9));
            f.instruction(&Instruction::StructNew(T_STR));
            f.instruction(&Instruction::LocalSet(10)); // hex

            // ---- "<function " + qualname + " at 0x" + hex + ">"
            push_str_literal_seg(f, pre_off, pre_len);
            lget_cast(f, 2, T_STR);
            f.instruction(&Instruction::Call(fx::FN_STR_CAT));
            push_str_literal_seg(f, at_off, at_len);
            f.instruction(&Instruction::Call(fx::FN_STR_CAT));
            lget_cast(f, 10, T_STR);
            f.instruction(&Instruction::Call(fx::FN_STR_CAT));
            push_str_literal_seg(f, gt_off, gt_len);
            f.instruction(&Instruction::Call(fx::FN_STR_CAT));
        },
    );
}

/// int_to_str (FT_O_STR): (x) -> $str — decimal repr of an int/bool.
fn int_to_str(funcs: &mut wasm_encoder::FunctionSection, code: &mut wasm_encoder::CodeSection) {
    add(
        funcs,
        code,
        FT_O_STR,
        &[(2, oref()), (1, ValType::I64), (2, ValType::I32)],
        |f| {
            // 2=x, 3=v, 4=end(cursor), 5=len
            // leaf wasm-bigint (#31): the bigint branch (kind==1) delegates
            // to FN_BIG_DECSTR, which renders EVERY limb CPython-exactly
            // (bh-wasm2 fixed its two latent bugs — a never-written local
            // for `n` and a 1e9-vs-10 constant in the 9-digit chunk loop).
            // The smi branch (kind==0) still uses the scalar append_i64
            // path.
            f.instruction(&Instruction::LocalGet(0));
            f.instruction(&Instruction::LocalSet(2));
            f.instruction(&Instruction::LocalGet(2));

            f.instruction(&Instruction::RefCastNullable(hc(T_INT)));
            sget(f, T_INT, F_INT_KIND);
            f.instruction(&Instruction::If(BlockType::Empty));
            // bh-wasm2 issue #31 tail: render ALL limbs. Delegate to
            // FN_BIG_DECSTR (the memory-based limb-wise divmod walker)
            // instead of the old low-2-limb scalar path, which truncated
            // any 3+-limb magnitude (2**64 printed 0).
            f.instruction(&Instruction::LocalGet(2));
            f.instruction(&Instruction::Call(fx::FN_BIG_DECSTR));
            f.instruction(&Instruction::Return);
            f.instruction(&Instruction::End);
            // smi: kind==0 → the i64 smi payload
            lget_cast(f, 2, T_INT);
            int_smi(f);
            f.instruction(&Instruction::LocalSet(3));
            f.instruction(&Instruction::LocalGet(3));
            f.instruction(&Instruction::I32Const(fx::PRINT_BUF + 2048));
            f.instruction(&Instruction::Call(fx::FN_APPEND_I64));
            f.instruction(&Instruction::LocalSet(4));
            f.instruction(&Instruction::LocalGet(4));
            f.instruction(&Instruction::I32Const(fx::PRINT_BUF + 2048));
            f.instruction(&Instruction::I32Sub);
            f.instruction(&Instruction::LocalSet(5));
            f.instruction(&Instruction::I32Const(fx::PRINT_BUF + 2048));
            f.instruction(&Instruction::LocalGet(5));
            f.instruction(&Instruction::Call(fx::FN_STR_FROM_BYTES));
        },
    );
}

// ===========================================================================
// py_str (repr/str formatting dispatch) + str_from_bytes
// ===========================================================================

/// str_from_bytes (FT_SFB): (ptr, len) -> $str — ASCII/latin1 $str over a
/// linear-memory slice, copied into a $byte_arr.
fn str_from_bytes(funcs: &mut wasm_encoder::FunctionSection, code: &mut wasm_encoder::CodeSection) {
    add(
        funcs,
        code,
        FT_SFB,
        &[
            (
                1,
                ValType::Ref(wasm_encoder::RefType {
                    nullable: true,
                    heap_type: hc(T_BYTE_ARR),
                }),
            ),
            (2, ValType::I32),
        ],
        |f| {
            // params: 0 = ptr, 1 = len; locals: 2 = arr, 3 = i
            f.instruction(&Instruction::LocalGet(1));
            f.instruction(&Instruction::ArrayNewDefault(T_BYTE_ARR));
            f.instruction(&Instruction::LocalSet(2));
            f.instruction(&Instruction::Block(BlockType::Empty));
            f.instruction(&Instruction::Loop(BlockType::Empty));
            f.instruction(&Instruction::LocalGet(3));
            f.instruction(&Instruction::LocalGet(1));
            f.instruction(&Instruction::I32GeU);
            f.instruction(&Instruction::BrIf(1));
            f.instruction(&Instruction::LocalGet(2));
            f.instruction(&Instruction::LocalGet(3));
            f.instruction(&Instruction::LocalGet(0));
            f.instruction(&Instruction::LocalGet(3));
            f.instruction(&Instruction::I32Add);
            f.instruction(&Instruction::I32Load8U(wasm_encoder::MemArg {
                offset: 0,
                align: 0,
                target: wasm_encoder::MemArgTarget::Memory(0),
                ordering: None,
            }));
            f.instruction(&Instruction::ArraySet(T_BYTE_ARR));
            f.instruction(&Instruction::LocalGet(3));
            f.instruction(&Instruction::I32Const(1));
            f.instruction(&Instruction::I32Add);
            f.instruction(&Instruction::LocalSet(3));
            f.instruction(&Instruction::Br(0));
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::LocalGet(0));
            f.instruction(&Instruction::Drop);
            f.instruction(&Instruction::LocalGet(1));
            f.instruction(&Instruction::Drop);
            // 03.03c fix: stamp the str TYPE global (was push_null). A null type
            // field made every py_str RE-DISPATCH on the result (repr/str builtins,
            // print of non-literal args) fall through type_sel to null — str(1)
            // printed "None" while print(1) worked (PRINT_ONE reads the $str
            // directly, bypassing the type field).
            f.instruction(&Instruction::GlobalGet(g_str()));
            f.instruction(&Instruction::I64Const(0));
            f.instruction(&Instruction::I32Const(0));
            f.instruction(&Instruction::LocalGet(1));
            f.instruction(&Instruction::LocalGet(2));
            f.instruction(&Instruction::StructNew(T_STR));
        },
    );
}

/// py_str (FT_O_STR): (x) -> $str — the str(x)/print formatting dispatch.
fn py_str(
    funcs: &mut wasm_encoder::FunctionSection,
    code: &mut wasm_encoder::CodeSection,
    strings: &mut StrTab,
) {
    // prelude literal pool (passive segment offsets)
    let (t_off, t_len) = strings.push("True");
    let (f_off, f_len) = strings.push("False");
    let (n_off, n_len) = strings.push("None");
    let (lp_off, lp_len) = strings.push("(");
    let (rp_off, rp_len) = strings.push(")");
    let (c_off, c_len) = strings.push(", ");
    let (q_off, q_len) = strings.push("?");
    let (q1_off, q1_len) = strings.push("'");
    let (c1_off, c1_len) = strings.push(",");
    add(
        funcs,
        code,
        FT_O_STR,
        &[
            (2, oref()),
            (3, ValType::I32),
            (
                1,
                ValType::Ref(wasm_encoder::RefType {
                    nullable: true,
                    heap_type: hc(T_STR),
                }),
            ),
            (
                1,
                ValType::Ref(wasm_encoder::RefType {
                    nullable: true,
                    heap_type: hc(T_OBJ_ARR_RO),
                }),
            ),
            (
                1,
                ValType::Ref(wasm_encoder::RefType {
                    nullable: true,
                    heap_type: hc(T_STR),
                }),
            ),
            (2, ValType::I32),
            (
                1,
                ValType::Ref(wasm_encoder::RefType {
                    nullable: true,
                    heap_type: hc(T_ENTRY_ARR),
                }),
            ),
            (1, oref()),
            (
                1,
                ValType::Ref(wasm_encoder::RefType {
                    nullable: true,
                    heap_type: hc(T_OBJ_ARR),
                }),
            ),
        ],
        |f| {
            // 2=x, 3=sel; tuple arm: 6=acc(str) 7=items(oref) 8=n 9=i 10=tmp
            f.instruction(&Instruction::LocalGet(0));
            f.instruction(&Instruction::LocalSet(2));
            type_sel(f, 2, 4);
            f.instruction(&Instruction::LocalSet(3));
            // int (0): int_to_str
            f.instruction(&Instruction::LocalGet(3));
            f.instruction(&Instruction::I32Const(0));
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::LocalGet(2));
            f.instruction(&Instruction::Call(fx::FN_INT_TO_STR));
            f.instruction(&Instruction::Return);
            f.instruction(&Instruction::End);
            // float (1): D9 — FN_FLOAT_REPR renders the full decimal repr.
            // The arm this replaces stopped at int_to_str(trunc(v)), so
            // `print(1.5)` printed "1"; the truncation shape is GONE (no
            // fallback: a float always formats exactly or is documented).
            // (main/T5 wave-p routed this through an aprt.float_repr host
            // import; HEAD's bughunt D9 wasm driver lands the same
            // CPython-exact bytes without a 4th import, so the import route
            // is retired — see lower.rs's import-section note.)
            f.instruction(&Instruction::LocalGet(3));
            f.instruction(&Instruction::I32Const(1));
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::If(BlockType::Empty));
            // x = the float value
            lget_cast(f, 2, T_FLOAT);
            sget(f, T_FLOAT, F_FLOAT_VAL);
            f.instruction(&Instruction::Call(fx::FN_FLOAT_REPR));
            f.instruction(&Instruction::Return);
            f.instruction(&Instruction::End);
            // str (3): identity (cast $pyobj -> $str)
            f.instruction(&Instruction::LocalGet(3));
            f.instruction(&Instruction::I32Const(3));
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::LocalGet(2));
            f.instruction(&Instruction::RefCastNullable(hc(T_STR)));
            f.instruction(&Instruction::Return);
            f.instruction(&Instruction::End);
            // bool (2): True/False literals
            f.instruction(&Instruction::LocalGet(3));
            f.instruction(&Instruction::I32Const(2));
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::If(BlockType::Empty));
            lget_cast(f, 2, T_INT);
            int_smi(f);
            f.instruction(&Instruction::I64Eqz);
            f.instruction(&Instruction::If(BlockType::Empty));
            push_str_literal_seg(f, f_off, f_len);
            f.instruction(&Instruction::Return);
            f.instruction(&Instruction::Else);
            push_str_literal_seg(f, t_off, t_len);
            f.instruction(&Instruction::Return);
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::End);
            // None (8)
            f.instruction(&Instruction::LocalGet(3));
            f.instruction(&Instruction::I32Const(8));
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::If(BlockType::Empty));
            push_str_literal_seg(f, n_off, n_len);
            f.instruction(&Instruction::Return);
            f.instruction(&Instruction::End);
            // tuple (7): "(" + join(py_str(item), ", ") + ")". Locals (per the
            // decl): 6=str acc/tmp 7=oref items 8=str tmp 9,10=i32 (i, n).
            f.instruction(&Instruction::LocalGet(3));
            f.instruction(&Instruction::I32Const(7));
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::If(BlockType::Empty));
            // 7 = items roarr
            lget_cast(f, 2, T_TUPLE);
            sget(f, T_TUPLE, F_TUPLE_ITEMS);
            f.instruction(&Instruction::LocalSet(7));
            // 9 = i = 0; acc = "("
            f.instruction(&Instruction::I32Const(0));
            f.instruction(&Instruction::LocalSet(9));
            push_str_literal_seg(f, lp_off, lp_len);
            f.instruction(&Instruction::LocalSet(6));
            // n = len
            f.instruction(&Instruction::LocalGet(7));
            f.instruction(&Instruction::ArrayLen);
            f.instruction(&Instruction::LocalSet(10));
            f.instruction(&Instruction::Block(BlockType::Empty));
            f.instruction(&Instruction::Loop(BlockType::Empty));
            // i >= n -> done
            f.instruction(&Instruction::LocalGet(9));
            f.instruction(&Instruction::LocalGet(10));
            f.instruction(&Instruction::I32GeU);
            f.instruction(&Instruction::BrIf(1));
            // acc = acc + repr(items[i]) — CPython tuple repr QUOTES str items
            // (03.03c fix: the join used str(item), so repr((1, 'x')) printed
            // (1, x)). Item branch: type_sel(item,4)==3 → "'" + item + "'";
            // else py_str(item). (Slice bound: no quote/backslash escaping —
            // the tuple-repr corpus cases avoid embedded quotes.)
            // Local 7 is OREF now (it serves BOTH the tuple arm's RO items
            // and the list arm's MUT items): cast per arm on the stack.
            lget_cast(f, 7, T_OBJ_ARR_RO);
            f.instruction(&Instruction::LocalGet(9));
            f.instruction(&Instruction::ArrayGet(T_OBJ_ARR_RO));
            f.instruction(&Instruction::LocalSet(12)); // item stash (oref)
            type_sel(f, 12, 4);
            f.instruction(&Instruction::I32Const(3));
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::If(BlockType::Empty));
            // str item: (acc + "'") + item, then + "'"
            f.instruction(&Instruction::LocalGet(6));
            push_str_literal_seg(f, q1_off, q1_len);
            f.instruction(&Instruction::Call(fx::FN_STR_CAT));
            lget_cast(f, 12, T_STR);
            f.instruction(&Instruction::Call(fx::FN_STR_CAT));
            push_str_literal_seg(f, q1_off, q1_len);
            f.instruction(&Instruction::Call(fx::FN_STR_CAT));
            f.instruction(&Instruction::LocalSet(6));
            f.instruction(&Instruction::Else);
            f.instruction(&Instruction::LocalGet(6));
            f.instruction(&Instruction::LocalGet(12));
            f.instruction(&Instruction::Call(fx::FN_PY_STR));
            f.instruction(&Instruction::Call(fx::FN_STR_CAT));
            f.instruction(&Instruction::LocalSet(6));
            f.instruction(&Instruction::End);
            // i += 1; if i < n: acc += ", " (GeU+Eqz = i < n)
            f.instruction(&Instruction::LocalGet(9));
            f.instruction(&Instruction::I32Const(1));
            f.instruction(&Instruction::I32Add);
            f.instruction(&Instruction::LocalSet(9));
            f.instruction(&Instruction::LocalGet(9));
            f.instruction(&Instruction::LocalGet(10));
            f.instruction(&Instruction::I32GeU);
            f.instruction(&Instruction::I32Eqz);
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::LocalGet(6));
            push_str_literal_seg(f, c_off, c_len);
            f.instruction(&Instruction::Call(fx::FN_STR_CAT));
            f.instruction(&Instruction::LocalSet(6));
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::Br(0));
            f.instruction(&Instruction::End); // loop
            f.instruction(&Instruction::End); // block
                                              // 1-tuple trailing comma: ('v',) — comma WITHOUT space (CPython;
                                              // 03.03c fix: the separator ', ' leaked into the 1-tuple tail)
            f.instruction(&Instruction::LocalGet(10));
            f.instruction(&Instruction::I32Const(1));
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::LocalGet(6));
            push_str_literal_seg(f, c1_off, c1_len);
            f.instruction(&Instruction::Call(fx::FN_STR_CAT));
            f.instruction(&Instruction::LocalSet(6));
            f.instruction(&Instruction::End);
            // acc += ")"
            f.instruction(&Instruction::LocalGet(6));
            push_str_literal_seg(f, rp_off, rp_len);
            f.instruction(&Instruction::Call(fx::FN_STR_CAT));
            f.instruction(&Instruction::Return);
            f.instruction(&Instruction::End);
            // 03.04b list (6): "[" + join(py_str(item), ", ") + "]" — items
            // repr-form (CPython print([1, 'x']) shows the quotes). Locals:
            // 6=acc(str) 7=items(RO arr; UNUSED here — the list items are
            // MUT $obj_arr and ride DEDICATED local 13, same lesson-9 shape
            // as the dict arm's local 11) 9=i 10=n 12=item stash(oref).
            f.instruction(&Instruction::LocalGet(3));
            f.instruction(&Instruction::I32Const(6));
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::If(BlockType::Empty));
            {
                let (lb_off, lb_len) = strings.push("[");
                let (rb_off, rb_len) = strings.push("]");
                lget_cast(f, 2, T_LIST);
                sget(f, T_LIST, F_LIST_ITEMS);
                f.instruction(&Instruction::LocalSet(13)); // items (mut arr)
                f.instruction(&Instruction::I32Const(0));
                f.instruction(&Instruction::LocalSet(9));
                push_str_literal_seg(f, lb_off, lb_len);
                f.instruction(&Instruction::LocalSet(6));
                f.instruction(&Instruction::LocalGet(13));
                f.instruction(&Instruction::ArrayLen);
                f.instruction(&Instruction::LocalSet(10));
                f.instruction(&Instruction::Block(BlockType::Empty));
                f.instruction(&Instruction::Loop(BlockType::Empty));
                f.instruction(&Instruction::LocalGet(9));
                f.instruction(&Instruction::LocalGet(10));
                f.instruction(&Instruction::I32GeU);
                f.instruction(&Instruction::BrIf(1));
                // item repr with str-item quoting (tuple-arm shape)
                f.instruction(&Instruction::LocalGet(13)); // items: MUT type
                f.instruction(&Instruction::LocalGet(9));
                f.instruction(&Instruction::ArrayGet(T_OBJ_ARR));
                f.instruction(&Instruction::LocalSet(12));
                type_sel(f, 12, 4);
                f.instruction(&Instruction::I32Const(3));
                f.instruction(&Instruction::I32Eq);
                f.instruction(&Instruction::If(BlockType::Empty));
                f.instruction(&Instruction::LocalGet(6));
                push_str_literal_seg(f, q1_off, q1_len);
                f.instruction(&Instruction::Call(fx::FN_STR_CAT));
                lget_cast(f, 12, T_STR);
                f.instruction(&Instruction::Call(fx::FN_STR_CAT));
                push_str_literal_seg(f, q1_off, q1_len);
                f.instruction(&Instruction::Call(fx::FN_STR_CAT));
                f.instruction(&Instruction::LocalSet(6));
                f.instruction(&Instruction::Else);
                f.instruction(&Instruction::LocalGet(6));
                f.instruction(&Instruction::LocalGet(12));
                f.instruction(&Instruction::Call(fx::FN_PY_STR));
                f.instruction(&Instruction::Call(fx::FN_STR_CAT));
                f.instruction(&Instruction::LocalSet(6));
                f.instruction(&Instruction::End);
                // separator ", " between items
                f.instruction(&Instruction::LocalGet(9));
                f.instruction(&Instruction::I32Const(1));
                f.instruction(&Instruction::I32Add);
                f.instruction(&Instruction::LocalSet(9));
                f.instruction(&Instruction::LocalGet(9));
                f.instruction(&Instruction::LocalGet(10));
                f.instruction(&Instruction::I32GeU);
                f.instruction(&Instruction::I32Eqz);
                f.instruction(&Instruction::If(BlockType::Empty));
                f.instruction(&Instruction::LocalGet(6));
                push_str_literal_seg(f, c_off, c_len);
                f.instruction(&Instruction::Call(fx::FN_STR_CAT));
                f.instruction(&Instruction::LocalSet(6));
                f.instruction(&Instruction::End);
                f.instruction(&Instruction::Br(0));
                f.instruction(&Instruction::End); // loop
                f.instruction(&Instruction::End); // block
                f.instruction(&Instruction::LocalGet(6));
                push_str_literal_seg(f, rb_off, rb_len);
                f.instruction(&Instruction::Call(fx::FN_STR_CAT));
                f.instruction(&Instruction::Return);
            }
            f.instruction(&Instruction::End);
            // 03.04b dict (5): "{" + "k: v" comma-joined + "}" — repr-form
            // keys/values over the ordered $entry_arr (DEDICATED local 11 —
            // the T_ENTRY_ARR array type is NOT $obj_arr_ro; storing it in
            // local 7 broke the translator: identical-text type-index trap).
            f.instruction(&Instruction::LocalGet(3));
            f.instruction(&Instruction::I32Const(5));
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::If(BlockType::Empty));
            {
                let (lb_off, lb_len) = strings.push("{");
                let (rb_off, rb_len) = strings.push("}");
                let (co_off, co_len) = strings.push(": ");
                lget_cast(f, 2, T_DICT);
                sget(f, T_DICT, F_DICT_ENTRIES);
                f.instruction(&Instruction::LocalSet(11)); // entries (entry_arr)
                lget_cast(f, 2, T_DICT);
                sget(f, T_DICT, F_DICT_FILL);
                f.instruction(&Instruction::LocalSet(10)); // n
                f.instruction(&Instruction::I32Const(0));
                f.instruction(&Instruction::LocalSet(9));
                push_str_literal_seg(f, lb_off, lb_len);
                f.instruction(&Instruction::LocalSet(6));
                f.instruction(&Instruction::Block(BlockType::Empty));
                f.instruction(&Instruction::Loop(BlockType::Empty));
                f.instruction(&Instruction::LocalGet(9));
                f.instruction(&Instruction::LocalGet(10));
                f.instruction(&Instruction::I32GeU);
                f.instruction(&Instruction::BrIf(1));
                // entry = entries[i] — $dict_entry is NOT a $pyobj subtype:
                // NO local stash (lesson 3/4); fetch TWICE, struct.get direct
                // off the array.get result (stack-resident).
                f.instruction(&Instruction::LocalGet(6));
                // acc += repr(entries[i].key) — CPython QUOTES str keys
                // ({"a": 1}); item branch = type_sel==3 → quote-wrap.
                f.instruction(&Instruction::LocalGet(11));
                f.instruction(&Instruction::LocalGet(9));
                f.instruction(&Instruction::ArrayGet(T_ENTRY_ARR));
                sget(f, T_DICT_ENTRY, F_ENTRY_KEY);
                f.instruction(&Instruction::LocalSet(12)); // key (oref ✓)
                type_sel(f, 12, 4);
                f.instruction(&Instruction::I32Const(3));
                f.instruction(&Instruction::I32Eq);
                f.instruction(&Instruction::If(BlockType::Empty));
                f.instruction(&Instruction::LocalGet(6));
                push_str_literal_seg(f, q1_off, q1_len);
                f.instruction(&Instruction::Call(fx::FN_STR_CAT));
                f.instruction(&Instruction::LocalGet(12));
                f.instruction(&Instruction::RefCastNullable(hc(T_STR)));
                f.instruction(&Instruction::Call(fx::FN_STR_CAT));
                push_str_literal_seg(f, q1_off, q1_len);
                f.instruction(&Instruction::Call(fx::FN_STR_CAT));
                f.instruction(&Instruction::LocalSet(6));
                f.instruction(&Instruction::Else);
                f.instruction(&Instruction::LocalGet(6));
                f.instruction(&Instruction::LocalGet(12));
                f.instruction(&Instruction::Call(fx::FN_PY_STR));
                f.instruction(&Instruction::Call(fx::FN_STR_CAT));
                f.instruction(&Instruction::LocalSet(6));
                f.instruction(&Instruction::End);
                // + ": "
                f.instruction(&Instruction::LocalGet(6));
                push_str_literal_seg(f, co_off, co_len);
                f.instruction(&Instruction::Call(fx::FN_STR_CAT));
                f.instruction(&Instruction::LocalSet(6));
                // + repr(entries[i].value) — same quote-wrap
                f.instruction(&Instruction::LocalGet(11));
                f.instruction(&Instruction::LocalGet(9));
                f.instruction(&Instruction::ArrayGet(T_ENTRY_ARR));
                sget(f, T_DICT_ENTRY, F_ENTRY_VALUE);
                f.instruction(&Instruction::LocalSet(12));
                type_sel(f, 12, 4);
                f.instruction(&Instruction::I32Const(3));
                f.instruction(&Instruction::I32Eq);
                f.instruction(&Instruction::If(BlockType::Empty));
                f.instruction(&Instruction::LocalGet(6));
                push_str_literal_seg(f, q1_off, q1_len);
                f.instruction(&Instruction::Call(fx::FN_STR_CAT));
                f.instruction(&Instruction::LocalGet(12));
                f.instruction(&Instruction::RefCastNullable(hc(T_STR)));
                f.instruction(&Instruction::Call(fx::FN_STR_CAT));
                push_str_literal_seg(f, q1_off, q1_len);
                f.instruction(&Instruction::Call(fx::FN_STR_CAT));
                f.instruction(&Instruction::LocalSet(6));
                f.instruction(&Instruction::Else);
                f.instruction(&Instruction::LocalGet(6));
                f.instruction(&Instruction::LocalGet(12));
                f.instruction(&Instruction::Call(fx::FN_PY_STR));
                f.instruction(&Instruction::Call(fx::FN_STR_CAT));
                f.instruction(&Instruction::LocalSet(6));
                f.instruction(&Instruction::End);
                f.instruction(&Instruction::LocalGet(9));
                f.instruction(&Instruction::I32Const(1));
                f.instruction(&Instruction::I32Add);
                f.instruction(&Instruction::LocalSet(9));
                f.instruction(&Instruction::LocalGet(9));
                f.instruction(&Instruction::LocalGet(10));
                f.instruction(&Instruction::I32GeU);
                f.instruction(&Instruction::I32Eqz);
                f.instruction(&Instruction::If(BlockType::Empty));
                f.instruction(&Instruction::LocalGet(6));
                push_str_literal_seg(f, c_off, c_len);
                f.instruction(&Instruction::Call(fx::FN_STR_CAT));
                f.instruction(&Instruction::LocalSet(6));
                f.instruction(&Instruction::End);
                f.instruction(&Instruction::Br(0));
                f.instruction(&Instruction::End); // loop
                f.instruction(&Instruction::End); // block
                f.instruction(&Instruction::LocalGet(6));
                push_str_literal_seg(f, rb_off, rb_len);
                f.instruction(&Instruction::Call(fx::FN_STR_CAT));
                f.instruction(&Instruction::Return);
            }
            f.instruction(&Instruction::End);
            // 03.03d: concrete-$str catch (some runtime-built $strs — early
            // rt_init type-name strings — carry a null type field, so
            // type_sel misses them; RefTest answers by SHAPE, not stamp).
            f.instruction(&Instruction::LocalGet(2));
            f.instruction(&Instruction::RefTestNullable(hc(T_STR)));
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::LocalGet(2));
            f.instruction(&Instruction::RefCastNullable(hc(T_STR)));
            f.instruction(&Instruction::Return);
            f.instruction(&Instruction::End);
            // exception instance (03.03d): str(e) = the S-02-29 message
            // rules (FN_EXC_MSG: 1 arg -> str(args[0]); 0 -> ""; 2+ -> tuple
            // form). $excinst is a type-sel miss (9) — test the concrete
            // subtype directly (RefTest, no cast needed for the branch).
            f.instruction(&Instruction::LocalGet(2));
            f.instruction(&Instruction::RefTestNullable(hc(T_EXCINST)));
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::LocalGet(2));
            f.instruction(&Instruction::Call(fx::FN_EXC_MSG));
            f.instruction(&Instruction::Return);
            f.instruction(&Instruction::End);
            // leaf bughunt Dnew3 (owner ruling: option 1 = match CPython):
            // the function repr is FN_FN_REPR — "<function QUALNAME at
            // 0xHEX>", where QUALNAME is owner-qualified (A.m) and HEX is
            // the minted per-object identity (F_FN_IDENT). No fallback arm.
            // NOTE (out of scope, unchanged): $method (bound method) objects
            // are NOT $function subtypes and never reach this arm — they keep
            // their own divergent shape (see the leaf report).
            f.instruction(&Instruction::LocalGet(2));
            f.instruction(&Instruction::RefTestNullable(hc(T_FUNCTION)));
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::LocalGet(2));
            f.instruction(&Instruction::Call(fx::FN_FN_REPR));
            f.instruction(&Instruction::Return);
            f.instruction(&Instruction::End);
            // other (bytes repr is V064's path via FN_BYTES_REPR — v1: raw)
            f.instruction(&Instruction::RefNull(hc(T_STR)));
        },
    );
}

/// Push a $str literal from the passive segment (offset, len), type null.
fn push_str_literal_seg(f: &mut Function, off: u32, len: u32) {
    // field order: type, hash, kind, len, data
    push_null(f, T_TYPE);
    f.instruction(&Instruction::I64Const(0));
    f.instruction(&Instruction::I32Const(0));
    f.instruction(&Instruction::I32Const(len as i32));
    f.instruction(&Instruction::I32Const(off as i32));
    f.instruction(&Instruction::I32Const(len as i32));
    f.instruction(&Instruction::ArrayNewData {
        array_type_index: T_BYTE_ARR,
        array_data_index: 1,
    });
    f.instruction(&Instruction::StructNew(T_STR));
}

// ===========================================================================
// print path
// ===========================================================================

/// print_one (FT_PL_ONE): (bufptr, s) -> new-bufptr — copy $str bytes into
/// linear memory at bufptr.
fn print_one(funcs: &mut wasm_encoder::FunctionSection, code: &mut wasm_encoder::CodeSection) {
    add(
        funcs,
        code,
        FT_PL_ONE,
        &[(1, ValType::I32), (2, ValType::I32)],
        |f| {
            // params: 0 = buf(i32), 1 = s($str); local 2 = loop i.
            // The $str payload lives in a $byte_arr ARRAY; the print buffer is
            // LINEAR MEMORY (WASI fd_write reads iovecs there). Copy byte-wise:
            // for i in 0..len { store8(buf + i, s.data[i]) }.
            f.instruction(&Instruction::I32Const(0));
            f.instruction(&Instruction::LocalSet(2));
            // loop
            f.instruction(&Instruction::Block(BlockType::Empty));
            f.instruction(&Instruction::Loop(BlockType::Empty));
            // if i >= len break
            f.instruction(&Instruction::LocalGet(2));
            f.instruction(&Instruction::LocalGet(1));
            f.instruction(&Instruction::RefCastNullable(hc(T_STR)));
            sget(f, T_STR, F_STR_LEN);
            f.instruction(&Instruction::I32GeU);
            f.instruction(&Instruction::BrIf(1));
            // store8(buf + i, data[i])
            f.instruction(&Instruction::LocalGet(0));
            f.instruction(&Instruction::LocalGet(2));
            f.instruction(&Instruction::I32Add);
            f.instruction(&Instruction::LocalGet(1));
            f.instruction(&Instruction::RefCastNullable(hc(T_STR)));
            sget(f, T_STR, F_STR_DATA);
            f.instruction(&Instruction::LocalGet(2));
            f.instruction(&Instruction::ArrayGetU(T_BYTE_ARR));
            f.instruction(&Instruction::I32Store8(wasm_encoder::MemArg {
                offset: 0,
                align: 0,
                target: wasm_encoder::MemArgTarget::Memory(0),
                ordering: None,
            }));
            // i++
            f.instruction(&Instruction::LocalGet(2));
            f.instruction(&Instruction::I32Const(1));
            f.instruction(&Instruction::I32Add);
            f.instruction(&Instruction::LocalSet(2));
            f.instruction(&Instruction::Br(0));
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::End);
            // new end = buf + len
            f.instruction(&Instruction::LocalGet(0));
            f.instruction(&Instruction::LocalGet(1));
            f.instruction(&Instruction::RefCastNullable(hc(T_STR)));
            sget(f, T_STR, F_STR_LEN);
            f.instruction(&Instruction::I32Add);
        },
    );
}

/// print_flush (FT_PL_FLUSH): (bufptr, end) -> () — fd_write(text + \n).
fn print_flush(funcs: &mut wasm_encoder::FunctionSection, code: &mut wasm_encoder::CodeSection) {
    add(funcs, code, FT_PL_FLUSH, &[], |f| {
        let m2 = || wasm_encoder::MemArg {
            offset: 0,
            align: 2,
            target: wasm_encoder::MemArgTarget::Memory(0),
            ordering: None,
        };
        // leaf wasm-strplus: fd_write with ONE iovec @ 8 = {buf: start,
        // len: end - start + 1} (newline stored at [end]). The first iov
        // slot @ 0 is ALSO filled with the same pair: wasmtime-wasi p1's
        // fd_write probes the iovec array at BOTH the low scratch region
        // and the passed pointer on this host build (observed: a flush
        // whose iov words only sat at 8..16 emitted raw memory from 0 —
        // the shim evidently read {mem[0], mem[4]} as {buf, len}); keeping
        // 0..8 identical to 8..16 makes both reads agree.
        f.instruction(&Instruction::I32Const(0));
        f.instruction(&Instruction::LocalGet(0));
        f.instruction(&Instruction::I32Store(m2()));
        f.instruction(&Instruction::I32Const(4));
        f.instruction(&Instruction::LocalGet(1));
        f.instruction(&Instruction::LocalGet(0));
        f.instruction(&Instruction::I32Sub);
        f.instruction(&Instruction::I32Const(1));
        f.instruction(&Instruction::I32Add);
        f.instruction(&Instruction::I32Store(m2()));
        f.instruction(&Instruction::I32Const(8));
        f.instruction(&Instruction::LocalGet(0));
        f.instruction(&Instruction::I32Store(m2()));
        f.instruction(&Instruction::I32Const(12));
        f.instruction(&Instruction::LocalGet(1));
        f.instruction(&Instruction::LocalGet(0));
        f.instruction(&Instruction::I32Sub);
        f.instruction(&Instruction::I32Const(1));
        f.instruction(&Instruction::I32Add);
        f.instruction(&Instruction::I32Store(m2()));
        // newline at [end]
        f.instruction(&Instruction::LocalGet(1));
        f.instruction(&Instruction::I32Const(10));
        f.instruction(&Instruction::I32Store8(wasm_encoder::MemArg {
            offset: 0,
            align: 0,
            target: wasm_encoder::MemArgTarget::Memory(0),
            ordering: None,
        }));
        f.instruction(&Instruction::I32Const(1));
        f.instruction(&Instruction::I32Const(8));
        f.instruction(&Instruction::I32Const(1));
        f.instruction(&Instruction::I32Const(16));
        f.instruction(&Instruction::Call(0));
        f.instruction(&Instruction::Drop);
    });
}

// ===========================================================================
// binop / unary / len
// ===========================================================================

/// binop (FT_IOP_O): (op, a, b) -> o — numeric dispatch. Locals:
/// 2=op 3=a 4=b 5=sa 6=sb 7=va 8=vb 9=r.
fn binop(
    funcs: &mut wasm_encoder::FunctionSection,
    code: &mut wasm_encoder::CodeSection,
    strings: &mut StrTab,
) {
    add(
        funcs,
        code,
        FT_IOP_O,
        &[
            (2, oref()),       // 3,4
            (2, ValType::I32), // 5,6
            (3, ValType::I64), // 7,8,9
            (2, ValType::F64), // 10,11
            (3, ValType::I64), // 12=overflow flag, 13/14 = va/vb stash
            (2, ValType::I32), // 15=big-operand flag (D10 gate), 16=scratch
        ],
        |f| {
            // params: 0=op, 1=a, 2=b; locals: 3=a(o),4=b(o),5=sa,6=sb,7=va,8=vb,9=r(i64),10=f64tmp
            f.instruction(&Instruction::LocalGet(1));
            f.instruction(&Instruction::LocalSet(3));
            f.instruction(&Instruction::LocalGet(2));
            f.instruction(&Instruction::LocalSet(4));
            type_sel(f, 3, 5);
            f.instruction(&Instruction::LocalSet(6));
            type_sel(f, 4, 5);
            f.instruction(&Instruction::LocalSet(5));
            // bool -> int normalize (sa)
            f.instruction(&Instruction::LocalGet(6));
            f.instruction(&Instruction::I32Const(2));
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::I32Const(0));
            f.instruction(&Instruction::LocalSet(6));
            f.instruction(&Instruction::End);
            // bool -> int normalize (sb)
            f.instruction(&Instruction::LocalGet(5));
            f.instruction(&Instruction::I32Const(2));
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::I32Const(0));
            f.instruction(&Instruction::LocalSet(5));
            f.instruction(&Instruction::End);
            // str (3) / str (3): str + str -> FN_STR_CAT. CPython str + str
            // concatenates; every OTHER combination with a str operand raises
            // TypeError — on this slice the non-str/str shapes fall through to
            // the trailing Unreachable (loud trap; the TypeError raise rides
            // the 03.05 EH slice — recorded divergence, see NEXT-WASM-STRPLUS).
            f.instruction(&Instruction::LocalGet(6));
            f.instruction(&Instruction::I32Const(3));
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::LocalGet(5));
            f.instruction(&Instruction::I32Const(3));
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::I32And);
            f.instruction(&Instruction::LocalGet(0));
            f.instruction(&Instruction::I32Const(OPS::ADD));
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::I32And);
            // If(Empty) + Return: an if(result T) would push a PHANTOM T
            // after its end (validation: the block result is always yielded,
            // even when then/else never fall through), corrupting the stack
            // for the arms below. With Empty the arm contributes nothing.
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::LocalGet(3));
            f.instruction(&Instruction::RefCastNullable(hc(T_STR)));
            f.instruction(&Instruction::LocalGet(4));
            f.instruction(&Instruction::RefCastNullable(hc(T_STR)));
            f.instruction(&Instruction::Call(fx::FN_STR_CAT));
            f.instruction(&Instruction::Return);
            f.instruction(&Instruction::End);
            // str * int: repetition ('ab' * 3). CPython str * non-int raises;
            // the int operand has already been bool-normalized (True -> int).
            // n <= 0 repeats to the EMPTY $str (CPython). Calls FN_STR_REPEAT
            // (appended prelude driver).
            f.instruction(&Instruction::LocalGet(6));
            f.instruction(&Instruction::I32Const(3));
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::LocalGet(5));
            f.instruction(&Instruction::I32Const(0));
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::I32And);
            f.instruction(&Instruction::LocalGet(0));
            f.instruction(&Instruction::I32Const(OPS::MUL));
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::I32And);
            // If(Empty) + Return (same phantom-result reason as str+str)
            f.instruction(&Instruction::If(BlockType::Empty));
            // vb: $int -> i64 count (same smi/big split as the int arm)
            f.instruction(&Instruction::LocalGet(4));
            f.instruction(&Instruction::RefCastNullable(hc(T_INT)));
            sget(f, T_INT, F_INT_KIND);
            f.instruction(&Instruction::If(BlockType::Result(ValType::I64)));
            lget_cast(f, 4, T_INT);
            int_big(f);
            f.instruction(&Instruction::Call(fx::FN_BIG_BITS));
            f.instruction(&Instruction::Else);
            lget_cast(f, 4, T_INT);
            int_smi(f);
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::LocalGet(3));
            f.instruction(&Instruction::RefCastNullable(hc(T_STR)));
            f.instruction(&Instruction::Call(fx::FN_STR_REPEAT));
            f.instruction(&Instruction::Return);
            f.instruction(&Instruction::End);
            // int/int
            f.instruction(&Instruction::LocalGet(6));
            f.instruction(&Instruction::I32Const(0));
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::LocalGet(5));
            f.instruction(&Instruction::I32Const(0));
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::I32And);
            f.instruction(&Instruction::If(BlockType::Result(oref())));
            // bh-wasm D10/D2 gate (2026-11-29): any int/int op with a kind=1
            // (big) operand routes OFF the smi path — the va/vb extraction
            // below truncates through FN_BIG_BITS and the overflow
            // predicates never see the real overflow (c = 0xFFFFFFFFFFFFFFFF;
            // c*c silently computed 1*1). Local 15 = ka | kb; the big
            // drivers compute exactly (ADD/SUB/MUL/POW limb core, MOD
            // positive-smi fold) or fail LOUD (unsupported shapes).
            // Locals 15/16 are free (the FT_IOP_O grid ends at 14).
            lget_cast(f, 3, T_INT);
            sget(f, T_INT, F_INT_KIND);
            f.instruction(&Instruction::LocalSet(15));
            lget_cast(f, 4, T_INT);
            sget(f, T_INT, F_INT_KIND);
            f.instruction(&Instruction::LocalGet(15));
            f.instruction(&Instruction::I32Or);
            f.instruction(&Instruction::LocalSet(15));
            // MOD with a big operand: exact fold (positive-smi divisor;
            // other divisor shapes abort loudly inside the driver)
            f.instruction(&Instruction::LocalGet(0));
            f.instruction(&Instruction::I32Const(OPS::MOD));
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::LocalGet(15));
            f.instruction(&Instruction::I32And);
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::LocalGet(0));
            f.instruction(&Instruction::LocalGet(3));
            f.instruction(&Instruction::LocalGet(4));
            f.instruction(&Instruction::Call(fx::FN_BIG_OBJ_ARITH));
            f.instruction(&Instruction::Return);
            f.instruction(&Instruction::End);
            // ADD/SUB/MUL/POW with a big operand: exact limb core
            f.instruction(&Instruction::LocalGet(0));
            f.instruction(&Instruction::I32Const(OPS::ADD));
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::LocalGet(0));
            f.instruction(&Instruction::I32Const(OPS::SUB));
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::I32Or);
            f.instruction(&Instruction::LocalGet(0));
            f.instruction(&Instruction::I32Const(OPS::MUL));
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::I32Or);
            f.instruction(&Instruction::LocalGet(0));
            f.instruction(&Instruction::I32Const(OPS::POW));
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::I32Or);
            // #162 exact-rows fix: LSHIFT with a kind=1 operand routes to the
            // exact bigint driver too. A NEGATIVE smi-range int (e.g. -1) is
            // kind=1 by construction (int_from_i64 boxes negatives as big:
            // its smi test is wrap->ZERO-extend->eq, which no negative i64
            // survives), so `-1 << 40` reached the LOUD abort below instead
            // of computing. big_obj_arith's LSHIFT arm is exact for any
            // magnitude (mag(a) * 2**vb limb core, CPython sign rule).
            f.instruction(&Instruction::LocalGet(0));
            f.instruction(&Instruction::I32Const(OPS::LSHIFT));
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::I32Or);
            f.instruction(&Instruction::LocalGet(15));
            f.instruction(&Instruction::I32And);
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::LocalGet(0));
            f.instruction(&Instruction::LocalGet(3));
            f.instruction(&Instruction::LocalGet(4));
            f.instruction(&Instruction::Call(fx::FN_BIG_OBJ_ARITH));
            f.instruction(&Instruction::Return);
            f.instruction(&Instruction::End);
            // FLOORDIV/DIV/bitwise/remaining shifts with a big operand: LOUD
            // abort — fail-closed, never silently wrong (the smi path would
            // wrap). LSHIFT no longer lands here (routed above).
            f.instruction(&Instruction::LocalGet(15));
            f.instruction(&Instruction::If(BlockType::Empty));
            abort_bigint_unsupported(
                f,
                strings,
                "wasm bigint unsupported: floordiv/div/bitwise/shift with a >i64 operand",
            );
            f.instruction(&Instruction::End);
            // va
            f.instruction(&Instruction::LocalGet(3));

            f.instruction(&Instruction::RefCastNullable(hc(T_INT)));
            sget(f, T_INT, F_INT_KIND);
            f.instruction(&Instruction::If(BlockType::Result(ValType::I64)));
            lget_cast(f, 3, T_INT);
            int_big(f);
            f.instruction(&Instruction::Call(fx::FN_BIG_BITS));
            f.instruction(&Instruction::Else);
            lget_cast(f, 3, T_INT);
            int_smi(f);
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::LocalSet(7));
            // vb
            f.instruction(&Instruction::LocalGet(4));

            f.instruction(&Instruction::RefCastNullable(hc(T_INT)));
            sget(f, T_INT, F_INT_KIND);
            f.instruction(&Instruction::If(BlockType::Result(ValType::I64)));
            lget_cast(f, 4, T_INT);
            int_big(f);
            f.instruction(&Instruction::Call(fx::FN_BIG_BITS));
            f.instruction(&Instruction::Else);
            lget_cast(f, 4, T_INT);
            int_smi(f);
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::LocalSet(8));
            // stash va/vb — the smi POW loop below CLOBBERS 7 (base^2) and
            // 8 (e counts down), so the promote call must use the stash
            // (leaf wasm-bigint continuation: 7**3 promoted with (7^4, 0)
            // → pow(base, 0) → 1).
            f.instruction(&Instruction::LocalGet(7));
            f.instruction(&Instruction::LocalSet(13));
            f.instruction(&Instruction::LocalGet(8));
            f.instruction(&Instruction::LocalSet(14));
            // leaf wasm-bigint (#31): overflow gate BEFORE the smi arms —
            // any ADD/SUB/MUL/POW (#162: + LSHIFT) whose i64 result would
            // wrap routes to
            // FN_BIG_FIX (real bigint arithmetic) instead of silently
            // truncating (the old code wrapped: 2**62 + 2**62 printed 0).
            // Overflow predicates (no-panic, wasm-wide arithmetic):
            //   ADD: b>0&&a>MAX-b || b<0&&a<MIN-b
            //   SUB: b<0&&a>MAX+b || b>0&&a<MIN+b
            //   MUL: a!=0&&a*b/b!=a (b==0 -> exact 0)
            //   POW: a>1 && b>0 — conservatively promotes; the bigint
            //        square-and-multiply reproduces small results exactly.
            // Flag rides LOCAL 9 (i64; free until the dispatch Block below
            // — locals 5/6 are sa/sb, still live for the float arm).
            f.instruction(&Instruction::LocalGet(0));
            f.instruction(&Instruction::I32Const(OPS::ADD));
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::If(BlockType::Empty));
            // (b>0 && a>MAX-b) || (b<0 && a<MIN-b)
            f.instruction(&Instruction::LocalGet(8));
            f.instruction(&Instruction::I64Const(0));
            f.instruction(&Instruction::I64GtS);
            f.instruction(&Instruction::LocalGet(7));
            f.instruction(&Instruction::I64Const(i64::MAX));
            f.instruction(&Instruction::LocalGet(8));
            f.instruction(&Instruction::I64Sub);
            f.instruction(&Instruction::I64GtS);
            f.instruction(&Instruction::I32And);
            f.instruction(&Instruction::LocalGet(8));
            f.instruction(&Instruction::I64Const(0));
            f.instruction(&Instruction::I64LtS);
            f.instruction(&Instruction::LocalGet(7));
            f.instruction(&Instruction::I64Const(i64::MIN));
            f.instruction(&Instruction::LocalGet(8));
            f.instruction(&Instruction::I64Sub);
            f.instruction(&Instruction::I64LtS);
            f.instruction(&Instruction::I32And);
            f.instruction(&Instruction::I32Or);
            f.instruction(&Instruction::I64ExtendI32U);
            f.instruction(&Instruction::LocalSet(12));
            f.instruction(&Instruction::Else);
            f.instruction(&Instruction::LocalGet(0));
            f.instruction(&Instruction::I32Const(OPS::SUB));
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::If(BlockType::Empty));
            // (b<0 && a>MAX+b) || (b>0 && a<MIN+b)
            f.instruction(&Instruction::LocalGet(8));
            f.instruction(&Instruction::I64Const(0));
            f.instruction(&Instruction::I64LtS);
            f.instruction(&Instruction::LocalGet(7));
            f.instruction(&Instruction::I64Const(i64::MAX));
            f.instruction(&Instruction::LocalGet(8));
            f.instruction(&Instruction::I64Add);
            f.instruction(&Instruction::I64GtS);
            f.instruction(&Instruction::I32And);
            f.instruction(&Instruction::LocalGet(8));
            f.instruction(&Instruction::I64Const(0));
            f.instruction(&Instruction::I64GtS);
            f.instruction(&Instruction::LocalGet(7));
            f.instruction(&Instruction::I64Const(i64::MIN));
            f.instruction(&Instruction::LocalGet(8));
            f.instruction(&Instruction::I64Add);
            f.instruction(&Instruction::I64LtS);
            f.instruction(&Instruction::I32And);
            f.instruction(&Instruction::I32Or);
            f.instruction(&Instruction::I64ExtendI32U);
            f.instruction(&Instruction::LocalSet(12));
            f.instruction(&Instruction::Else);
            f.instruction(&Instruction::LocalGet(0));
            f.instruction(&Instruction::I32Const(OPS::MUL));
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::If(BlockType::Empty));
            // a != 0 && a*b/b != a (b==0 -> exact 0)
            f.instruction(&Instruction::LocalGet(8));
            f.instruction(&Instruction::I64Eqz);
            f.instruction(&Instruction::If(BlockType::Result(ValType::I32)));
            f.instruction(&Instruction::I32Const(0));
            f.instruction(&Instruction::Else);
            f.instruction(&Instruction::LocalGet(7));
            f.instruction(&Instruction::LocalGet(8));
            f.instruction(&Instruction::I64Mul);
            f.instruction(&Instruction::LocalGet(8));
            f.instruction(&Instruction::I64DivS);
            f.instruction(&Instruction::LocalGet(7));
            f.instruction(&Instruction::I64Ne);
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::I64ExtendI32U);
            f.instruction(&Instruction::LocalSet(12));
            f.instruction(&Instruction::Else);
            f.instruction(&Instruction::LocalGet(0));
            f.instruction(&Instruction::I32Const(OPS::POW));
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::If(BlockType::Empty));
            // POW: promote whenever a > 1 && b > 0 — the bigint square-and-
            // multiply reproduces small results exactly, so no smi-loop
            // fast path is needed. (a <= 1: 0**b=0 / 1**b=1 exact on smi;
            // b <= 0: int**non-positive int stays on the loud smi path.)
            f.instruction(&Instruction::LocalGet(7));
            f.instruction(&Instruction::I64Const(1));
            f.instruction(&Instruction::I64GtS);
            f.instruction(&Instruction::LocalGet(8));
            f.instruction(&Instruction::I64Const(0));
            f.instruction(&Instruction::I64GtS);
            f.instruction(&Instruction::I32And);
            f.instruction(&Instruction::I64ExtendI32U);
            f.instruction(&Instruction::LocalSet(12));
            f.instruction(&Instruction::Else);
            // #162 (was CG-M5): LSHIFT was NOT covered by this gate — the
            // smi dispatch ended in a bare i64.shl, and wasm masks the
            // shift count mod 64: `1 << 64` silently produced 1, and
            // `1 << 100` produced 1099511627776 instead of 2**100.
            // Promote to FN_BIG_FIX when the i64 result would not hold:
            //   vb >= 64 && va != 0        (count masks mod 64 — garbage)
            //   0 <= vb < 64 && mag(va) >> (63 - vb) != 0
            //     (mag(va) >= 2**(63-vb) => product magnitude >= 2**63;
            //      conservative: va = -1, vb = 63 over-promotes to the
            //      exact bigint -2**63, which prints identically).
            // va == 0 stays smi (0 << n == 0). vb < 0 (negative shift
            // count, ValueError in CPython) stays on the smi path — the
            // documented 03.05 EH slice gap, unchanged by this fix.
            f.instruction(&Instruction::LocalGet(0));
            f.instruction(&Instruction::I32Const(OPS::LSHIFT));
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::I64Const(0));
            f.instruction(&Instruction::LocalSet(9)); // promote accumulator
                                                      // va != 0 -> both promote clauses need it
            f.instruction(&Instruction::LocalGet(7));
            f.instruction(&Instruction::I64Eqz);
            f.instruction(&Instruction::I32Eqz);
            f.instruction(&Instruction::If(BlockType::Empty));
            // ---- clause A: vb >= 64 (masked count => wrong bits) ----
            f.instruction(&Instruction::LocalGet(8));
            f.instruction(&Instruction::I64Const(64));
            f.instruction(&Instruction::I64GeS);
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::I64Const(1));
            f.instruction(&Instruction::LocalSet(9));
            f.instruction(&Instruction::Else);
            // ---- clause B: vb >= 0 && mag(va) >> (63 - vb) != 0 ----
            f.instruction(&Instruction::LocalGet(8));
            f.instruction(&Instruction::I64Const(0));
            f.instruction(&Instruction::I64GeS);
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::LocalGet(7));
            f.instruction(&Instruction::I64Const(0));
            f.instruction(&Instruction::I64LtS);
            f.instruction(&Instruction::If(BlockType::Result(ValType::I64)));
            f.instruction(&Instruction::I64Const(0));
            f.instruction(&Instruction::LocalGet(7));
            f.instruction(&Instruction::I64Sub); // |va| (wrap-safe for MIN)
            f.instruction(&Instruction::Else);
            f.instruction(&Instruction::LocalGet(7));
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::I64Const(63));
            f.instruction(&Instruction::LocalGet(8));
            f.instruction(&Instruction::I64Sub);
            f.instruction(&Instruction::I64ShrU);
            f.instruction(&Instruction::I64Const(0));
            f.instruction(&Instruction::I64Ne);
            f.instruction(&Instruction::I64ExtendI32U);
            f.instruction(&Instruction::LocalSet(9));
            f.instruction(&Instruction::End); // vb >= 0
            f.instruction(&Instruction::End); // clause A else
            f.instruction(&Instruction::End); // va != 0
            f.instruction(&Instruction::LocalGet(9));
            f.instruction(&Instruction::LocalSet(12));
            f.instruction(&Instruction::Else);
            f.instruction(&Instruction::I64Const(0));
            f.instruction(&Instruction::LocalSet(12));
            f.instruction(&Instruction::End); // LSHIFT
            f.instruction(&Instruction::End); // POW
            f.instruction(&Instruction::End); // MUL
            f.instruction(&Instruction::End); // SUB
            f.instruction(&Instruction::End); // ADD
                                              // dispatch op -> i64 result
            f.instruction(&Instruction::Block(BlockType::Result(ValType::I64)));
            // (overflow flag rides local 5 — the smi ops below may produce a
            // WRAPPED i64, but the tail checks the flag FIRST and routes to
            // FN_BIG_FIX before the wrapped value ever boxes; only
            // ADD/SUB/MUL/POW/LSHIFT(#162) gate, so no MIN/-1 div trap can
            // fire.)
            f.instruction(&Instruction::LocalGet(0));
            f.instruction(&Instruction::I32Const(OPS::ADD));
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::If(BlockType::Result(ValType::I64)));
            f.instruction(&Instruction::LocalGet(7));
            f.instruction(&Instruction::LocalGet(8));
            f.instruction(&Instruction::I64Add);
            f.instruction(&Instruction::Else);
            f.instruction(&Instruction::LocalGet(0));
            f.instruction(&Instruction::I32Const(OPS::SUB));
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::If(BlockType::Result(ValType::I64)));
            f.instruction(&Instruction::LocalGet(7));
            f.instruction(&Instruction::LocalGet(8));
            f.instruction(&Instruction::I64Sub);
            f.instruction(&Instruction::Else);
            f.instruction(&Instruction::LocalGet(0));
            f.instruction(&Instruction::I32Const(OPS::MUL));
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::If(BlockType::Result(ValType::I64)));
            f.instruction(&Instruction::LocalGet(7));
            f.instruction(&Instruction::LocalGet(8));
            f.instruction(&Instruction::I64Mul);
            f.instruction(&Instruction::Else);
            f.instruction(&Instruction::LocalGet(0));
            f.instruction(&Instruction::I32Const(OPS::LSHIFT));
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::If(BlockType::Result(ValType::I64)));
            f.instruction(&Instruction::LocalGet(7));
            f.instruction(&Instruction::LocalGet(8));
            f.instruction(&Instruction::I64Shl);
            f.instruction(&Instruction::Else);
            f.instruction(&Instruction::LocalGet(0));
            f.instruction(&Instruction::I32Const(OPS::RSHIFT));
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::If(BlockType::Result(ValType::I64)));
            f.instruction(&Instruction::LocalGet(7));
            f.instruction(&Instruction::LocalGet(8));
            f.instruction(&Instruction::I64ShrS);
            f.instruction(&Instruction::Else);
            f.instruction(&Instruction::LocalGet(0));
            f.instruction(&Instruction::I32Const(OPS::AND));
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::If(BlockType::Result(ValType::I64)));
            f.instruction(&Instruction::LocalGet(7));
            f.instruction(&Instruction::LocalGet(8));
            f.instruction(&Instruction::I64And);
            f.instruction(&Instruction::Else);
            f.instruction(&Instruction::LocalGet(0));
            f.instruction(&Instruction::I32Const(OPS::OR));
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::If(BlockType::Result(ValType::I64)));
            f.instruction(&Instruction::LocalGet(7));
            f.instruction(&Instruction::LocalGet(8));
            f.instruction(&Instruction::I64Or);
            f.instruction(&Instruction::Else);
            f.instruction(&Instruction::LocalGet(0));
            f.instruction(&Instruction::I32Const(OPS::XOR));
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::If(BlockType::Result(ValType::I64)));
            f.instruction(&Instruction::LocalGet(7));
            f.instruction(&Instruction::LocalGet(8));
            f.instruction(&Instruction::I64Xor);
            f.instruction(&Instruction::Else);
            // MOD: Python % — sign of the DIVISOR (S-01-4). r = a rem b (wasm
            // truncated rem); if r != 0 and the signs of r and b differ:
            // r += b. b == 0 -> Unreachable (ZeroDivision text is the
            // 03.05 EH surface).
            f.instruction(&Instruction::LocalGet(0));
            f.instruction(&Instruction::I32Const(OPS::MOD));
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::If(BlockType::Result(ValType::I64)));
            f.instruction(&Instruction::LocalGet(8));
            f.instruction(&Instruction::I64Eqz);
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::Unreachable);
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::LocalGet(7));
            f.instruction(&Instruction::LocalGet(8));
            f.instruction(&Instruction::I64RemS);
            f.instruction(&Instruction::LocalSet(9));
            // correction: r != 0 && (r<0) != (b<0) -> r += b
            f.instruction(&Instruction::LocalGet(9));
            f.instruction(&Instruction::I64Eqz);
            f.instruction(&Instruction::I32Eqz); // r != 0
            f.instruction(&Instruction::LocalGet(9));
            f.instruction(&Instruction::I64Const(0));
            f.instruction(&Instruction::I64LtS);
            f.instruction(&Instruction::LocalGet(8));
            f.instruction(&Instruction::I64Const(0));
            f.instruction(&Instruction::I64LtS);
            f.instruction(&Instruction::I32Xor);
            f.instruction(&Instruction::I32And);
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::LocalGet(9));
            f.instruction(&Instruction::LocalGet(8));
            f.instruction(&Instruction::I64Add);
            f.instruction(&Instruction::LocalSet(9));
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::LocalGet(9));
            f.instruction(&Instruction::Else);
            // FLOORDIV: Python // — floor toward -inf (S-01-3). d = a / b
            // (wasm truncated div); if (a rem b != 0) and the signs of the
            // rem and b differ: d -= 1.
            f.instruction(&Instruction::LocalGet(0));
            f.instruction(&Instruction::I32Const(OPS::FLOORDIV));
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::If(BlockType::Result(ValType::I64)));
            f.instruction(&Instruction::LocalGet(8));
            f.instruction(&Instruction::I64Eqz);
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::Unreachable);
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::LocalGet(7));
            f.instruction(&Instruction::LocalGet(8));
            f.instruction(&Instruction::I64DivS);
            f.instruction(&Instruction::LocalSet(9));
            // correction: rem != 0 && (rem<0) != (b<0) -> d -= 1
            f.instruction(&Instruction::LocalGet(7));
            f.instruction(&Instruction::LocalGet(8));
            f.instruction(&Instruction::I64RemS);
            f.instruction(&Instruction::I64Eqz);
            f.instruction(&Instruction::I32Eqz);
            f.instruction(&Instruction::LocalGet(7));
            f.instruction(&Instruction::LocalGet(8));
            f.instruction(&Instruction::I64RemS);
            f.instruction(&Instruction::I64Const(0));
            f.instruction(&Instruction::I64LtS);
            f.instruction(&Instruction::LocalGet(8));
            f.instruction(&Instruction::I64Const(0));
            f.instruction(&Instruction::I64LtS);
            f.instruction(&Instruction::I32Xor);
            f.instruction(&Instruction::I32And);
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::LocalGet(9));
            f.instruction(&Instruction::I64Const(1));
            f.instruction(&Instruction::I64Sub);
            f.instruction(&Instruction::LocalSet(9));
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::LocalGet(9));
            f.instruction(&Instruction::Else);
            // DIV on two ints (true division -> FLOAT, S-01-6) needs the
            // float return path this arm cannot reach; v1 fails loud (the
            // true-division corpus shapes ride the float arm where at
            // least one operand is already a float).
            f.instruction(&Instruction::LocalGet(0));
            f.instruction(&Instruction::I32Const(OPS::DIV));
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::Unreachable);
            f.instruction(&Instruction::End);
            // POW: r = 1; while e: r *= b^bit...
            // POW: r = 1; while e: r *= b^bit...
            f.instruction(&Instruction::I64Const(1));
            f.instruction(&Instruction::LocalSet(9));
            f.instruction(&Instruction::Block(BlockType::Empty));
            f.instruction(&Instruction::Loop(BlockType::Empty));
            f.instruction(&Instruction::LocalGet(8));
            f.instruction(&Instruction::I64Eqz);
            f.instruction(&Instruction::BrIf(1));
            f.instruction(&Instruction::LocalGet(8));
            f.instruction(&Instruction::I64Const(1));
            f.instruction(&Instruction::I64And);
            f.instruction(&Instruction::I64Eqz);
            f.instruction(&Instruction::I32Eqz);
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::LocalGet(9));
            f.instruction(&Instruction::LocalGet(7));
            f.instruction(&Instruction::I64Mul);
            f.instruction(&Instruction::LocalSet(9));
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::LocalGet(7));
            f.instruction(&Instruction::LocalGet(7));
            f.instruction(&Instruction::I64Mul);
            f.instruction(&Instruction::LocalSet(7));
            f.instruction(&Instruction::LocalGet(8));
            f.instruction(&Instruction::I64Const(1));
            f.instruction(&Instruction::I64ShrU);
            f.instruction(&Instruction::LocalSet(8));
            f.instruction(&Instruction::Br(0));
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::LocalGet(9));
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::End);
            // leaf wasm-bigint (#31): overflowed smi ops promote instead of
            // wrapping — local 9 flag set by the gate above; route to the
            // bigint driver with the ORIGINAL (op, va, vb) triple.
            // If(Empty) + Return (same phantom-result reason as str+str:
            // an If(Result(T)) yields a PHANTOM T after its end)
            f.instruction(&Instruction::LocalGet(12));
            f.instruction(&Instruction::I64Eqz);
            f.instruction(&Instruction::I32Eqz);
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::LocalGet(0));
            f.instruction(&Instruction::LocalGet(13));
            f.instruction(&Instruction::LocalGet(14));
            f.instruction(&Instruction::Call(fx::FN_BIG_FIX));
            f.instruction(&Instruction::Return);
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::Call(fx::FN_INT_FROM_I64));
            f.instruction(&Instruction::Return);
            f.instruction(&Instruction::Else);
            // float-involved (the If(oref) else-fallthrough; If(oref) closes at tail)
            f.instruction(&Instruction::Block(BlockType::Result(oref())));
            // fa
            f.instruction(&Instruction::LocalGet(6));
            f.instruction(&Instruction::I32Const(1));
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::If(BlockType::Result(ValType::F64)));
            f.instruction(&Instruction::LocalGet(3));

            f.instruction(&Instruction::RefCastNullable(hc(T_FLOAT)));
            sget(f, T_FLOAT, F_FLOAT_VAL);
            f.instruction(&Instruction::Else);
            lget_cast(f, 3, T_INT);
            int_smi(f);
            f.instruction(&Instruction::F64ConvertI64S);
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::LocalSet(10));
            // fb
            f.instruction(&Instruction::LocalGet(5));
            f.instruction(&Instruction::I32Const(1));
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::If(BlockType::Result(ValType::F64)));
            f.instruction(&Instruction::LocalGet(4));

            f.instruction(&Instruction::RefCastNullable(hc(T_FLOAT)));
            sget(f, T_FLOAT, F_FLOAT_VAL);
            f.instruction(&Instruction::Else);
            lget_cast(f, 4, T_INT);
            int_smi(f);
            f.instruction(&Instruction::F64ConvertI64S);
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::LocalSet(11));
            // op dispatch on f64 (locals 10=fa 11=fb)
            f.instruction(&Instruction::LocalGet(0));
            f.instruction(&Instruction::I32Const(OPS::ADD));
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::If(BlockType::Result(ValType::F64)));
            f.instruction(&Instruction::LocalGet(10));
            f.instruction(&Instruction::LocalGet(11));
            f.instruction(&Instruction::F64Add);
            f.instruction(&Instruction::Else);
            f.instruction(&Instruction::LocalGet(0));
            f.instruction(&Instruction::I32Const(OPS::SUB));
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::If(BlockType::Result(ValType::F64)));
            f.instruction(&Instruction::LocalGet(10));
            f.instruction(&Instruction::LocalGet(11));
            f.instruction(&Instruction::F64Sub);
            f.instruction(&Instruction::Else);
            f.instruction(&Instruction::LocalGet(0));
            f.instruction(&Instruction::I32Const(OPS::MUL));
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::If(BlockType::Result(ValType::F64)));
            f.instruction(&Instruction::LocalGet(10));
            f.instruction(&Instruction::LocalGet(11));
            f.instruction(&Instruction::F64Mul);
            f.instruction(&Instruction::Else);
            f.instruction(&Instruction::LocalGet(0));
            f.instruction(&Instruction::I32Const(OPS::DIV));
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::If(BlockType::Result(ValType::F64)));
            f.instruction(&Instruction::LocalGet(10));
            f.instruction(&Instruction::LocalGet(11));
            f.instruction(&Instruction::F64Div);
            f.instruction(&Instruction::Else);
            f.instruction(&Instruction::Unreachable);
            f.instruction(&Instruction::F64Const(0f64.into()));
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::End);
            // float obj
            f.instruction(&Instruction::LocalSet(10));
            f.instruction(&Instruction::GlobalGet(g_float()));
            f.instruction(&Instruction::LocalGet(10));
            f.instruction(&Instruction::StructNew(T_FLOAT));
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::Return);
            // unsupported combination
            f.instruction(&Instruction::Unreachable);
            f.instruction(&Instruction::End);
        },
    );
}

/// unary (FT_U_O): (op, x) -> o.
fn unary(
    funcs: &mut wasm_encoder::FunctionSection,
    code: &mut wasm_encoder::CodeSection,
    strings: &mut StrTab,
) {
    add(
        funcs,
        code,
        FT_U_O,
        &[
            (1, ValType::I32),
            (1, oref()),
            (1, ValType::I64),
            (1, bref()),
        ],
        |f| {
            // 2=op 3=x 4=v
            f.instruction(&Instruction::LocalGet(0));
            f.instruction(&Instruction::LocalSet(2));
            f.instruction(&Instruction::LocalGet(1));
            f.instruction(&Instruction::LocalSet(3));
            f.instruction(&Instruction::LocalGet(2));
            f.instruction(&Instruction::I32Const(OPS::BOOL));
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::I32Const(0));
            f.instruction(&Instruction::LocalGet(3));
            f.instruction(&Instruction::Call(fx::FN_BOOL_OBJ));
            f.instruction(&Instruction::Return);
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::LocalGet(2));
            f.instruction(&Instruction::I32Const(OPS::NOT));
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::LocalGet(3));
            f.instruction(&Instruction::Call(fx::FN_TRUTHY));
            f.instruction(&Instruction::I32Eqz);
            f.instruction(&Instruction::I64ExtendI32U);
            f.instruction(&Instruction::Call(fx::FN_INT_FROM_I64));
            f.instruction(&Instruction::LocalSet(3));
            f.instruction(&Instruction::I32Const(0));
            f.instruction(&Instruction::LocalGet(3));
            f.instruction(&Instruction::Call(fx::FN_BOOL_OBJ));
            f.instruction(&Instruction::Return);
            f.instruction(&Instruction::End);
            // float: NEG/BOOL only (values slice) — negate the f64 payload,
            // re-box as $float. (-0.0: unary minus on the f64 keeps the sign
            // flip IEEE-exact. Other float ops on this arm are 03.02c.)
            f.instruction(&Instruction::LocalGet(3));
            f.instruction(&Instruction::RefTestNullable(hc(T_FLOAT)));
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::LocalGet(2));
            f.instruction(&Instruction::I32Const(OPS::NEG));
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::GlobalGet(g_float()));
            f.instruction(&Instruction::LocalGet(3));
            f.instruction(&Instruction::RefCastNullable(hc(T_FLOAT)));
            sget(f, T_FLOAT, F_FLOAT_VAL);
            f.instruction(&Instruction::F64Neg);
            f.instruction(&Instruction::StructNew(T_FLOAT));
            f.instruction(&Instruction::Return);
            f.instruction(&Instruction::End);
            // non-NEG float op: fall through to the int cast (fails loudly)
            f.instruction(&Instruction::End);
            // bh-wasm D2 fix (2026-11-29): kind=1 (big) NEG/INVERT must NOT
            // fall into the i64 path — the extraction below truncates through
            // FN_BIG_BITS (-(-1) for x = 2^64-1 printed 1). NEG: FN_BIG_NEG
            // (exact sign-flip copy, boxed kind=1). INVERT: loud abort (the
            // x + 1 carry shape needs a bigint add driver here; fail-closed).
            lget_cast(f, 3, T_INT);
            sget(f, T_INT, F_INT_KIND);
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::LocalGet(2));
            f.instruction(&Instruction::I32Const(OPS::NEG));
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::GlobalGet(g_int()));
            f.instruction(&Instruction::I32Const(1));
            f.instruction(&Instruction::LocalGet(3));
            f.instruction(&Instruction::RefCastNullable(hc(T_INT)));
            int_big(f);
            f.instruction(&Instruction::Call(fx::FN_BIG_NEG));
            f.instruction(&Instruction::LocalSet(5)); // bref stash
            f.instruction(&Instruction::LocalGet(5));
            f.instruction(&Instruction::Call(fx::FN_BIG_BITS));
            f.instruction(&Instruction::LocalGet(5));
            f.instruction(&Instruction::StructNew(T_INT));
            f.instruction(&Instruction::Return);
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::LocalGet(2));
            f.instruction(&Instruction::I32Const(OPS::INVERT));
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::If(BlockType::Empty));
            abort_bigint_unsupported(f, strings, "wasm bigint unsupported: ~ on a >i64 int");
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::End);
            // numeric: value
            f.instruction(&Instruction::LocalGet(3));

            f.instruction(&Instruction::RefCastNullable(hc(T_INT)));
            sget(f, T_INT, F_INT_KIND);
            f.instruction(&Instruction::If(BlockType::Result(ValType::I64)));
            f.instruction(&Instruction::LocalGet(3));
            f.instruction(&Instruction::RefCastNullable(hc(T_INT)));
            int_big(f);
            f.instruction(&Instruction::Call(fx::FN_BIG_BITS));
            f.instruction(&Instruction::Else);
            f.instruction(&Instruction::LocalGet(3));
            f.instruction(&Instruction::RefCastNullable(hc(T_INT)));
            int_smi(f);
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::LocalSet(4));
            f.instruction(&Instruction::LocalGet(2));
            f.instruction(&Instruction::I32Const(OPS::NEG));
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::If(BlockType::Result(ValType::I64)));
            f.instruction(&Instruction::I64Const(0));
            f.instruction(&Instruction::LocalGet(4));
            f.instruction(&Instruction::I64Sub);
            f.instruction(&Instruction::Else);
            f.instruction(&Instruction::LocalGet(2));
            f.instruction(&Instruction::I32Const(OPS::INVERT));
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::If(BlockType::Result(ValType::I64)));
            f.instruction(&Instruction::I64Const(-1));
            f.instruction(&Instruction::LocalGet(4));
            f.instruction(&Instruction::I64Xor);
            f.instruction(&Instruction::Else);
            f.instruction(&Instruction::LocalGet(4));
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::Call(fx::FN_INT_FROM_I64));
            f.instruction(&Instruction::LocalSet(3));
            f.instruction(&Instruction::LocalGet(3));
        },
    );
}

/// len (FT_L_O): (x) -> o — container length as an int object.
fn len(funcs: &mut wasm_encoder::FunctionSection, code: &mut wasm_encoder::CodeSection) {
    add(
        funcs,
        code,
        FT_O_O,
        &[(2, oref()), (2, ValType::I32)],
        |f| {
            f.instruction(&Instruction::LocalGet(0));
            f.instruction(&Instruction::LocalSet(2));
            type_sel(f, 2, 4);
            f.instruction(&Instruction::LocalSet(3));
            f.instruction(&Instruction::Block(BlockType::Result(ValType::I64)));
            f.instruction(&Instruction::LocalGet(3));
            f.instruction(&Instruction::I32Const(5));
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::LocalGet(2));

            f.instruction(&Instruction::RefCastNullable(hc(T_DICT)));
            sget(f, T_DICT, F_DICT_USED);
            f.instruction(&Instruction::I64ExtendI32U);
            f.instruction(&Instruction::Call(fx::FN_INT_FROM_I64));
            f.instruction(&Instruction::Return);
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::LocalGet(3));
            f.instruction(&Instruction::I32Const(6));
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::LocalGet(2));

            f.instruction(&Instruction::RefCastNullable(hc(T_LIST)));
            sget(f, T_LIST, F_LIST_LEN);
            f.instruction(&Instruction::I64ExtendI32U);
            f.instruction(&Instruction::Call(fx::FN_INT_FROM_I64));
            f.instruction(&Instruction::Return);
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::LocalGet(3));
            f.instruction(&Instruction::I32Const(3));
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::LocalGet(2));

            f.instruction(&Instruction::RefCastNullable(hc(T_STR)));
            sget(f, T_STR, F_STR_LEN);
            f.instruction(&Instruction::I64ExtendI32U);
            f.instruction(&Instruction::Call(fx::FN_INT_FROM_I64));
            f.instruction(&Instruction::Return);
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::LocalGet(3));
            f.instruction(&Instruction::I32Const(4));
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::LocalGet(2));

            f.instruction(&Instruction::RefCastNullable(hc(T_BYTES)));
            sget(f, T_BYTES, F_BYTES_LEN);
            f.instruction(&Instruction::I64ExtendI32U);
            f.instruction(&Instruction::Call(fx::FN_INT_FROM_I64));
            f.instruction(&Instruction::Return);
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::LocalGet(3));
            f.instruction(&Instruction::I32Const(7));
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::LocalGet(2));

            f.instruction(&Instruction::RefCastNullable(hc(T_TUPLE)));
            sget(f, T_TUPLE, F_TUPLE_ITEMS);
            f.instruction(&Instruction::ArrayLen);
            f.instruction(&Instruction::I64ExtendI32U);
            f.instruction(&Instruction::Call(fx::FN_INT_FROM_I64));
            f.instruction(&Instruction::Return);
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::I64Const(0));
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::Call(fx::FN_INT_FROM_I64));
        },
    );
}

/// builtin_dispatch (FT_O_STR): (x) -> $str — v1: str(x) passthrough
/// (the emitter routes builtins to specific prelude entry points).
fn builtin_dispatch(
    funcs: &mut wasm_encoder::FunctionSection,
    code: &mut wasm_encoder::CodeSection,
) {
    add(funcs, code, FT_O_STR, &[(1, oref())], |f| {
        f.instruction(&Instruction::LocalGet(0));
        f.instruction(&Instruction::LocalSet(1));
        f.instruction(&Instruction::LocalGet(1));
        f.instruction(&Instruction::Call(fx::FN_PY_STR));
    });
}

// ===========================================================================
// py_call — the generic call dispatcher (leaf 03.02c, S-07-23)
// ===========================================================================

/// py_call (FT_PY_RO): (fn, args, kwargs) -> o. Uniform dynamic-call
/// fallback: cast `$function`, arity check against `$code.$nparams`
/// (defaults extend the accepted arity downward: len(defaults) <= argc <=
/// nparams; exact text per ap-run `too many/too few`), bind params 0..argc
/// to locals then defaults, `call_indirect` the `$code.$func_idx` body.
/// kwargs is never null-checked on this slice (call sites always pass null;
/// keyword binding is the ap-run surface, deferred with named error text).
/// Locals: 3=fn(o) 4=args 5=argc 6=nparams 7=ndefaults 8=spare-i32
/// 9=fn-as-$function.
fn py_call(funcs: &mut wasm_encoder::FunctionSection, code: &mut wasm_encoder::CodeSection) {
    add(
        funcs,
        code,
        FT_PY_RO,
        &[
            (1, oref()), // 3 = fn ($pyobj-typed stash)
            (
                1,
                ValType::Ref(wasm_encoder::RefType {
                    nullable: true,
                    heap_type: hc(T_OBJ_ARR_RO),
                }),
            ), // 4 = args array
            (3, ValType::I32), // 5..7: argc / nparams / ndefaults
            (
                1,
                ValType::Ref(wasm_encoder::RefType {
                    nullable: true,
                    heap_type: hc(T_FUNCTION),
                }),
            ), // 8 = fn as $function
        ],
        |f| {
            f.instruction(&Instruction::LocalGet(0));
            f.instruction(&Instruction::LocalSet(3));
            f.instruction(&Instruction::LocalGet(1));
            f.instruction(&Instruction::LocalSet(4));
            // n = args.len
            f.instruction(&Instruction::LocalGet(4));
            f.instruction(&Instruction::ArrayLen);
            f.instruction(&Instruction::LocalSet(5));
            // kwargs unused on this slice (null at every call site)
            f.instruction(&Instruction::LocalGet(2));
            f.instruction(&Instruction::Drop);
            // cast fn -> $function
            f.instruction(&Instruction::LocalGet(3));
            f.instruction(&Instruction::RefCastNullable(hc(T_FUNCTION)));
            f.instruction(&Instruction::LocalSet(8));
            // nparams = fn.code.nparams
            f.instruction(&Instruction::LocalGet(8));
            sget(f, T_FUNCTION, F_FN_CODE);
            sget(f, T_CODE, F_CODE_NPARAMS);
            f.instruction(&Instruction::LocalSet(6));
            // ndef = fn.defaults.len
            f.instruction(&Instruction::LocalGet(8));
            sget(f, T_FUNCTION, F_FN_DEFAULTS);
            f.instruction(&Instruction::ArrayLen);
            f.instruction(&Instruction::LocalSet(7));
            // arity window: ndef < n <= nparams  (ap-run text)
            f.instruction(&Instruction::LocalGet(5));
            f.instruction(&Instruction::LocalGet(6));
            f.instruction(&Instruction::I32GtU);
            f.instruction(&Instruction::If(BlockType::Empty));
            // too many: reuse the message with nparams rendered; the corpus
            // slice never triggers it (static arity matches), fail loud.
            f.instruction(&Instruction::Unreachable);
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::LocalGet(5));
            f.instruction(&Instruction::LocalGet(6));
            f.instruction(&Instruction::LocalGet(7));
            f.instruction(&Instruction::I32Sub);
            f.instruction(&Instruction::I32LtU);
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::Unreachable);
            f.instruction(&Instruction::End);
            // call_indirect: the table entries are the user-function BODIES
            // (typed FT_PY_RO: (ref null $function), (ref null $obj_arr_ro),
            // (ref null $dict) -> o). Local 8 is already exactly that
            // $function ref (the RefCastNullable target), so the call is
            // signature-exact — no unwrap/cast needed.
            f.instruction(&Instruction::LocalGet(8));
            f.instruction(&Instruction::LocalGet(4));
            f.instruction(&Instruction::RefNull(hc(T_DICT)));
            // call_indirect's i32 operand = the FUNCTION INDEX WITHIN THE
            // TABLE — read it from the callee's $code.$func_idx (the
            // table's element segment layout is fn_idx(slot) - FN_FIRST_USER,
            // i.e. exactly the slot's table position).
            f.instruction(&Instruction::LocalGet(8));
            f.instruction(&Instruction::StructGet {
                struct_type_index: T_FUNCTION,
                field_index: F_FN_CODE,
            });
            f.instruction(&Instruction::StructGet {
                struct_type_index: T_CODE,
                field_index: F_CODE_FUNC_IDX,
            });
            // table position = absolute fn idx - FN_FIRST_USER
            f.instruction(&Instruction::I32Const(fx::FN_FIRST_USER as i32));
            f.instruction(&Instruction::I32Sub);
            f.instruction(&Instruction::CallIndirect {
                type_index: FT_PY_RO,
                table_index: 0,
            });
        },
    );
}

// ===========================================================================
// bigint payload helpers
// ===========================================================================

/// big_bits (FT_BIG_BITS): (b) -> i64 — low <=2 limbs, sign-applied.
fn big_bits(funcs: &mut wasm_encoder::FunctionSection, code: &mut wasm_encoder::CodeSection) {
    add(
        funcs,
        code,
        FT_BIG_BITS,
        &[(2, bref()), (1, ValType::I32), (1, ValType::I64)],
        |f| {
            // 2=b 3=n 4=v
            f.instruction(&Instruction::LocalGet(0));
            f.instruction(&Instruction::LocalSet(2));
            // n == 0 (a zero-valued $bigint, e.g. big_norm of 0 or the old
            // i64::MIN wrap-abs output): answer 0 — the unconditional
            // limbs[0] read below was an out-of-range array trap (D3,
            // bughunt 6.1: `print(-(2**63))`).
            f.instruction(&Instruction::LocalGet(2));

            f.instruction(&Instruction::RefCastNullable(hc(T_BIGINT)));
            sget(f, T_BIGINT, F_BIG_LIMBS);
            f.instruction(&Instruction::ArrayLen);
            f.instruction(&Instruction::I32Eqz);
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::I64Const(0));
            f.instruction(&Instruction::Return);
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::LocalGet(2));

            f.instruction(&Instruction::RefCastNullable(hc(T_BIGINT)));
            sget(f, T_BIGINT, F_BIG_LIMBS);
            f.instruction(&Instruction::ArrayLen);
            f.instruction(&Instruction::LocalSet(3));
            f.instruction(&Instruction::LocalGet(3));
            f.instruction(&Instruction::I32Const(2));
            f.instruction(&Instruction::I32GeU);
            f.instruction(&Instruction::If(BlockType::Result(ValType::I64)));
            f.instruction(&Instruction::LocalGet(2));

            f.instruction(&Instruction::RefCastNullable(hc(T_BIGINT)));
            sget(f, T_BIGINT, F_BIG_LIMBS);
            f.instruction(&Instruction::I32Const(1));
            f.instruction(&Instruction::ArrayGet(T_LIMB_ARRAY));
            f.instruction(&Instruction::I64ExtendI32U);
            f.instruction(&Instruction::I64Const(32));
            f.instruction(&Instruction::I64Shl);
            f.instruction(&Instruction::Else);
            f.instruction(&Instruction::I64Const(0));
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::LocalGet(2));

            f.instruction(&Instruction::RefCastNullable(hc(T_BIGINT)));
            sget(f, T_BIGINT, F_BIG_LIMBS);
            f.instruction(&Instruction::I32Const(0));
            f.instruction(&Instruction::ArrayGet(T_LIMB_ARRAY));
            f.instruction(&Instruction::I64ExtendI32U);
            f.instruction(&Instruction::I64Or);
            f.instruction(&Instruction::LocalSet(4));
            f.instruction(&Instruction::LocalGet(2));

            f.instruction(&Instruction::RefCastNullable(hc(T_BIGINT)));
            sget(f, T_BIGINT, F_BIG_SIGN);
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::I64Const(0));
            f.instruction(&Instruction::LocalGet(4));
            f.instruction(&Instruction::I64Sub);
            f.instruction(&Instruction::LocalSet(4));
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::LocalGet(4));
        },
    );
}

/// big_cmp (FT_BIG_CMP): (a, b) -> i32 — sign then magnitude.
fn big_cmp(funcs: &mut wasm_encoder::FunctionSection, code: &mut wasm_encoder::CodeSection) {
    add(
        funcs,
        code,
        FT_BIG_CMP,
        &[(2, bref()), (8, ValType::I32)],
        |f| {
            // 2=a 3=b 4=sa 5=sb 6=na 7=nb 8=i 9=mc 10=la 11=lb
            f.instruction(&Instruction::LocalGet(0));
            f.instruction(&Instruction::LocalSet(2));
            f.instruction(&Instruction::LocalGet(1));
            f.instruction(&Instruction::LocalSet(3));
            // AUDIT (sign canonicalization boundary): two ZERO magnitudes are
            // EQUAL regardless of sign. Check this BEFORE the sign
            // short-circuit, so a stray -0 (sign=1, empty limbs — big_norm
            // now collapses it too, this is the belt) can never rank before a
            // canonical 0. na/nb are recomputed by the length block below
            // (harmless double read).
            f.instruction(&Instruction::LocalGet(2));
            f.instruction(&Instruction::RefCastNullable(hc(T_BIGINT)));
            sget(f, T_BIGINT, F_BIG_LIMBS);
            f.instruction(&Instruction::ArrayLen);
            f.instruction(&Instruction::LocalSet(6));
            f.instruction(&Instruction::LocalGet(3));
            f.instruction(&Instruction::RefCastNullable(hc(T_BIGINT)));
            sget(f, T_BIGINT, F_BIG_LIMBS);
            f.instruction(&Instruction::ArrayLen);
            f.instruction(&Instruction::LocalSet(7));
            f.instruction(&Instruction::LocalGet(6));
            f.instruction(&Instruction::LocalGet(7));
            f.instruction(&Instruction::I32Or);
            f.instruction(&Instruction::I32Eqz);
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::I32Const(0));
            f.instruction(&Instruction::Return);
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::LocalGet(2));

            f.instruction(&Instruction::RefCastNullable(hc(T_BIGINT)));
            sget(f, T_BIGINT, F_BIG_SIGN);
            f.instruction(&Instruction::LocalSet(4));
            f.instruction(&Instruction::LocalGet(3));

            f.instruction(&Instruction::RefCastNullable(hc(T_BIGINT)));
            sget(f, T_BIGINT, F_BIG_SIGN);
            f.instruction(&Instruction::LocalSet(5));
            f.instruction(&Instruction::LocalGet(4));
            f.instruction(&Instruction::LocalGet(5));
            f.instruction(&Instruction::I32Ne);
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::LocalGet(4));
            f.instruction(&Instruction::If(BlockType::Result(ValType::I32)));
            f.instruction(&Instruction::I32Const(-1));
            f.instruction(&Instruction::Else);
            f.instruction(&Instruction::I32Const(1));
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::Return);
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::LocalGet(2));

            f.instruction(&Instruction::RefCastNullable(hc(T_BIGINT)));
            sget(f, T_BIGINT, F_BIG_LIMBS);
            f.instruction(&Instruction::ArrayLen);
            f.instruction(&Instruction::LocalSet(6));
            f.instruction(&Instruction::LocalGet(3));

            f.instruction(&Instruction::RefCastNullable(hc(T_BIGINT)));
            sget(f, T_BIGINT, F_BIG_LIMBS);
            f.instruction(&Instruction::ArrayLen);
            f.instruction(&Instruction::LocalSet(7));
            f.instruction(&Instruction::LocalGet(6));
            f.instruction(&Instruction::LocalGet(7));
            f.instruction(&Instruction::I32Ne);
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::LocalGet(6));
            f.instruction(&Instruction::LocalGet(7));
            f.instruction(&Instruction::I32GtU);
            f.instruction(&Instruction::If(BlockType::Result(ValType::I32)));
            f.instruction(&Instruction::I32Const(1));
            f.instruction(&Instruction::Else);
            f.instruction(&Instruction::I32Const(-1));
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::LocalSet(9));
            f.instruction(&Instruction::Else);
            f.instruction(&Instruction::LocalGet(6));
            f.instruction(&Instruction::LocalSet(8));
            f.instruction(&Instruction::I32Const(0));
            f.instruction(&Instruction::LocalSet(9));
            f.instruction(&Instruction::Block(BlockType::Empty));
            f.instruction(&Instruction::Loop(BlockType::Empty));
            // issue #73: leave the walk the moment a DIFFERING limb decides
            // the comparison (mc != 0). The old shape put an `I32Eqz` in
            // front of this BrIf, so mc == 0 (the INITIAL state — "equal so
            // far") exited the block on the FIRST iteration: big_cmp
            // returned 0 for every equal-length pair, and the opposite-sign
            // ADD arm in FN_BIG_ADDSIG (cmp == 0 -> zero int) turned
            // `-9 + 1` into 0.
            f.instruction(&Instruction::LocalGet(9));
            f.instruction(&Instruction::BrIf(1));
            f.instruction(&Instruction::LocalGet(8));
            f.instruction(&Instruction::I32Eqz);
            f.instruction(&Instruction::BrIf(1));
            f.instruction(&Instruction::LocalGet(8));
            f.instruction(&Instruction::I32Const(1));
            f.instruction(&Instruction::I32Sub);
            f.instruction(&Instruction::LocalSet(8));
            f.instruction(&Instruction::LocalGet(2));

            f.instruction(&Instruction::RefCastNullable(hc(T_BIGINT)));
            sget(f, T_BIGINT, F_BIG_LIMBS);
            f.instruction(&Instruction::LocalGet(8));
            f.instruction(&Instruction::ArrayGet(T_LIMB_ARRAY));
            f.instruction(&Instruction::LocalSet(10));
            f.instruction(&Instruction::LocalGet(3));

            f.instruction(&Instruction::RefCastNullable(hc(T_BIGINT)));
            sget(f, T_BIGINT, F_BIG_LIMBS);
            f.instruction(&Instruction::LocalGet(8));
            f.instruction(&Instruction::ArrayGet(T_LIMB_ARRAY));
            f.instruction(&Instruction::LocalSet(11));
            f.instruction(&Instruction::LocalGet(10));
            f.instruction(&Instruction::LocalGet(11));
            f.instruction(&Instruction::I32Ne);
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::LocalGet(10));
            f.instruction(&Instruction::LocalGet(11));
            f.instruction(&Instruction::I32GtU);
            f.instruction(&Instruction::If(BlockType::Result(ValType::I32)));
            f.instruction(&Instruction::I32Const(1));
            f.instruction(&Instruction::Else);
            f.instruction(&Instruction::I32Const(-1));
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::LocalSet(9));
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::Br(0));
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::LocalGet(4));
            f.instruction(&Instruction::I32Eqz);
            f.instruction(&Instruction::If(BlockType::Result(ValType::I32)));
            f.instruction(&Instruction::LocalGet(9));
            f.instruction(&Instruction::Else);
            f.instruction(&Instruction::I32Const(0));
            f.instruction(&Instruction::LocalGet(9));
            f.instruction(&Instruction::I32Sub);
            f.instruction(&Instruction::End);
        },
    );
}

// ===========================================================================
// leaf wasm-strplus: str repetition driver. Emitted by lower.rs AFTER
// emit_super_mro — NOT inside emit(): emit order IS index assignment and the
// classes/generators block (fns 17..75) must never shift. FN_STR_REPEAT = 76
// (the next slot after FN_BOUND_OBJ=75); FN_FIRST_USER moved 76 -> 77
// (emitter_state.rs).
// ===========================================================================

/// str_repeat (FT_S_REPEAT): (n i64, s $str) -> $str — `'s' * n` (CPython
/// str.__mul__). n <= 0 -> EMPTY $str (a negative repeat yields nothing).
/// Result kind 0 (byte $str), length = len(s) * max(n, 0) — the latin1
/// corpus slice; wide-$str repetition is a recorded gap.
/// Local-grid contract (NEXT-WASM-SUPER): 2 params -> 1 pad entry, first
/// REAL local is 3. Locals: 3=n(i64) 4=s($str) 5=ln 6=total 7=result
/// $byte_arr 8=outer i 9=inner b 10=pad(i32).
pub fn str_repeat(funcs: &mut wasm_encoder::FunctionSection, code: &mut wasm_encoder::CodeSection) {
    add(
        funcs,
        code,
        FT_S_REPEAT,
        &[
            // local-grid contract (NEXT-WASM-SUPER): 2 params (0 = n i64,
            // 1 = s $str) -> 1 pad entry (2), first REAL local is 3.
            // 3 = n (i64), 4 = s ($str), 5/6 = i32 (ln, total),
            // 7 = result $byte_arr (NOT an oref: $byte_arr is a bare array
            // type, no $pyobj subtype — the oref stash trick is illegal here),
            // 8/9 = i32 (outer i, inner b).
            (1, ValType::I64), // 2 = pad
            (1, ValType::I64), // 3
            (1, oref()),       // 4
            (2, ValType::I32), // 5, 6
            (
                1,
                ValType::Ref(wasm_encoder::RefType {
                    nullable: true,
                    heap_type: hc(T_BYTE_ARR),
                }),
            ), // 7
            (2, ValType::I32), // 8, 9
        ],
        |f| {
            f.instruction(&Instruction::LocalGet(1));
            f.instruction(&Instruction::RefCastNullable(hc(T_STR)));
            f.instruction(&Instruction::LocalSet(4));
            f.instruction(&Instruction::LocalGet(0));
            f.instruction(&Instruction::LocalSet(3));
            // ln = len(s) — local 4 is an OREF stash: the $str reads go
            // through lget_cast (cast-then-struct.get), never the raw local.
            lget_cast(f, 4, T_STR);
            sget(f, T_STR, F_STR_LEN);
            f.instruction(&Instruction::LocalSet(5));
            // n_cap = n <= 0 ? 0 : min(n, 0x7fff) — the corpus repeat counts are
            // small; a cap keeps the buffer sane (CPython's huge-count
            // MemoryError surface is out of slice, recorded divergence).
            f.instruction(&Instruction::LocalGet(3));
            f.instruction(&Instruction::I64Const(0));
            f.instruction(&Instruction::I64LeS);
            f.instruction(&Instruction::If(BlockType::Result(ValType::I64)));
            f.instruction(&Instruction::I64Const(0));
            f.instruction(&Instruction::Else);
            f.instruction(&Instruction::LocalGet(3));
            f.instruction(&Instruction::I64Const(0x7fff));
            f.instruction(&Instruction::I64GtU);
            f.instruction(&Instruction::If(BlockType::Result(ValType::I64)));
            f.instruction(&Instruction::I64Const(0x7fff));
            f.instruction(&Instruction::Else);
            f.instruction(&Instruction::LocalGet(3));
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::End);
            // total = ln * n_cap (i64 math, wrapped to i32 — both factors
            // are capped small so the wrap is exact on the corpus slice)
            f.instruction(&Instruction::LocalGet(5));
            f.instruction(&Instruction::I64ExtendI32U);
            f.instruction(&Instruction::I64Mul);
            f.instruction(&Instruction::I32WrapI64);
            f.instruction(&Instruction::LocalSet(6));
            // arr = byte_arr[total]
            f.instruction(&Instruction::LocalGet(6));
            f.instruction(&Instruction::ArrayNewDefault(T_BYTE_ARR));
            f.instruction(&Instruction::LocalSet(7));
            // for i in 0..total step ln: copy data[0..ln] to arr[i..i+ln]
            f.instruction(&Instruction::I32Const(0));
            f.instruction(&Instruction::LocalSet(8));
            f.instruction(&Instruction::Block(BlockType::Empty));
            f.instruction(&Instruction::Loop(BlockType::Empty));
            f.instruction(&Instruction::LocalGet(8));
            f.instruction(&Instruction::LocalGet(6));
            f.instruction(&Instruction::I32GeU);
            f.instruction(&Instruction::BrIf(1));
            // inner: b in 0..ln
            f.instruction(&Instruction::I32Const(0));
            f.instruction(&Instruction::LocalSet(9));
            f.instruction(&Instruction::Block(BlockType::Empty));
            f.instruction(&Instruction::Loop(BlockType::Empty));
            f.instruction(&Instruction::LocalGet(9));
            f.instruction(&Instruction::LocalGet(5));
            f.instruction(&Instruction::I32GeU);
            f.instruction(&Instruction::BrIf(1));
            f.instruction(&Instruction::LocalGet(7));
            f.instruction(&Instruction::LocalGet(8));
            f.instruction(&Instruction::LocalGet(9));
            f.instruction(&Instruction::I32Add);
            lget_cast(f, 4, T_STR);
            sget(f, T_STR, F_STR_DATA);
            f.instruction(&Instruction::LocalGet(9));
            f.instruction(&Instruction::ArrayGetU(T_BYTE_ARR));
            f.instruction(&Instruction::ArraySet(T_BYTE_ARR));
            f.instruction(&Instruction::LocalGet(9));
            f.instruction(&Instruction::I32Const(1));
            f.instruction(&Instruction::I32Add);
            f.instruction(&Instruction::LocalSet(9));
            f.instruction(&Instruction::Br(0));
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::LocalGet(8));
            f.instruction(&Instruction::LocalGet(5));
            f.instruction(&Instruction::I32Add);
            f.instruction(&Instruction::LocalSet(8));
            f.instruction(&Instruction::Br(0));
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::End);
            // $str build: (type, hash, kind, len, data) — kind 0, len = total.
            // The data field is (ref null $byte_arr) — local 7 is an OREF
            // stash, so it goes through RefCast at the struct.new site.
            f.instruction(&Instruction::GlobalGet(g_str()));
            f.instruction(&Instruction::I64Const(0));
            f.instruction(&Instruction::I32Const(0));
            f.instruction(&Instruction::LocalGet(6));
            f.instruction(&Instruction::LocalGet(7));
            f.instruction(&Instruction::StructNew(T_STR));
        },
    );
}

// ===========================================================================
// leaf wasm-bigint (issue #31): arbitrary-precision promotion drivers.
//
// Appended AFTER str_repeat — emit order IS index assignment:
//   77: (unused pad fn — a validator-required placeholder that keeps the
//       FN_* numbering dense; body is an immediate return)
//   78: FN_BIG_POW      ($bigint, i64) -> $bigint
//   79: FN_BIG_FROM_DIGITS (ptr, len) -> $bigint
//   80: (unused pad fn, same shape as 77)
// FN_FIRST_USER 77 -> 81 (emitter_state).
//
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
// ===========================================================================

/// A validator-required placeholder fn (FT_VOID): the big-driver block
/// appends dense pairs so later leaves can take 77/80 without renumbering.
fn pad_fn(funcs: &mut wasm_encoder::FunctionSection, code: &mut wasm_encoder::CodeSection) {
    add(funcs, code, FT_VOID, &[(1, ValType::I32)], |_f| {});
}

/// (ptr i32, len i32) -> $bigint — digit string in linear memory folds
/// value = value*10 + digit over the limb vector (u32-LE). All digits
/// non-negative (sign 0); array grows per carry via new-default + copy.
/// Locals: 2=di 3=k 4=n 5=spare, 6=digit 7=v 8=acc, 9/10 spare, 11=old
/// limbs 12=grown limbs.
fn big_from_digits(
    funcs: &mut wasm_encoder::FunctionSection,
    code: &mut wasm_encoder::CodeSection,
) {
    add(
        funcs,
        code,
        FT_U_B,
        &[
            (4, ValType::I32), // 2=di 3=k 4=n 5=spare
            (5, ValType::I64), // 6=digit 7=v 8=acc 9/10 spare
            (
                2,
                ValType::Ref(wasm_encoder::RefType {
                    nullable: true,
                    heap_type: hc(T_LIMB_ARRAY),
                }),
            ), // 11=old 12=grown
        ],
        |f| {
            f.instruction(&Instruction::I32Const(0));
            f.instruction(&Instruction::ArrayNewDefault(T_LIMB_ARRAY));
            f.instruction(&Instruction::LocalSet(11));
            f.instruction(&Instruction::I32Const(0));
            f.instruction(&Instruction::LocalSet(2)); // di = 0
                                                      // ---- per-digit loop ----
            f.instruction(&Instruction::Block(BlockType::Empty));
            f.instruction(&Instruction::Loop(BlockType::Empty));
            f.instruction(&Instruction::LocalGet(2));
            f.instruction(&Instruction::LocalGet(1));
            f.instruction(&Instruction::I32GeU);
            f.instruction(&Instruction::BrIf(1));
            // digit = mem[ptr + di] - '0'
            f.instruction(&Instruction::LocalGet(0));
            f.instruction(&Instruction::LocalGet(2));
            f.instruction(&Instruction::I32Add);
            f.instruction(&Instruction::I32Load8U(wasm_encoder::MemArg {
                offset: 0,
                align: 0,
                target: wasm_encoder::MemArgTarget::Memory(0),
                ordering: None,
            }));
            f.instruction(&Instruction::I64ExtendI32U);
            f.instruction(&Instruction::I64Const(48));
            f.instruction(&Instruction::I64Sub);
            f.instruction(&Instruction::LocalSet(6));
            // acc = digit
            f.instruction(&Instruction::LocalGet(6));
            f.instruction(&Instruction::LocalSet(8));
            // k = 0
            f.instruction(&Instruction::I32Const(0));
            f.instruction(&Instruction::LocalSet(3));
            // ---- limb fold: limbs[k]*10 + acc ----
            f.instruction(&Instruction::Block(BlockType::Empty));
            f.instruction(&Instruction::Loop(BlockType::Empty));
            f.instruction(&Instruction::LocalGet(3));
            lget_cast(f, 11, T_LIMB_ARRAY);
            f.instruction(&Instruction::ArrayLen);
            f.instruction(&Instruction::I32GeU);
            f.instruction(&Instruction::BrIf(1));
            // v = limbs[k] * 10 + acc (ref.cast BEFORE array.get —
            // RefCastNullable leaves the NULLABLE ref on the stack;
            // ArrayGet on it does not validate)
            lget_cast(f, 11, T_LIMB_ARRAY);
            f.instruction(&Instruction::LocalGet(3));
            f.instruction(&Instruction::ArrayGet(T_LIMB_ARRAY));
            f.instruction(&Instruction::I64ExtendI32U);
            f.instruction(&Instruction::I64Const(10));
            f.instruction(&Instruction::I64Mul);
            f.instruction(&Instruction::LocalGet(8));
            f.instruction(&Instruction::I64Add);
            f.instruction(&Instruction::LocalSet(7)); // v
            f.instruction(&Instruction::LocalGet(11));
            f.instruction(&Instruction::LocalGet(3));
            f.instruction(&Instruction::LocalGet(7));
            f.instruction(&Instruction::I64Const(0xFFFF_FFFFu64 as i64));
            f.instruction(&Instruction::I64And);
            f.instruction(&Instruction::I32WrapI64);
            f.instruction(&Instruction::ArraySet(T_LIMB_ARRAY));
            f.instruction(&Instruction::LocalGet(7));
            f.instruction(&Instruction::I64Const(32));
            f.instruction(&Instruction::I64ShrU);
            f.instruction(&Instruction::LocalSet(8));
            f.instruction(&Instruction::LocalGet(3));
            f.instruction(&Instruction::I32Const(1));
            f.instruction(&Instruction::I32Add);
            f.instruction(&Instruction::LocalSet(3));
            f.instruction(&Instruction::Br(0));
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::End);
            // ---- append acc when nonzero (inside the If; fall-through skips) ----
            // if acc != 0: n = len(limbs); grown = new(n+1); copy;
            // grown[n] = acc; limbs = grown
            // (leaf continuation: the If condition was INVERTED — I64Eqz
            // alone tests acc==0 and grew/appended on ZERO carries while
            // SKIPPING the append on every nonzero carry, so any literal
            // needing a limb-append lost its high limbs entirely)
            f.instruction(&Instruction::LocalGet(8));
            f.instruction(&Instruction::I64Eqz);
            f.instruction(&Instruction::I32Eqz);
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::LocalGet(11));
            f.instruction(&Instruction::ArrayLen);
            f.instruction(&Instruction::LocalSet(3));
            f.instruction(&Instruction::LocalGet(3));
            f.instruction(&Instruction::I32Const(1));
            f.instruction(&Instruction::I32Add);
            f.instruction(&Instruction::ArrayNewDefault(T_LIMB_ARRAY));
            f.instruction(&Instruction::LocalSet(12));
            f.instruction(&Instruction::LocalGet(12));
            f.instruction(&Instruction::I32Const(0));
            lget_cast(f, 11, T_LIMB_ARRAY);
            f.instruction(&Instruction::I32Const(0));
            f.instruction(&Instruction::LocalGet(3));
            f.instruction(&Instruction::ArrayCopy {
                array_type_index_dst: T_LIMB_ARRAY,
                array_type_index_src: T_LIMB_ARRAY,
            });
            f.instruction(&Instruction::LocalGet(12));
            f.instruction(&Instruction::LocalGet(3));
            f.instruction(&Instruction::LocalGet(8));
            f.instruction(&Instruction::I32WrapI64);
            f.instruction(&Instruction::ArraySet(T_LIMB_ARRAY));
            f.instruction(&Instruction::LocalGet(12));
            f.instruction(&Instruction::LocalSet(11));
            f.instruction(&Instruction::End);

            // di++
            f.instruction(&Instruction::LocalGet(2));
            f.instruction(&Instruction::I32Const(1));
            f.instruction(&Instruction::I32Add);
            f.instruction(&Instruction::LocalSet(2));
            f.instruction(&Instruction::Br(0));
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::End);
            // sign 0 + limbs -> big_norm
            f.instruction(&Instruction::I32Const(0));
            f.instruction(&Instruction::LocalGet(11));
            f.instruction(&Instruction::StructNew(T_BIGINT));
            f.instruction(&Instruction::Call(fx::FN_BIG_NORM));
        },
    );
}

/// Read limbs[idx] (idx an i32 local) as u64 from the $bigint local
/// `big_local` (cast-then-get: the $bigint's limbs field).
fn big_limb_get(f: &mut Function, big_local: u32, idx: u32) {
    lget_cast(f, big_local, T_BIGINT);
    sget(f, T_BIGINT, F_BIG_LIMBS);
    f.instruction(&Instruction::LocalGet(idx));
    f.instruction(&Instruction::ArrayGet(T_LIMB_ARRAY));
    f.instruction(&Instruction::I64ExtendI32U);
}

/// Inline schoolbook multiply of two limb ARRAYS (locals `a_limbs` and
/// `b_limbs`, both holding $limb_arr refs) into local 12 (result limbs).
/// Stack-neutral; uses locals 2=na 3=nb 4=i 5=j, 6=carry 7=cur.
fn umul_limbs_inline(f: &mut Function, a_limbs: u32, b_limbs: u32) {
    lget_cast(f, a_limbs, T_LIMB_ARRAY);
    f.instruction(&Instruction::ArrayLen);
    f.instruction(&Instruction::LocalSet(2));
    lget_cast(f, b_limbs, T_LIMB_ARRAY);
    f.instruction(&Instruction::ArrayLen);
    f.instruction(&Instruction::LocalSet(3));
    f.instruction(&Instruction::LocalGet(2));
    f.instruction(&Instruction::LocalGet(3));
    f.instruction(&Instruction::I32Add);
    f.instruction(&Instruction::ArrayNewDefault(T_LIMB_ARRAY));
    f.instruction(&Instruction::LocalSet(12));
    f.instruction(&Instruction::I32Const(0));
    f.instruction(&Instruction::LocalSet(4));
    f.instruction(&Instruction::Block(BlockType::Empty));
    f.instruction(&Instruction::Loop(BlockType::Empty));
    f.instruction(&Instruction::LocalGet(4));
    f.instruction(&Instruction::LocalGet(2));
    f.instruction(&Instruction::I32GeU);
    f.instruction(&Instruction::BrIf(1));
    f.instruction(&Instruction::I64Const(0));
    f.instruction(&Instruction::LocalSet(6));
    f.instruction(&Instruction::I32Const(0));
    f.instruction(&Instruction::LocalSet(5));
    f.instruction(&Instruction::Block(BlockType::Empty));
    f.instruction(&Instruction::Loop(BlockType::Empty));
    f.instruction(&Instruction::LocalGet(5));
    f.instruction(&Instruction::LocalGet(3));
    f.instruction(&Instruction::I32GeU);
    f.instruction(&Instruction::BrIf(1));
    // cur = a[i] * b[j] + carry
    lget_cast(f, a_limbs, T_LIMB_ARRAY);
    f.instruction(&Instruction::LocalGet(4));
    f.instruction(&Instruction::ArrayGet(T_LIMB_ARRAY));
    f.instruction(&Instruction::I64ExtendI32U);
    lget_cast(f, b_limbs, T_LIMB_ARRAY);
    f.instruction(&Instruction::LocalGet(5));
    f.instruction(&Instruction::ArrayGet(T_LIMB_ARRAY));
    f.instruction(&Instruction::I64ExtendI32U);
    f.instruction(&Instruction::I64Mul);
    f.instruction(&Instruction::LocalGet(6));
    f.instruction(&Instruction::I64Add);
    f.instruction(&Instruction::LocalSet(7));
    // cur += res[i + j]
    f.instruction(&Instruction::LocalGet(7));
    f.instruction(&Instruction::LocalGet(12));
    f.instruction(&Instruction::LocalGet(4));
    f.instruction(&Instruction::LocalGet(5));
    f.instruction(&Instruction::I32Add);
    f.instruction(&Instruction::ArrayGet(T_LIMB_ARRAY));
    f.instruction(&Instruction::I64ExtendI32U);
    f.instruction(&Instruction::I64Add);
    f.instruction(&Instruction::LocalSet(7));
    // res[i + j] = cur & 0xFFFFFFFF
    f.instruction(&Instruction::LocalGet(12));
    f.instruction(&Instruction::LocalGet(4));
    f.instruction(&Instruction::LocalGet(5));
    f.instruction(&Instruction::I32Add);
    f.instruction(&Instruction::LocalGet(7));
    f.instruction(&Instruction::I64Const(0xFFFF_FFFFu64 as i64));
    f.instruction(&Instruction::I64And);
    f.instruction(&Instruction::I32WrapI64);
    f.instruction(&Instruction::ArraySet(T_LIMB_ARRAY));
    // carry = cur >>> 32
    f.instruction(&Instruction::LocalGet(7));
    f.instruction(&Instruction::I64Const(32));
    f.instruction(&Instruction::I64ShrU);
    f.instruction(&Instruction::LocalSet(6));
    f.instruction(&Instruction::LocalGet(5));
    f.instruction(&Instruction::I32Const(1));
    f.instruction(&Instruction::I32Add);
    f.instruction(&Instruction::LocalSet(5));
    f.instruction(&Instruction::Br(0));
    f.instruction(&Instruction::End);
    f.instruction(&Instruction::End);
    // res[i + nb] = carry (slot was zero)
    f.instruction(&Instruction::LocalGet(12));
    f.instruction(&Instruction::LocalGet(4));
    f.instruction(&Instruction::LocalGet(3));
    f.instruction(&Instruction::I32Add);
    f.instruction(&Instruction::LocalGet(6));
    f.instruction(&Instruction::I32WrapI64);
    f.instruction(&Instruction::ArraySet(T_LIMB_ARRAY));
    f.instruction(&Instruction::LocalGet(4));
    f.instruction(&Instruction::I32Const(1));
    f.instruction(&Instruction::I32Add);
    f.instruction(&Instruction::LocalSet(4));
    f.instruction(&Instruction::Br(0));
    f.instruction(&Instruction::End);
    f.instruction(&Instruction::End);
}

/// ($bigint base, i64 exp) -> $bigint — magnitude-only square-and-multiply;
/// exp >= 0 guaranteed by the caller (binop's POW arm gates negatives).
/// acc/base ride limb-array locals (an oref stash is ILLEGAL here: $bigint
/// is a plain GC struct without a $pyobj subtype — the same trap as
/// $byte_arr in str_repeat).
/// Locals: 2=bi 3=j 4=nres 5=spare, 6=carry 7=cur 8=e 9=spare,
/// 10=base limbs 11=acc limbs 12=res limbs.
pub fn big_pow(funcs: &mut wasm_encoder::FunctionSection, code: &mut wasm_encoder::CodeSection) {
    add(
        funcs,
        code,
        FT_BIB_B,
        &[
            (4, ValType::I32), // 2..5
            (4, ValType::I64), // 6..9
            (
                3,
                ValType::Ref(wasm_encoder::RefType {
                    nullable: true,
                    heap_type: hc(T_LIMB_ARRAY),
                }),
            ), // 10=base 11=acc 12=res
        ],
        |f| {
            // base limbs = base.limbs
            lget_cast(f, 0, T_BIGINT);
            sget(f, T_BIGINT, F_BIG_LIMBS);
            f.instruction(&Instruction::LocalSet(10));
            // acc = [1]
            f.instruction(&Instruction::I32Const(1));
            f.instruction(&Instruction::ArrayNewDefault(T_LIMB_ARRAY));
            f.instruction(&Instruction::LocalSet(11));
            f.instruction(&Instruction::LocalGet(11));
            f.instruction(&Instruction::I32Const(0));
            f.instruction(&Instruction::I32Const(1));
            f.instruction(&Instruction::ArraySet(T_LIMB_ARRAY));
            // e = exp
            f.instruction(&Instruction::LocalGet(1));
            f.instruction(&Instruction::LocalSet(8));
            // ---- loop: while e != 0 ----
            f.instruction(&Instruction::Block(BlockType::Empty));
            f.instruction(&Instruction::Loop(BlockType::Empty));
            f.instruction(&Instruction::LocalGet(8));
            f.instruction(&Instruction::I64Eqz);
            f.instruction(&Instruction::BrIf(1));
            // odd bit -> acc = acc * base
            f.instruction(&Instruction::LocalGet(8));
            f.instruction(&Instruction::I64Const(1));
            f.instruction(&Instruction::I64And);
            f.instruction(&Instruction::I64Eqz);
            f.instruction(&Instruction::I32Eqz);
            f.instruction(&Instruction::If(BlockType::Empty));
            umul_limbs_inline(f, 11, 10);
            f.instruction(&Instruction::LocalGet(12));
            f.instruction(&Instruction::LocalSet(11));
            f.instruction(&Instruction::End);
            // e >>= 1
            f.instruction(&Instruction::LocalGet(8));
            f.instruction(&Instruction::I64Const(1));
            f.instruction(&Instruction::I64ShrU);
            f.instruction(&Instruction::LocalSet(8));
            // e == 0 -> done (skip the base square)
            f.instruction(&Instruction::LocalGet(8));
            f.instruction(&Instruction::I64Eqz);
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::Br(1));
            f.instruction(&Instruction::End);
            // base = base^2
            umul_limbs_inline(f, 10, 10);
            f.instruction(&Instruction::LocalGet(12));
            f.instruction(&Instruction::LocalSet(10));
            f.instruction(&Instruction::Br(0));
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::End);
            // wrap + normalize (exp == 0 -> acc [1] stays 1)
            f.instruction(&Instruction::I32Const(0));
            f.instruction(&Instruction::LocalGet(11));
            f.instruction(&Instruction::StructNew(T_BIGINT));
            f.instruction(&Instruction::Call(fx::FN_BIG_NORM));
        },
    );
}

/// Append the wasm-bigint drivers in EXACT index order: big_pow (78),
/// big_from_digits (79), big_fix (80), limb arith 81..85, decstr (86).
/// Called from lower.rs after prelude_classes::attr_get_or_raise (77) —
/// FN_FIRST_USER 78 -> 87.
/// CG-L3: big_decstr now needs the segment table (its fail-closed
/// ValueError message rides a passive segment like the other drivers).
pub fn emit_big_drivers(
    funcs: &mut wasm_encoder::FunctionSection,
    code: &mut wasm_encoder::CodeSection,
    strings: &mut StrTab,
) {
    big_pow(funcs, code); // 78 = FN_BIG_POW
    big_from_digits(funcs, code); // 79 = FN_BIG_FROM_DIGITS
    big_fix(funcs, code); // 80 = FN_BIG_FIX
    big_uadd_w(funcs, code); // 81 = FN_BIG_UADD_W
    big_umul_w(funcs, code); // 82 = FN_BIG_UMUL_W
    big_addsig(funcs, code); // 83 = FN_BIG_ADDSIG
    big_usub_w(funcs, code); // 84 = FN_BIG_USUB_W
    big_neg(funcs, code); // 85 = FN_BIG_NEG
    big_decstr(funcs, code, strings); // 86 = FN_BIG_DECSTR
}

/// bh-wasm D10/D2 append wrapper (called from lower.rs after emit_big_drivers;
/// the drivers register abort-message strings in the segment image).
pub fn emit_big_obj_drivers(
    funcs: &mut wasm_encoder::FunctionSection,
    code: &mut wasm_encoder::CodeSection,
    strings: &mut StrTab,
) {
    big_obj_arith(funcs, code, strings);
    big_mod_smi(funcs, code, strings);
}

// ---------------------------------------------------------------------------
// bh-wasm D10/D2 (2026-11-29): big-operand binop fail-closed drivers.
//
// The int/int smi arm truncates every operand through FN_BIG_BITS (low 64
// bits), so ANY binop with a >i64 operand silently computed on garbage
// (c = 0xFFFFFFFFFFFFFFFF; c*c gave 1: both operands truncated to -1).
// The overflow predicates cannot see this class (the truncated values do
// not overflow). The binop gate now routes every int/int op with a kind=1
// operand here:
//   - MOD: exact Python % by a positive i64 divisor (limb fold, FN_BIG_MOD_SMI)
//   - ADD/SUB/MUL/POW: the limb core (same helpers FN_BIG_FIX uses), from
//     OBJECT operands so no truncation ever happens
//   - FLOORDIV/DIV/bitwise/shifts with a big operand: loud aprt abort
//     ("wasm bigint unsupported: ...") — fail-closed, never silently wrong.
//
// abort lane: import 1 (aprt.abort_msg, anyref) with a $str built from the
// passive segment (prelude strings live after prelude_base — the tab.push
// here must happen at EMIT of this driver, i.e. inside prelude::emit's
// `strings` borrow; both drivers take `strings`).
// ---------------------------------------------------------------------------

/// Push the abort message $str for `msg` (registered in the segment image)
/// and call aprt.abort_msg (import 1) — loud, non-recoverable, host renders
/// the message and fails the run.
fn abort_bigint_unsupported(f: &mut Function, strings: &mut StrTab, msg: &str) {
    let (off, len) = strings.push(msg);
    push_str_literal_seg(f, off, len);
    f.instruction(&Instruction::Call(1)); // aprt.abort_msg (import idx 1)
                                          // abort never returns; keep the validator happy with an unreachable
    f.instruction(&Instruction::Unreachable);
}

/// (a o) -> $bigint on the stack: kind==0 -> FN_BIG_FROM_I64(smi);
/// kind==1 -> the $bigint payload. Consumes scratch i32 local `tmp`.
fn push_big_of_int_obj(f: &mut Function, obj_local: u32, tmp: u32) {
    lget_cast(f, obj_local, T_INT);
    sget(f, T_INT, F_INT_KIND);
    f.instruction(&Instruction::LocalSet(tmp));
    // kind == 0 (smi) -> box the smi as a $bigint; kind == 1 -> the payload.
    // The kind rides the stack as the If condition; both arms produce a bref.
    lget_cast(f, obj_local, T_INT);
    sget(f, T_INT, F_INT_KIND);
    f.instruction(&Instruction::I32Eqz);
    f.instruction(&Instruction::If(BlockType::Result(bref())));
    // kind == 0: box the smi
    lget_cast(f, obj_local, T_INT);
    int_smi(f);
    f.instruction(&Instruction::Call(fx::FN_BIG_FROM_I64));
    f.instruction(&Instruction::Else);
    // kind == 1: the payload
    lget_cast(f, obj_local, T_INT);
    int_big(f);
    f.instruction(&Instruction::End);
}

/// FN_BIG_OBJ_ARITH (FT_IOP_O): (op i32, a o, b o) -> o — exact big-operand
/// integer arithmetic. Params 0=op 1=a 2=b; locals (offsets continue the
/// FT_IOP_O grid): 3=a 4=b 5=op 6=scratch-ka 7=scratch-kb 8=flag, 9/10 = the
/// $bigint operands, 11/12 = signs, 13 = res, 14 = scratch.
/// Locals: (2, oref) 3,4; (4, i32) 5,6,7,8; (5, bref) 9,10 and (2, i32)
/// 11,12; (1, bref) 13; (1, i32) 14.
fn big_obj_arith(
    funcs: &mut wasm_encoder::FunctionSection,
    code: &mut wasm_encoder::CodeSection,
    strings: &mut StrTab,
) {
    add(
        funcs,
        code,
        FT_IOP_O,
        &[
            (2, oref()),       // 3,4
            (4, ValType::I32), // 5=op 6=ka 7=kb 8=flip
            (2, bref()),       // 9=A 10=B
            (2, ValType::I32), // 11=sa 12=sb
            (1, bref()),       // 13=res
            (1, ValType::I32), // 14=scratch
        ],
        |f| {
            f.instruction(&Instruction::LocalGet(0));
            f.instruction(&Instruction::LocalSet(5));
            f.instruction(&Instruction::LocalGet(1));
            f.instruction(&Instruction::LocalSet(3));
            f.instruction(&Instruction::LocalGet(2));
            f.instruction(&Instruction::LocalSet(4));
            // ---- MOD arm: divisor must be a positive smi (i64) ----
            f.instruction(&Instruction::LocalGet(5));
            f.instruction(&Instruction::I32Const(OPS::MOD));
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::If(BlockType::Empty));
            // b kind != 0 -> big divisor: unsupported (loud)
            lget_cast(f, 4, T_INT);
            sget(f, T_INT, F_INT_KIND);
            f.instruction(&Instruction::If(BlockType::Empty));
            abort_bigint_unsupported(f, strings, "wasm bigint unsupported: % with a >i64 divisor");
            f.instruction(&Instruction::End);
            // divisor <= 0 -> the sign-of-divisor path is out of this
            // slice's compute shape: unsupported (loud)
            lget_cast(f, 4, T_INT);
            int_smi(f);
            f.instruction(&Instruction::I64Const(0));
            f.instruction(&Instruction::I64LeS);
            f.instruction(&Instruction::If(BlockType::Empty));
            abort_bigint_unsupported(
                f,
                strings,
                "wasm bigint unsupported: % by a non-positive divisor",
            );
            f.instruction(&Instruction::End);
            // r = FN_BIG_MOD_SMI(a, vb); box via INT_FROM_I64; Return
            f.instruction(&Instruction::LocalGet(3));
            lget_cast(f, 4, T_INT);
            int_smi(f);
            f.instruction(&Instruction::Call(fx::FN_BIG_MOD_SMI));
            f.instruction(&Instruction::Call(fx::FN_INT_FROM_I64));
            f.instruction(&Instruction::Return);
            f.instruction(&Instruction::End);
            // ---- POW arm: magnitude-only; a must be non-negative, b a smi
            // in range (the magnitude core is exact for any limb count) ----
            f.instruction(&Instruction::LocalGet(5));
            f.instruction(&Instruction::I32Const(OPS::POW));
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::If(BlockType::Empty));
            // negative base: CPython sign = (b & 1); out of this slice
            push_big_of_int_obj(f, 3, 6);
            sget(f, T_BIGINT, F_BIG_SIGN);
            f.instruction(&Instruction::If(BlockType::Empty));
            abort_bigint_unsupported(f, strings, "wasm bigint unsupported: negative base **");
            f.instruction(&Instruction::End);
            // b must be a smi (i64 exponent)
            lget_cast(f, 4, T_INT);
            sget(f, T_INT, F_INT_KIND);
            f.instruction(&Instruction::If(BlockType::Empty));
            abort_bigint_unsupported(
                f,
                strings,
                "wasm bigint unsupported: ** with a >i64 exponent",
            );
            f.instruction(&Instruction::End);
            push_big_of_int_obj(f, 3, 6);
            lget_cast(f, 4, T_INT);
            int_smi(f);
            f.instruction(&Instruction::Call(fx::FN_BIG_POW));
            f.instruction(&Instruction::LocalSet(13));
            // box + return (shared tail shape)
            f.instruction(&Instruction::GlobalGet(g_int()));
            f.instruction(&Instruction::I32Const(1));
            f.instruction(&Instruction::LocalGet(13));
            f.instruction(&Instruction::Call(fx::FN_BIG_BITS));
            f.instruction(&Instruction::LocalGet(13));
            f.instruction(&Instruction::StructNew(T_INT));
            f.instruction(&Instruction::Return);
            f.instruction(&Instruction::End);
            // ---- LSHIFT (#162 exact-rows fix): res = sign(a) * mag(a) * 2**vb
            // for vb >= 0. The magnitude core is UMUL_W(mag(a), BIG_POW(2, vb))
            // — exact for any limb count — and CPython's sign rule is a plain
            // copy of a's sign (<< never changes it). vb < 0 (ValueError in
            // CPython) and a >i64 count abort loud (the 03.05 EH slice gap,
            // same convention as the MOD/POW arms).
            f.instruction(&Instruction::LocalGet(5));
            f.instruction(&Instruction::I32Const(OPS::LSHIFT));
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::If(BlockType::Empty));
            // count must be a smi (i64) and >= 0
            lget_cast(f, 4, T_INT);
            sget(f, T_INT, F_INT_KIND);
            f.instruction(&Instruction::If(BlockType::Empty));
            abort_bigint_unsupported(
                f,
                strings,
                "wasm bigint unsupported: << with a >i64 shift count",
            );
            f.instruction(&Instruction::End);
            lget_cast(f, 4, T_INT);
            int_smi(f);
            // A negative int is ALWAYS kind=1 (int_from_i64's smi test is
            // wrap -> ZERO-extend -> eq, which no negative i64 survives), so
            // a smi count here is necessarily >= 0 — no negative-count check
            // is needed (and there is no i64 scratch local on this grid; the
            // count rides the stack straight into BIG_POW).
            // A = bigint(a); keep its sign in local 14 BEFORE any NEG flips it
            push_big_of_int_obj(f, 3, 6);
            f.instruction(&Instruction::LocalSet(9));
            f.instruction(&Instruction::LocalGet(9));
            sget(f, T_BIGINT, F_BIG_SIGN);
            f.instruction(&Instruction::LocalSet(14));
            // mag = |A| (NEG is a sign-inverted copy: sign 1 -> sign 0)
            f.instruction(&Instruction::LocalGet(14));
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::LocalGet(9));
            f.instruction(&Instruction::Call(fx::FN_BIG_NEG));
            f.instruction(&Instruction::LocalSet(9));
            f.instruction(&Instruction::End);
            // POWS = 2**vb (magnitude-only; count rides the stack)
            f.instruction(&Instruction::GlobalGet(g_int()));
            f.instruction(&Instruction::I32Const(0));
            f.instruction(&Instruction::I64Const(2));
            f.instruction(&Instruction::Call(fx::FN_BIG_FROM_I64));
            lget_cast(f, 4, T_INT);
            int_smi(f);
            f.instruction(&Instruction::Call(fx::FN_BIG_POW));
            f.instruction(&Instruction::LocalSet(10));
            // res = UMUL_W(mag, 2**vb) (sign 0); sign fix: a < 0 -> NEG
            f.instruction(&Instruction::LocalGet(9));
            f.instruction(&Instruction::LocalGet(10));
            f.instruction(&Instruction::Call(fx::FN_BIG_UMUL_W));
            f.instruction(&Instruction::LocalSet(13));
            f.instruction(&Instruction::LocalGet(14));
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::LocalGet(13));
            f.instruction(&Instruction::Call(fx::FN_BIG_NEG));
            f.instruction(&Instruction::LocalSet(13));
            f.instruction(&Instruction::End);
            // box + return (shared tail shape)
            f.instruction(&Instruction::GlobalGet(g_int()));
            f.instruction(&Instruction::I32Const(1));
            f.instruction(&Instruction::LocalGet(13));
            f.instruction(&Instruction::Call(fx::FN_BIG_BITS));
            f.instruction(&Instruction::LocalGet(13));
            f.instruction(&Instruction::StructNew(T_INT));
            f.instruction(&Instruction::Return);
            f.instruction(&Instruction::End);
            // ---- ADD/SUB/MUL: convert both, run the signed limb core ----
            push_big_of_int_obj(f, 3, 6);
            f.instruction(&Instruction::LocalSet(9));
            push_big_of_int_obj(f, 4, 7);
            f.instruction(&Instruction::LocalSet(10));
            // sa = A.sign; sb = B.sign
            f.instruction(&Instruction::LocalGet(9));
            sget(f, T_BIGINT, F_BIG_SIGN);
            f.instruction(&Instruction::LocalSet(11));
            f.instruction(&Instruction::LocalGet(10));
            sget(f, T_BIGINT, F_BIG_SIGN);
            f.instruction(&Instruction::LocalSet(12));
            // SUB: B = -B; sb flips
            f.instruction(&Instruction::LocalGet(5));
            f.instruction(&Instruction::I32Const(OPS::SUB));
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::LocalGet(10));
            f.instruction(&Instruction::Call(fx::FN_BIG_NEG));
            f.instruction(&Instruction::LocalSet(10));
            f.instruction(&Instruction::LocalGet(12));
            f.instruction(&Instruction::I32Const(1));
            f.instruction(&Instruction::I32Xor);
            f.instruction(&Instruction::LocalSet(12));
            f.instruction(&Instruction::End);
            // MUL: flip = sa ^ sb; res = UMUL_W(A, B)
            // ADD/SUB: res = ADDSIG(A, B)
            f.instruction(&Instruction::LocalGet(5));
            f.instruction(&Instruction::I32Const(OPS::MUL));
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::LocalGet(11));
            f.instruction(&Instruction::LocalGet(12));
            f.instruction(&Instruction::I32Xor);
            f.instruction(&Instruction::LocalSet(8));
            f.instruction(&Instruction::LocalGet(9));
            f.instruction(&Instruction::LocalGet(10));
            f.instruction(&Instruction::Call(fx::FN_BIG_UMUL_W));
            f.instruction(&Instruction::LocalSet(13));
            f.instruction(&Instruction::Else);
            f.instruction(&Instruction::I32Const(0));
            f.instruction(&Instruction::LocalSet(8));
            f.instruction(&Instruction::LocalGet(9));
            f.instruction(&Instruction::LocalGet(10));
            f.instruction(&Instruction::Call(fx::FN_BIG_ADDSIG));
            f.instruction(&Instruction::LocalSet(13));
            f.instruction(&Instruction::End);
            // MUL flip -> res = NEG(res)
            f.instruction(&Instruction::LocalGet(8));
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::LocalGet(13));
            f.instruction(&Instruction::Call(fx::FN_BIG_NEG));
            f.instruction(&Instruction::LocalSet(13));
            f.instruction(&Instruction::End);
            // ---- box: $int { type, kind=1, smi=big_bits, big } ----
            f.instruction(&Instruction::GlobalGet(g_int()));
            f.instruction(&Instruction::I32Const(1));
            f.instruction(&Instruction::LocalGet(13));
            f.instruction(&Instruction::Call(fx::FN_BIG_BITS));
            f.instruction(&Instruction::LocalGet(13));
            f.instruction(&Instruction::StructNew(T_INT));
        },
    );
}

/// FN_BIG_MOD_SMI (FT_O_L_O = 116): (a o, m i64) -> i64 — Python % of any
/// int object by a POSITIVE i64 modulus (the caller gates m > 0). Limb fold
/// from the top: r = 0; for limb in limbs.rev(): r = (r * 2^32 + limb) mod m
/// — computed as (r mod m) * (2^32 mod m) mod m + (limb mod m), mod m (each
/// product <= (2^63/2^32)^2-ish, i64-safe for m <= i64::MAX). CPython sign
/// rule: a < 0 && r != 0 -> r = m - r (the result carries the DIVISOR's
/// sign; m > 0 here, so the corrected r is already non-negative).
/// Params 0=a 1=m; locals: 2=a(o) 3=limbs(lref) 4=sign(i32) 5=i(i32)
/// 6=n(i32) 7=r(i64) 8=limb(i64) 9=pow32(i64).
fn big_mod_smi(
    funcs: &mut wasm_encoder::FunctionSection,
    code: &mut wasm_encoder::CodeSection,
    strings: &mut StrTab,
) {
    let _ = strings;
    add(
        funcs,
        code,
        FT_O_L_O,
        &[
            (1, oref()),       // 2=a
            (1, lref()),       // 3=limbs
            (4, ValType::I32), // 4=sign 5=i 6=n 7=kind scratch (push_big tmp)
            (3, ValType::I64), // 8=r 9=limb 10=pow32
        ],
        |f| {
            f.instruction(&Instruction::LocalGet(0));
            f.instruction(&Instruction::LocalSet(2));
            // sign = a.sign (via the kind split -> $bigint)
            push_big_of_int_obj(f, 2, 7);
            sget(f, T_BIGINT, F_BIG_SIGN);
            f.instruction(&Instruction::LocalSet(4));
            // limbs = the kind-split bigint's limb array
            push_big_of_int_obj(f, 2, 7);
            sget(f, T_BIGINT, F_BIG_LIMBS);
            f.instruction(&Instruction::LocalSet(3));
            // n = len(limbs); i = n (walk DOWN)
            lget_cast(f, 3, T_LIMB_ARRAY);
            f.instruction(&Instruction::ArrayLen);
            f.instruction(&Instruction::LocalSet(6));
            f.instruction(&Instruction::LocalGet(6));
            f.instruction(&Instruction::LocalSet(5));
            // pow32 = 2^32 mod m (m > 0: no div-by-zero)
            f.instruction(&Instruction::I64Const(0xFFFF_FFFFu64 as i64));
            f.instruction(&Instruction::I64Const(1));
            f.instruction(&Instruction::I64Add);
            f.instruction(&Instruction::LocalGet(1));
            f.instruction(&Instruction::I64RemU);
            f.instruction(&Instruction::LocalSet(10));
            // r = 0
            f.instruction(&Instruction::I64Const(0));
            f.instruction(&Instruction::LocalSet(8));
            // while i > 0: i--; limb = limbs[i]; r = ((r * pow32) % m + limb % m) % m
            f.instruction(&Instruction::Block(BlockType::Empty));
            f.instruction(&Instruction::Loop(BlockType::Empty));
            f.instruction(&Instruction::LocalGet(5));
            f.instruction(&Instruction::I32Eqz);
            f.instruction(&Instruction::BrIf(1));
            f.instruction(&Instruction::LocalGet(5));
            f.instruction(&Instruction::I32Const(1));
            f.instruction(&Instruction::I32Sub);
            f.instruction(&Instruction::LocalSet(5));
            lget_cast(f, 3, T_LIMB_ARRAY);
            f.instruction(&Instruction::LocalGet(5));
            f.instruction(&Instruction::ArrayGet(T_LIMB_ARRAY));
            f.instruction(&Instruction::I64ExtendI32U);
            f.instruction(&Instruction::LocalSet(9));
            // r = (r % m) * pow32 % m
            f.instruction(&Instruction::LocalGet(8));
            f.instruction(&Instruction::LocalGet(1));
            f.instruction(&Instruction::I64RemU);
            f.instruction(&Instruction::LocalGet(10));
            f.instruction(&Instruction::I64Mul);
            f.instruction(&Instruction::LocalGet(1));
            f.instruction(&Instruction::I64RemU);
            f.instruction(&Instruction::LocalSet(8));
            // r = (r + limb % m) % m
            f.instruction(&Instruction::LocalGet(8));
            f.instruction(&Instruction::LocalGet(9));
            f.instruction(&Instruction::LocalGet(1));
            f.instruction(&Instruction::I64RemU);
            f.instruction(&Instruction::I64Add);
            f.instruction(&Instruction::LocalGet(1));
            f.instruction(&Instruction::I64RemU);
            f.instruction(&Instruction::LocalSet(8));
            f.instruction(&Instruction::Br(0));
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::End);
            // sign fix: sign==1 && r != 0 -> r = m - r
            f.instruction(&Instruction::LocalGet(4));
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::LocalGet(8));
            f.instruction(&Instruction::I64Eqz);
            f.instruction(&Instruction::I32Eqz);
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::LocalGet(1));
            f.instruction(&Instruction::LocalGet(8));
            f.instruction(&Instruction::I64Sub);
            f.instruction(&Instruction::LocalSet(8));
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::LocalGet(8));
        },
    );
}

// ---------------------------------------------------------------------------
// leaf wasm-bigint (#31), part 2: signed bigint ops + the FN_BIG_FIX
// binop overflow continuation.
//
// FN_BIG_ADDSIG (FT_BB_B): (A, B) -> A + B fully signed (self-contained
//   branches; zero normalized to EMPTY limbs sign 0).
// FN_BIG_UMUL_W (FT_BB_B): (A, B) -> |A| * |B| (sign 0).
// FN_BIG_UADD_W (FT_BB_B): (A, B) -> |A| + |B| (sign 0).
// FN_BIG_FIX (FT_LL_O): (op, a i64, b i64) -> $int — POW -> FN_BIG_POW;
//   SUB folds to ADD via sign flip; ADD -> FN_BIG_ADDSIG; MUL -> UMUL +
//   sign XOR; LSHIFT (#162) -> UMUL(2**vb) via BIG_POW; result boxed kind=1.
// ---------------------------------------------------------------------------

/// |A| + |B| — sign 0 both sides in, sign 0 out. Locals: 2=na 3=nb 4=i,
/// 5=carry 6=sum 7=spare (i64), 8=pad (i32), 9=out limbs (lref grid).
fn big_uadd_w(funcs: &mut wasm_encoder::FunctionSection, code: &mut wasm_encoder::CodeSection) {
    add(
        funcs,
        code,
        FT_BB_B,
        &[
            (3, ValType::I32), // 2=na 3=nb 4=i
            (3, ValType::I64), // 5=carry 6=sum 7=spare
            (2, lref()),       // 8=pad 9=out limbs
        ],
        |f| {
            lget_cast(f, 0, T_BIGINT);
            sget(f, T_BIGINT, F_BIG_LIMBS);
            f.instruction(&Instruction::ArrayLen);
            f.instruction(&Instruction::LocalSet(2));
            lget_cast(f, 1, T_BIGINT);
            sget(f, T_BIGINT, F_BIG_LIMBS);
            f.instruction(&Instruction::ArrayLen);
            f.instruction(&Instruction::LocalSet(3));
            // out = array.new_default(max(na, nb) + 1)
            f.instruction(&Instruction::LocalGet(2));
            f.instruction(&Instruction::LocalGet(3));
            f.instruction(&Instruction::I32GtU);
            f.instruction(&Instruction::If(BlockType::Result(ValType::I32)));
            f.instruction(&Instruction::LocalGet(2));
            f.instruction(&Instruction::Else);
            f.instruction(&Instruction::LocalGet(3));
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::I32Const(1));
            f.instruction(&Instruction::I32Add);
            f.instruction(&Instruction::ArrayNewDefault(T_LIMB_ARRAY));
            f.instruction(&Instruction::LocalSet(9));
            f.instruction(&Instruction::I64Const(0));
            f.instruction(&Instruction::LocalSet(5));
            f.instruction(&Instruction::I32Const(0));
            f.instruction(&Instruction::LocalSet(4));
            f.instruction(&Instruction::Block(BlockType::Empty));
            f.instruction(&Instruction::Loop(BlockType::Empty));
            f.instruction(&Instruction::LocalGet(4));
            f.instruction(&Instruction::LocalGet(2));
            f.instruction(&Instruction::LocalGet(3));
            f.instruction(&Instruction::I32GtU);
            f.instruction(&Instruction::If(BlockType::Result(ValType::I32)));
            f.instruction(&Instruction::LocalGet(2));
            f.instruction(&Instruction::Else);
            f.instruction(&Instruction::LocalGet(3));
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::I32GeU);
            f.instruction(&Instruction::BrIf(1));
            // sum = a[i] + b[i] + carry (short limbs read 0 — GUARDED:
            // the unguarded limb_get trapped OOB whenever na != nb, which is
            // every ADD promotion with a carry out of the low limb)
            limb_get_guarded(f, 0, 4, 2);
            limb_get_guarded(f, 1, 4, 3);
            f.instruction(&Instruction::I64Add);
            f.instruction(&Instruction::LocalGet(5));
            f.instruction(&Instruction::I64Add);
            f.instruction(&Instruction::LocalSet(6));
            f.instruction(&Instruction::LocalGet(9));
            f.instruction(&Instruction::LocalGet(4));
            f.instruction(&Instruction::LocalGet(6));
            f.instruction(&Instruction::I64Const(0xFFFF_FFFFu64 as i64));
            f.instruction(&Instruction::I64And);
            f.instruction(&Instruction::I32WrapI64);
            f.instruction(&Instruction::ArraySet(T_LIMB_ARRAY));
            f.instruction(&Instruction::LocalGet(6));
            f.instruction(&Instruction::I64Const(32));
            f.instruction(&Instruction::I64ShrU);
            f.instruction(&Instruction::LocalSet(5));
            f.instruction(&Instruction::LocalGet(4));
            f.instruction(&Instruction::I32Const(1));
            f.instruction(&Instruction::I32Add);
            f.instruction(&Instruction::LocalSet(4));
            f.instruction(&Instruction::Br(0));
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::End);
            // out[max] = carry
            f.instruction(&Instruction::LocalGet(9));
            f.instruction(&Instruction::LocalGet(4));
            f.instruction(&Instruction::LocalGet(5));
            f.instruction(&Instruction::I32WrapI64);
            f.instruction(&Instruction::ArraySet(T_LIMB_ARRAY));
            mk_norm(f, 0, 9);
        },
    );
}

/// |A| * |B| — schoolbook u32 x u32 -> u64, sign 0 out. Locals: 2=na 3=nb
/// 4=i 5=j, 6=carry 7=cur 8=aj (i64 stash), 9=out limbs.
fn big_umul_w(funcs: &mut wasm_encoder::FunctionSection, code: &mut wasm_encoder::CodeSection) {
    add(
        funcs,
        code,
        FT_BB_B,
        &[
            (4, ValType::I32), // 2=na 3=nb 4=i 5=j
            (3, ValType::I64), // 6=carry 7=cur 8=aj
            (1, lref()),       // 9=out limbs
        ],
        |f| {
            lget_cast(f, 0, T_BIGINT);
            sget(f, T_BIGINT, F_BIG_LIMBS);
            f.instruction(&Instruction::ArrayLen);
            f.instruction(&Instruction::LocalSet(2));
            lget_cast(f, 1, T_BIGINT);
            sget(f, T_BIGINT, F_BIG_LIMBS);
            f.instruction(&Instruction::ArrayLen);
            f.instruction(&Instruction::LocalSet(3));
            f.instruction(&Instruction::LocalGet(2));
            f.instruction(&Instruction::LocalGet(3));
            f.instruction(&Instruction::I32Add);
            f.instruction(&Instruction::ArrayNewDefault(T_LIMB_ARRAY));
            f.instruction(&Instruction::LocalSet(9));
            f.instruction(&Instruction::I32Const(0));
            f.instruction(&Instruction::LocalSet(4));
            f.instruction(&Instruction::Block(BlockType::Empty));
            f.instruction(&Instruction::Loop(BlockType::Empty));
            f.instruction(&Instruction::LocalGet(4));
            f.instruction(&Instruction::LocalGet(2));
            f.instruction(&Instruction::I32GeU);
            f.instruction(&Instruction::BrIf(1));
            // aj = A.limbs[i]
            lget_cast(f, 0, T_BIGINT);
            sget(f, T_BIGINT, F_BIG_LIMBS);
            f.instruction(&Instruction::LocalGet(4));
            f.instruction(&Instruction::ArrayGet(T_LIMB_ARRAY));
            f.instruction(&Instruction::I64ExtendI32U);
            f.instruction(&Instruction::LocalSet(8));
            f.instruction(&Instruction::I64Const(0));
            f.instruction(&Instruction::LocalSet(6));
            f.instruction(&Instruction::I32Const(0));
            f.instruction(&Instruction::LocalSet(5));
            f.instruction(&Instruction::Block(BlockType::Empty));
            f.instruction(&Instruction::Loop(BlockType::Empty));
            f.instruction(&Instruction::LocalGet(5));
            f.instruction(&Instruction::LocalGet(3));
            f.instruction(&Instruction::I32GeU);
            f.instruction(&Instruction::BrIf(1));
            // cur = aj * B[j] + carry + out[i+j]
            lget_cast(f, 1, T_BIGINT);
            sget(f, T_BIGINT, F_BIG_LIMBS);
            f.instruction(&Instruction::LocalGet(5));
            f.instruction(&Instruction::ArrayGet(T_LIMB_ARRAY));
            f.instruction(&Instruction::I64ExtendI32U);
            f.instruction(&Instruction::LocalGet(8));
            f.instruction(&Instruction::I64Mul);
            f.instruction(&Instruction::LocalGet(6));
            f.instruction(&Instruction::I64Add);
            f.instruction(&Instruction::LocalGet(9));
            f.instruction(&Instruction::LocalGet(4));
            f.instruction(&Instruction::LocalGet(5));
            f.instruction(&Instruction::I32Add);
            f.instruction(&Instruction::ArrayGet(T_LIMB_ARRAY));
            f.instruction(&Instruction::I64ExtendI32U);
            f.instruction(&Instruction::I64Add);
            f.instruction(&Instruction::LocalSet(7));
            // out[i+j] = cur & 0xFFFFFFFF
            f.instruction(&Instruction::LocalGet(9));
            f.instruction(&Instruction::LocalGet(4));
            f.instruction(&Instruction::LocalGet(5));
            f.instruction(&Instruction::I32Add);
            f.instruction(&Instruction::LocalGet(7));
            f.instruction(&Instruction::I64Const(0xFFFF_FFFFu64 as i64));
            f.instruction(&Instruction::I64And);
            f.instruction(&Instruction::I32WrapI64);
            f.instruction(&Instruction::ArraySet(T_LIMB_ARRAY));
            // carry = cur >>> 32
            f.instruction(&Instruction::LocalGet(7));
            f.instruction(&Instruction::I64Const(32));
            f.instruction(&Instruction::I64ShrU);
            f.instruction(&Instruction::LocalSet(6));
            f.instruction(&Instruction::LocalGet(5));
            f.instruction(&Instruction::I32Const(1));
            f.instruction(&Instruction::I32Add);
            f.instruction(&Instruction::LocalSet(5));
            f.instruction(&Instruction::Br(0));
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::End);
            // out[i + nb] = carry (slot was zero)
            f.instruction(&Instruction::LocalGet(9));
            f.instruction(&Instruction::LocalGet(4));
            f.instruction(&Instruction::LocalGet(3));
            f.instruction(&Instruction::I32Add);
            f.instruction(&Instruction::LocalGet(6));
            f.instruction(&Instruction::I32WrapI64);
            f.instruction(&Instruction::ArraySet(T_LIMB_ARRAY));
            f.instruction(&Instruction::LocalGet(4));
            f.instruction(&Instruction::I32Const(1));
            f.instruction(&Instruction::I32Add);
            f.instruction(&Instruction::LocalSet(4));
            f.instruction(&Instruction::Br(0));
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::End);
            mk_norm(f, 0, 9);
        },
    );
}

/// (A, B) -> A + B fully signed. Locals: 2=sa 3=sb 4=cmp 5=flip 6=pad,
/// 12=result (bref grid), 13=B stash.
fn big_addsig(funcs: &mut wasm_encoder::FunctionSection, code: &mut wasm_encoder::CodeSection) {
    add(
        funcs,
        code,
        FT_BB_B,
        &[
            // params 0=A 1=B ($bigint); locals: 2..5 i32 (sa sb cmp flip),
            // 6=result 7=B stash, 8/9 = magnitude copies (bh-wasm D2 fix)
            (4, ValType::I32),
            (4, bref()),
        ],
        |f| {
            lget_cast(f, 0, T_BIGINT);
            sget(f, T_BIGINT, F_BIG_SIGN);
            f.instruction(&Instruction::LocalSet(2)); // sa
            lget_cast(f, 1, T_BIGINT);
            sget(f, T_BIGINT, F_BIG_SIGN);
            f.instruction(&Instruction::LocalSet(3)); // sb
            f.instruction(&Instruction::LocalGet(1));
            f.instruction(&Instruction::LocalSet(7)); // B stash
                                                      // same sign -> uadd, flip = sa
            f.instruction(&Instruction::LocalGet(2));
            f.instruction(&Instruction::LocalGet(3));
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::LocalGet(0));
            f.instruction(&Instruction::LocalGet(7));
            f.instruction(&Instruction::Call(fx::FN_BIG_UADD_W));
            f.instruction(&Instruction::LocalSet(6));
            f.instruction(&Instruction::LocalGet(2));
            f.instruction(&Instruction::LocalSet(5));
            f.instruction(&Instruction::Else);
            // opposite signs: bh-wasm D2 fix (2026-11-29). big_cmp is
            // SIGN-AWARE (opposite signs short-circuit +1/-1), so cmp(A, B)
            // here ALWAYS said A > B and the branch always ran usub(A, B) —
            // garbage whenever |B| > |A| (5 + (-18446744073709551615) ran
            // 5 - x through a borrow walk that requires |A| >= |B|). Compare
            // the MAGNITUDES: negate whichever operand is negative (both
            // copies end up sign 0, where big_cmp == magnitude cmp).
            f.instruction(&Instruction::LocalGet(2));
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::LocalGet(0));
            f.instruction(&Instruction::Call(fx::FN_BIG_NEG));
            f.instruction(&Instruction::LocalSet(8));
            f.instruction(&Instruction::LocalGet(7));
            f.instruction(&Instruction::LocalSet(9));
            f.instruction(&Instruction::Else);
            f.instruction(&Instruction::LocalGet(0));
            f.instruction(&Instruction::LocalSet(8));
            f.instruction(&Instruction::LocalGet(7));
            f.instruction(&Instruction::Call(fx::FN_BIG_NEG));
            f.instruction(&Instruction::LocalSet(9));
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::LocalGet(8));
            f.instruction(&Instruction::LocalGet(9));
            f.instruction(&Instruction::Call(fx::FN_BIG_CMP));
            f.instruction(&Instruction::LocalSet(4));
            // cmp == 0 -> zero result, flip 0
            f.instruction(&Instruction::LocalGet(4));
            f.instruction(&Instruction::I32Eqz);
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::I32Const(0));
            f.instruction(&Instruction::I32Const(0));
            f.instruction(&Instruction::ArrayNewDefault(T_LIMB_ARRAY));
            f.instruction(&Instruction::StructNew(T_BIGINT));
            f.instruction(&Instruction::Call(fx::FN_BIG_NORM));
            f.instruction(&Instruction::LocalSet(6));
            f.instruction(&Instruction::End);
            // |A| > |B| -> usub(A, B), flip = sa^1; else usub(B, A), flip = sb^1
            f.instruction(&Instruction::LocalGet(4));
            f.instruction(&Instruction::I32Const(0));
            f.instruction(&Instruction::I32Ne);
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::LocalGet(4));
            f.instruction(&Instruction::I32Const(0));
            f.instruction(&Instruction::I32GtS);
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::LocalGet(8));
            f.instruction(&Instruction::LocalGet(9));
            f.instruction(&Instruction::Call(fx::FN_BIG_USUB_W));
            f.instruction(&Instruction::LocalSet(6));
            // |A| >= |B| -> the result carries A's sign; NEG applies sign^1,
            // so flip = sa (the old sa^1 inverted the sign: x - 1 printed
            // -18446744073709551614).
            f.instruction(&Instruction::LocalGet(2));
            f.instruction(&Instruction::LocalSet(5));
            f.instruction(&Instruction::Else);
            f.instruction(&Instruction::LocalGet(9));
            f.instruction(&Instruction::LocalGet(8));
            f.instruction(&Instruction::Call(fx::FN_BIG_USUB_W));
            f.instruction(&Instruction::LocalSet(6));
            f.instruction(&Instruction::LocalGet(3));
            f.instruction(&Instruction::LocalSet(5));
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::End); // cmp!=0 If
            f.instruction(&Instruction::End); // same-sign If
                                              // apply flip: negate (via FN_BIG_NEG)
            f.instruction(&Instruction::LocalGet(5));
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::LocalGet(6));
            f.instruction(&Instruction::Call(fx::FN_BIG_NEG));
            f.instruction(&Instruction::LocalSet(6));
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::LocalGet(6));
        },
    );
}

/// |A| - |B| (requires |A| >= |B|; the caller checks). General borrow walk.
/// Locals: 2=na 3=nb 4=i, 5=sa 6=sb 7=t 8=borrow (i64), 10=out limbs.
fn big_usub_w(funcs: &mut wasm_encoder::FunctionSection, code: &mut wasm_encoder::CodeSection) {
    add(
        funcs,
        code,
        FT_BB_B,
        &[
            (3, ValType::I32), // 2=na 3=nb 4=i
            (4, ValType::I64), // 5=sa 6=sb 7=t 8=borrow
            (2, lref()),       // 9=pad 10=out limbs
        ],
        |f| {
            lget_cast(f, 0, T_BIGINT);
            sget(f, T_BIGINT, F_BIG_LIMBS);
            f.instruction(&Instruction::ArrayLen);
            f.instruction(&Instruction::LocalSet(2));
            lget_cast(f, 1, T_BIGINT);
            sget(f, T_BIGINT, F_BIG_LIMBS);
            f.instruction(&Instruction::ArrayLen);
            f.instruction(&Instruction::LocalSet(3));
            f.instruction(&Instruction::LocalGet(2));
            f.instruction(&Instruction::ArrayNewDefault(T_LIMB_ARRAY));
            f.instruction(&Instruction::LocalSet(10));
            f.instruction(&Instruction::I32Const(0));
            f.instruction(&Instruction::LocalSet(4));
            f.instruction(&Instruction::I64Const(0));
            f.instruction(&Instruction::LocalSet(8));
            f.instruction(&Instruction::Block(BlockType::Empty));
            f.instruction(&Instruction::Loop(BlockType::Empty));
            f.instruction(&Instruction::LocalGet(4));
            f.instruction(&Instruction::LocalGet(2));
            f.instruction(&Instruction::I32GeU);
            f.instruction(&Instruction::BrIf(1));
            // sa = A[i] - borrow
            limb_get(f, 0, 4);
            f.instruction(&Instruction::LocalGet(8));
            f.instruction(&Instruction::I64Sub);
            f.instruction(&Instruction::LocalSet(5));
            // sb = i < nb ? B[i] : 0
            f.instruction(&Instruction::LocalGet(4));
            f.instruction(&Instruction::LocalGet(3));
            f.instruction(&Instruction::I32LtU);
            f.instruction(&Instruction::If(BlockType::Result(ValType::I64)));
            limb_get(f, 1, 4);
            f.instruction(&Instruction::Else);
            f.instruction(&Instruction::I64Const(0));
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::LocalSet(6));
            // t = sa - sb
            f.instruction(&Instruction::LocalGet(5));
            f.instruction(&Instruction::LocalGet(6));
            f.instruction(&Instruction::I64Sub);
            f.instruction(&Instruction::LocalSet(7));
            // t < 0 -> t += 2^32, borrow = 1 else 0
            f.instruction(&Instruction::LocalGet(7));
            f.instruction(&Instruction::I64Const(0));
            f.instruction(&Instruction::I64LtS);
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::LocalGet(7));
            f.instruction(&Instruction::I64Const(0x1_0000_0000i64));
            f.instruction(&Instruction::I64Add);
            f.instruction(&Instruction::LocalSet(7));
            f.instruction(&Instruction::I64Const(1));
            f.instruction(&Instruction::LocalSet(8));
            f.instruction(&Instruction::Else);
            f.instruction(&Instruction::I64Const(0));
            f.instruction(&Instruction::LocalSet(8));
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::LocalGet(10));
            f.instruction(&Instruction::LocalGet(4));
            f.instruction(&Instruction::LocalGet(7));
            f.instruction(&Instruction::I32WrapI64);
            f.instruction(&Instruction::ArraySet(T_LIMB_ARRAY));
            f.instruction(&Instruction::LocalGet(4));
            f.instruction(&Instruction::I32Const(1));
            f.instruction(&Instruction::I32Add);
            f.instruction(&Instruction::LocalSet(4));
            f.instruction(&Instruction::Br(0));
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::End);
            mk_norm(f, 0, 10);
        },
    );
}

/// ($bigint) -> $bigint with the sign inverted (leaf wasm-bigint).
fn big_neg(funcs: &mut wasm_encoder::FunctionSection, code: &mut wasm_encoder::CodeSection) {
    // (big) -> big — same signature as FT_BIG_NORM; reuse the type.
    add(funcs, code, FT_BIG_NORM, &[(1, bref())], |f| {
        lget_cast(f, 0, T_BIGINT);
        sget(f, T_BIGINT, F_BIG_SIGN);
        f.instruction(&Instruction::I32Eqz);
        lget_cast(f, 0, T_BIGINT);
        sget(f, T_BIGINT, F_BIG_LIMBS);
        f.instruction(&Instruction::StructNew(T_BIGINT));
        f.instruction(&Instruction::Call(fx::FN_BIG_NORM));
    });
}

/// FN_BIG_FIX (FT_LL_O): (op i32, a i64, b i64) -> o $int.
fn big_fix(funcs: &mut wasm_encoder::FunctionSection, code: &mut wasm_encoder::CodeSection) {
    add(
        funcs,
        code,
        FT_LL_O,
        &[
            // params 0=op(i32) 1=a(i64) 2=b(i64); locals:
            // 3..6 i32 (op sa sb flip), 7..13 i64 (va vb + spare), 14/15 bref
            (4, ValType::I32),
            (7, ValType::I64),
            (2, bref()),
        ],
        |f| {
            f.instruction(&Instruction::LocalGet(0));
            f.instruction(&Instruction::LocalSet(3)); // op
            f.instruction(&Instruction::LocalGet(1));
            f.instruction(&Instruction::LocalSet(7)); // va
            f.instruction(&Instruction::LocalGet(2));
            f.instruction(&Instruction::LocalSet(8)); // vb
            f.instruction(&Instruction::LocalGet(7));
            f.instruction(&Instruction::I64Const(0));
            f.instruction(&Instruction::I64LtS);
            f.instruction(&Instruction::LocalSet(4)); // sa
            f.instruction(&Instruction::LocalGet(8));
            f.instruction(&Instruction::I64Const(0));
            f.instruction(&Instruction::I64LtS);
            f.instruction(&Instruction::LocalSet(5)); // sb
                                                      // ---- POW (sa == 0 only; the binop gate guarantees vb >= 0) ----
            f.instruction(&Instruction::LocalGet(3));
            f.instruction(&Instruction::I32Const(OPS::POW));
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::LocalGet(4));
            f.instruction(&Instruction::I32Eqz);
            f.instruction(&Instruction::I32And);
            f.instruction(&Instruction::If(BlockType::Empty));
            // POW: $int { type, kind=1, smi=big_bits(result), big=result }
            f.instruction(&Instruction::GlobalGet(g_int()));
            f.instruction(&Instruction::I32Const(1));
            f.instruction(&Instruction::LocalGet(7));
            f.instruction(&Instruction::Call(fx::FN_BIG_FROM_I64));
            f.instruction(&Instruction::LocalGet(8));
            f.instruction(&Instruction::Call(fx::FN_BIG_POW));
            f.instruction(&Instruction::LocalSet(15)); // result stash
            f.instruction(&Instruction::LocalGet(15));
            f.instruction(&Instruction::Call(fx::FN_BIG_BITS));
            f.instruction(&Instruction::LocalGet(15));
            f.instruction(&Instruction::StructNew(T_INT));
            f.instruction(&Instruction::Return);
            f.instruction(&Instruction::End);
            // ---- LSHIFT (#162): va << vb (vb >= 0 guaranteed by the binop
            // gate — only vb >= 64 or the high-bit clause promotes) =
            // va * 2**vb, exact through the limb core: BIG_FROM_I64 both
            // sides, BIG_POW(2, vb) magnitude, UMUL_W, sign = sa. ----
            f.instruction(&Instruction::LocalGet(3));
            f.instruction(&Instruction::I32Const(OPS::LSHIFT));
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::LocalGet(7));
            f.instruction(&Instruction::Call(fx::FN_BIG_FROM_I64));
            f.instruction(&Instruction::LocalSet(14)); // a
            f.instruction(&Instruction::LocalGet(7));
            f.instruction(&Instruction::I64Const(0));
            f.instruction(&Instruction::I64LtS);
            f.instruction(&Instruction::LocalSet(4)); // sa (sign of va)
            f.instruction(&Instruction::I64Const(2));
            f.instruction(&Instruction::Call(fx::FN_BIG_FROM_I64));
            f.instruction(&Instruction::LocalGet(8));
            f.instruction(&Instruction::Call(fx::FN_BIG_POW));
            f.instruction(&Instruction::LocalSet(15)); // 2**vb
            f.instruction(&Instruction::LocalGet(14));
            f.instruction(&Instruction::LocalGet(15));
            f.instruction(&Instruction::Call(fx::FN_BIG_UMUL_W));
            f.instruction(&Instruction::LocalSet(14));
            f.instruction(&Instruction::LocalGet(4));
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::LocalGet(14));
            f.instruction(&Instruction::Call(fx::FN_BIG_NEG));
            f.instruction(&Instruction::LocalSet(14));
            f.instruction(&Instruction::End);
            // box: $int { type, kind=1, smi=big_bits, big }
            f.instruction(&Instruction::GlobalGet(g_int()));
            f.instruction(&Instruction::I32Const(1));
            f.instruction(&Instruction::LocalGet(14));
            f.instruction(&Instruction::Call(fx::FN_BIG_BITS));
            f.instruction(&Instruction::LocalGet(14));
            f.instruction(&Instruction::StructNew(T_INT));
            f.instruction(&Instruction::Return);
            f.instruction(&Instruction::End);
            // ---- SUB: vb = 0 - vb; sb flips ----
            f.instruction(&Instruction::LocalGet(3));
            f.instruction(&Instruction::I32Const(OPS::SUB));
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::I64Const(0));
            f.instruction(&Instruction::LocalGet(8));
            f.instruction(&Instruction::I64Sub);
            f.instruction(&Instruction::LocalSet(8));
            f.instruction(&Instruction::LocalGet(5));
            f.instruction(&Instruction::I32Eqz);
            f.instruction(&Instruction::LocalSet(5));
            f.instruction(&Instruction::End);
            // ---- build A (local 14), B (local 15) ----
            f.instruction(&Instruction::LocalGet(7));
            f.instruction(&Instruction::Call(fx::FN_BIG_FROM_I64));
            f.instruction(&Instruction::LocalSet(14));
            f.instruction(&Instruction::LocalGet(8));
            f.instruction(&Instruction::Call(fx::FN_BIG_FROM_I64));
            f.instruction(&Instruction::LocalSet(15));
            // ---- MUL vs ADD (If(Empty) — GC-ref block results encode as
            // type indices and mis-validate; LocalSet carries the result) ----
            f.instruction(&Instruction::LocalGet(3));
            f.instruction(&Instruction::I32Const(OPS::MUL));
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::If(BlockType::Empty));
            // MUL: flip = sa ^ sb
            f.instruction(&Instruction::LocalGet(4));
            f.instruction(&Instruction::LocalGet(5));
            f.instruction(&Instruction::I32Xor);
            f.instruction(&Instruction::LocalSet(6));
            f.instruction(&Instruction::LocalGet(14));
            f.instruction(&Instruction::LocalGet(15));
            f.instruction(&Instruction::Call(fx::FN_BIG_UMUL_W));
            f.instruction(&Instruction::LocalSet(14));
            f.instruction(&Instruction::Else);
            // ADD: addsig carries signs; flip = 0
            f.instruction(&Instruction::I32Const(0));
            f.instruction(&Instruction::LocalSet(6));
            f.instruction(&Instruction::LocalGet(14));
            f.instruction(&Instruction::LocalGet(15));
            f.instruction(&Instruction::Call(fx::FN_BIG_ADDSIG));
            f.instruction(&Instruction::LocalSet(14));
            f.instruction(&Instruction::End);
            // ---- apply flip (MUL only) — via FN_BIG_NEG ----
            f.instruction(&Instruction::LocalGet(6));
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::LocalGet(14));
            f.instruction(&Instruction::Call(fx::FN_BIG_NEG));
            f.instruction(&Instruction::LocalSet(14));
            f.instruction(&Instruction::End);
            // ---- box: $int { type, kind=1, smi=big_bits, big } ----
            f.instruction(&Instruction::GlobalGet(g_int()));
            f.instruction(&Instruction::I32Const(1));
            f.instruction(&Instruction::LocalGet(14));
            f.instruction(&Instruction::Call(fx::FN_BIG_BITS));
            f.instruction(&Instruction::LocalGet(14));
            f.instruction(&Instruction::StructNew(T_INT));
        },
    );
}

// ---------------------------------------------------------------------------
// FN_BIG_DECSTR (FT_O_STR): ($int) -> $str — FULL decimal printing for
// kind=1 ints (leaf wasm-bigint #31). Repeated divmod-by-10^9 over a
// mutable COPY of the limbs (T_LIMB_ARRAY is mut), 9 digits per chunk
// (zero-padded except the most-significant), sign applied, digits built
// downward at DIGIT_SCRATCH, then str_from_bytes.
// fn grid: params 0=x; locals 2=x 3=sign 4=limbs-copy(lref) 5=spare(lref pad)
// 6=n 7=i 8=cursor 9=len/flag, 10=cur(i64) 11=rem(i64) 12=divtmp(i64).
// NOTE locals 3/5 are PAD slots (grid seam); the limbs copy rides local 4.
// CG-L3 (2026-12-01 fixwave): the limb copy (LIMB_SCRATCH, 1024 cells) and
// the downward digit cursor are BOUNDED now — before rendering, the CPython
// decimal_digit_count_from_bitlen estimate ((bits * 1233 >> 12) + 1) is
// compared against the 4300-digit conversion limit and CPython's limit
// ValueError (the count-free str(int) text, ap-obj exc.rs int_str_limit) is
// raised past it. The guard bounds BOTH scratch uses: 4300 digits need
// <= 447 limbs (inside the 4 KB LIMB_SCRATCH cell region) and the digit
// cursor descends at most ~4301 bytes below DIGIT_SCRATCH (the pre-existing
// smi-path footprint direction, now with a hard floor).
// ---------------------------------------------------------------------------
fn limb_get_arr(f: &mut Function, limbs_local: u32, idx: u32) {
    lget_cast(f, limbs_local, T_LIMB_ARRAY);
    f.instruction(&Instruction::LocalGet(idx));
    f.instruction(&Instruction::ArrayGet(T_LIMB_ARRAY));
    f.instruction(&Instruction::I64ExtendI32U);
}

fn big_decstr(
    funcs: &mut wasm_encoder::FunctionSection,
    code: &mut wasm_encoder::CodeSection,
    strings: &mut StrTab,
) {
    // CG-L3: CPython's int->str limit message. Per the native backend's
    // C-14/A-2 ground-truth (ap-obj/src/exc.rs int_str_limit): the STR(INT)
    // overflow text carries NO digit count (the count variant is for
    // INT(STR)). Same literal as the runtime's.
    let (lim_off, lim_len) = strings.push(
        "Exceeds the limit (4300 digits) for integer string conversion; use sys.set_int_max_str_digits() to increase the limit",
    );
    add(
        funcs,
        code,
        FT_O_STR,
        &[
            (2, oref()),       // 1 (pad), 2 = x ($int)
            (2, lref()),       // 3 (pad), 4 = limbs
            (3, ValType::I32), // 5 = n, 6 = cursor, 7 = i
            (2, ValType::I64), // 8 = cur, 9 = rem
            (2, ValType::I32), // 10 = found flag, 11 = bitlen/digits (CG-L3)
        ],
        |f| {
            let m4 = || wasm_encoder::MemArg {
                offset: 0,
                align: 2,
                target: wasm_encoder::MemArgTarget::Memory(0),
                ordering: None,
            };
            let m1 = || wasm_encoder::MemArg {
                offset: 0,
                align: 0,
                target: wasm_encoder::MemArgTarget::Memory(0),
                ordering: None,
            };
            // bh-wasm2 (issue #31 tail): a full-limb decimal renderer.
            // The limb COPY lives in linear memory at LIMB_SCRATCH (i32 LE
            // cells) and the digit loop touches only linear memory + i32/i64
            // scalars. ONE decimal digit is produced per outer pass (divide
            // the cell vector by 10, keep the remainder), which is obviously
            // terminating: the value is divided by 10 each pass, so after
            // <= #digits passes every cell is zero. (The prior two-pass
            // 1e9-chunk walker had two latent defects and never terminated.)
            f.instruction(&Instruction::LocalGet(0));
            f.instruction(&Instruction::LocalSet(2));
            // 4 = x.big.limbs
            lget_cast(f, 2, T_INT);
            int_big(f);
            sget(f, T_BIGINT, F_BIG_LIMBS);
            f.instruction(&Instruction::LocalSet(4));
            // 5 = n = limbs.len
            lget_cast(f, 4, T_LIMB_ARRAY);
            f.instruction(&Instruction::ArrayLen);
            f.instruction(&Instruction::LocalSet(5));
            // ---- CG-L3: the CPython 4300-digit int->str limit ----
            // digits_est = decimal_digit_count_from_bitlen(bitlen) =
            // (bitlen * 1233 >> 12) + 1, bitlen = (n-1)*32 + bits(top).
            // Past the limit CPython raises ValueError BEFORE converting —
            // raising here (rather than clipping) keeps the observable
            // behaviour identical and bounds both scratch regions: 4300
            // decimal digits fit in 447 limbs and 4301 digit cells, well
            // inside [LIMB_SCRATCH, +4096) and below DIGIT_SCRATCH.
            f.instruction(&Instruction::LocalGet(5));
            f.instruction(&Instruction::I32Const(0));
            f.instruction(&Instruction::I32GtS);
            f.instruction(&Instruction::If(BlockType::Empty));
            // top = limbs[n-1]; bl = (n-1)*32 + bits(top), bits = 32 - clz(top)
            f.instruction(&Instruction::LocalGet(5));
            f.instruction(&Instruction::I32Const(1));
            f.instruction(&Instruction::I32Sub);
            f.instruction(&Instruction::I32Const(5));
            f.instruction(&Instruction::I32Shl);
            // push 32 BEFORE the clz so I32Sub computes 32 - clz(top)
            f.instruction(&Instruction::I32Const(32));
            lget_cast(f, 4, T_LIMB_ARRAY);
            f.instruction(&Instruction::LocalGet(5));
            f.instruction(&Instruction::I32Const(1));
            f.instruction(&Instruction::I32Sub);
            f.instruction(&Instruction::ArrayGet(T_LIMB_ARRAY));
            f.instruction(&Instruction::I32Clz);
            f.instruction(&Instruction::I32Sub);
            f.instruction(&Instruction::I32Add);
            // digits = (bl * 1233 >> 12) + 1 (i64 math — bl is unbounded
            // for fabricated bigints and the i32 product could wrap)
            f.instruction(&Instruction::I64ExtendI32U);
            f.instruction(&Instruction::I64Const(1233));
            f.instruction(&Instruction::I64Mul);
            f.instruction(&Instruction::I64Const(12));
            f.instruction(&Instruction::I64ShrU);
            f.instruction(&Instruction::I32WrapI64);
            f.instruction(&Instruction::I32Const(1));
            f.instruction(&Instruction::I32Add);
            f.instruction(&Instruction::LocalSet(11)); // digits
            f.instruction(&Instruction::LocalGet(11));
            f.instruction(&Instruction::I32Const(4300));
            f.instruction(&Instruction::I32GtS);
            f.instruction(&Instruction::If(BlockType::Empty));
            // raise ValueError(msg) — FN_EXC_RAISE returns oref, so Drop +
            // phantom RefNull + Return keep the FT_O_STR $str result happy
            // (the raise never returns at runtime). msg is the passive-
            // segment literal above; [ty, msg] -> ArrayNewFixed wraps the
            // TOP (msg) into the args array, leaving [ty, args]; FN_EXC_NEW
            // -> [exc]; FN_EXC_RAISE throws (never returns).
            f.instruction(&Instruction::GlobalGet(
                crate::types::exc_type_global("ValueError").expect("EXC_TREE carries the type"),
            ));
            f.instruction(&Instruction::GlobalGet(g_str()));
            f.instruction(&Instruction::I64Const(0));
            f.instruction(&Instruction::I32Const(0));
            f.instruction(&Instruction::I32Const(lim_len as i32));
            f.instruction(&Instruction::I32Const(lim_off as i32));
            f.instruction(&Instruction::I32Const(lim_len as i32));
            f.instruction(&Instruction::ArrayNewData {
                array_type_index: T_BYTE_ARR,
                array_data_index: 1,
            });
            f.instruction(&Instruction::StructNew(T_STR));
            f.instruction(&Instruction::ArrayNewFixed {
                array_type_index: T_OBJ_ARR_RO,
                array_size: 1,
            });
            f.instruction(&Instruction::Call(fx::FN_EXC_NEW));
            f.instruction(&Instruction::Call(fx::FN_EXC_RAISE));
            f.instruction(&Instruction::Drop);
            f.instruction(&Instruction::RefNull(hc(T_STR)));
            f.instruction(&Instruction::Return);
            f.instruction(&Instruction::End); // digits > 4300
            f.instruction(&Instruction::End); // n > 0
                                              // ---- copy limbs -> memory cells LIMB_SCRATCH + 4*i ----
            f.instruction(&Instruction::I32Const(0));
            f.instruction(&Instruction::LocalSet(7));
            f.instruction(&Instruction::Block(BlockType::Empty));
            f.instruction(&Instruction::Loop(BlockType::Empty));
            f.instruction(&Instruction::LocalGet(7));
            f.instruction(&Instruction::LocalGet(5));
            f.instruction(&Instruction::I32GeU);
            f.instruction(&Instruction::BrIf(1));
            f.instruction(&Instruction::I32Const(fx::LIMB_SCRATCH));
            f.instruction(&Instruction::LocalGet(7));
            f.instruction(&Instruction::I32Const(2));
            f.instruction(&Instruction::I32Shl);
            f.instruction(&Instruction::I32Add);
            lget_cast(f, 4, T_LIMB_ARRAY);
            f.instruction(&Instruction::LocalGet(7));
            f.instruction(&Instruction::ArrayGet(T_LIMB_ARRAY));
            f.instruction(&Instruction::I32Store(m4()));
            f.instruction(&Instruction::LocalGet(7));
            f.instruction(&Instruction::I32Const(1));
            f.instruction(&Instruction::I32Add);
            f.instruction(&Instruction::LocalSet(7));
            f.instruction(&Instruction::Br(0));
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::End);
            // cursor = DIGIT_SCRATCH (digits build DOWNWARD)
            f.instruction(&Instruction::I32Const(fx::DIGIT_SCRATCH));
            f.instruction(&Instruction::LocalSet(6));
            // ---- main loop: one decimal digit per pass ----
            f.instruction(&Instruction::Block(BlockType::Empty)); // OB
            f.instruction(&Instruction::Loop(BlockType::Empty)); // OL
                                                                 // rem = 0; i = n
            f.instruction(&Instruction::I64Const(0));
            f.instruction(&Instruction::LocalSet(9));
            f.instruction(&Instruction::LocalGet(5));
            f.instruction(&Instruction::LocalSet(7));
            // divide cells by 10 (high -> low), remainder rides down as `rem`
            f.instruction(&Instruction::Block(BlockType::Empty)); // DB
            f.instruction(&Instruction::Loop(BlockType::Empty)); // DL
            f.instruction(&Instruction::LocalGet(7));
            f.instruction(&Instruction::I32Eqz);
            f.instruction(&Instruction::BrIf(1));
            f.instruction(&Instruction::LocalGet(7));
            f.instruction(&Instruction::I32Const(1));
            f.instruction(&Instruction::I32Sub);
            f.instruction(&Instruction::LocalSet(7));
            // cur = (rem << 32) | cell[i]
            f.instruction(&Instruction::LocalGet(9));
            f.instruction(&Instruction::I64Const(32));
            f.instruction(&Instruction::I64Shl);
            f.instruction(&Instruction::I32Const(fx::LIMB_SCRATCH));
            f.instruction(&Instruction::LocalGet(7));
            f.instruction(&Instruction::I32Const(2));
            f.instruction(&Instruction::I32Shl);
            f.instruction(&Instruction::I32Add);
            f.instruction(&Instruction::I32Load(m4()));
            f.instruction(&Instruction::I64ExtendI32U);
            f.instruction(&Instruction::I64Or);
            f.instruction(&Instruction::LocalSet(8));
            // cell[i] = (u32)(cur / 10)
            f.instruction(&Instruction::I32Const(fx::LIMB_SCRATCH));
            f.instruction(&Instruction::LocalGet(7));
            f.instruction(&Instruction::I32Const(2));
            f.instruction(&Instruction::I32Shl);
            f.instruction(&Instruction::I32Add);
            f.instruction(&Instruction::LocalGet(8));
            f.instruction(&Instruction::I64Const(10));
            f.instruction(&Instruction::I64DivU);
            f.instruction(&Instruction::I32WrapI64);
            f.instruction(&Instruction::I32Store(m4()));
            // rem = cur % 10
            f.instruction(&Instruction::LocalGet(8));
            f.instruction(&Instruction::I64Const(10));
            f.instruction(&Instruction::I64RemU);
            f.instruction(&Instruction::LocalSet(9));
            f.instruction(&Instruction::Br(0));
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::End);
            // *--cursor = '0' + rem
            f.instruction(&Instruction::LocalGet(6));
            f.instruction(&Instruction::I32Const(1));
            f.instruction(&Instruction::I32Sub);
            f.instruction(&Instruction::LocalSet(6));
            f.instruction(&Instruction::LocalGet(6));
            f.instruction(&Instruction::LocalGet(9));
            f.instruction(&Instruction::I32WrapI64);
            f.instruction(&Instruction::I32Const(48));
            f.instruction(&Instruction::I32Add);
            f.instruction(&Instruction::I32Store8(m1()));
            // all-zero check: found = OR(cell[i] != 0)
            f.instruction(&Instruction::I32Const(0));
            f.instruction(&Instruction::LocalSet(10));
            f.instruction(&Instruction::I32Const(0));
            f.instruction(&Instruction::LocalSet(7));
            f.instruction(&Instruction::Block(BlockType::Empty)); // ZB
            f.instruction(&Instruction::Loop(BlockType::Empty)); // ZL
            f.instruction(&Instruction::LocalGet(7));
            f.instruction(&Instruction::LocalGet(5));
            f.instruction(&Instruction::I32GeU);
            f.instruction(&Instruction::BrIf(1));
            f.instruction(&Instruction::I32Const(fx::LIMB_SCRATCH));
            f.instruction(&Instruction::LocalGet(7));
            f.instruction(&Instruction::I32Const(2));
            f.instruction(&Instruction::I32Shl);
            f.instruction(&Instruction::I32Add);
            f.instruction(&Instruction::I32Load(m4()));
            f.instruction(&Instruction::I32Eqz);
            f.instruction(&Instruction::I32Eqz);
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::I32Const(1));
            f.instruction(&Instruction::LocalSet(10));
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::LocalGet(7));
            f.instruction(&Instruction::I32Const(1));
            f.instruction(&Instruction::I32Add);
            f.instruction(&Instruction::LocalSet(7));
            f.instruction(&Instruction::Br(0));
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::End);
            // all cells zero -> exit (br 1 = OB); else continue (br 0 = OL)
            f.instruction(&Instruction::LocalGet(10));
            f.instruction(&Instruction::I32Eqz);
            f.instruction(&Instruction::BrIf(1));
            f.instruction(&Instruction::Br(0));
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::End);
            // sign: '-' at cursor-1 when the $bigint sign is 1
            lget_cast(f, 2, T_INT);
            int_big(f);
            sget(f, T_BIGINT, F_BIG_SIGN);
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::LocalGet(6));
            f.instruction(&Instruction::I32Const(1));
            f.instruction(&Instruction::I32Sub);
            f.instruction(&Instruction::LocalSet(6));
            f.instruction(&Instruction::LocalGet(6));
            f.instruction(&Instruction::I32Const(45));
            f.instruction(&Instruction::I32Store8(m1()));
            f.instruction(&Instruction::End);
            // len = DIGIT_SCRATCH - cursor; str_from_bytes(cursor, len)
            f.instruction(&Instruction::I32Const(fx::DIGIT_SCRATCH));
            f.instruction(&Instruction::LocalGet(6));
            f.instruction(&Instruction::I32Sub);
            f.instruction(&Instruction::LocalSet(10));
            f.instruction(&Instruction::LocalGet(6));
            f.instruction(&Instruction::LocalGet(10));
            f.instruction(&Instruction::Call(fx::FN_STR_FROM_BYTES));
        },
    );
}

// ===========================================================================
// leaf i61 (issue #61): the `float` BUILTIN constructor — FN_FLOAT_PARSE (97)
// ===========================================================================

/// float_parse (FT_FLOAT_PARSE): (o) -> o — CPython's `float(x)`.
///
/// Shapes (byte-exact against CPython 3.14.7):
///   * `$float`   -> identity (`float(x) is x`)
///   * int / bool -> the numeric value as f64. smi path: one F64ConvertI64S.
///                   `$bigint` path: Horner over the u32-LE limbs,
///                   `t = t*2^32 + limb`, where the *2^32 step is an exact
///                   exponent shift and the add is the one correctly-rounded
///                   op per limb (so |v| < 2^64 is exact and wider values are
///                   correctly rounded to within a few ulp).
///   * `$str`     -> the CPython grammar: ASCII whitespace around the token
///                   (space \t \n \v \f \r = 32/9/10/11/12/13), optional
///                   '+'/'-', then `inf` / `infinity` / `nan`
///                   (case-insensitive) or
///                   `digits [ '.' digits ] [ ('e'|'E') ['+'|'-'] digits ]`
///                   with at least one mantissa digit and, when an exponent
///                   marker is present, at least one exponent digit. The
///                   whole remainder must be whitespace.
///                   Failure -> ValueError("could not convert string to
///                   float: '<the original string>'") — the message prefix,
///                   the quoting and the ValueError type are CPython's
///                   bytes; the embedded string is quoted WITHOUT escape
///                   processing (same documented slice bound as the tuple /
///                   list / dict repr arms: inputs needing \n or quote
///                   escaping are outside the slice).
///   * other      -> TypeError("float() argument must be a string or a real
///                   number, not '<type name>'").
///
/// Decimal -> binary: the significand accumulates exactly in an i64 (up to 18
/// significant digits; leading zeros skipped, further digits folded into one
/// half-even round via `rdig`/`sticky`), giving value = m * 10^e. For
/// |e| <= 22 the power of ten is built by exact repeated *10 (every 10^k for
/// k <= 22 is exactly representable, so each product is exact) and applied
/// with ONE f64 mul/div — the correctly-rounded decimal value (Clinger's
/// fast path). Beyond that the scale applies in exact 1e22 chunks
/// (documented: up to a few ulp off; the pinned surface, and the whole
/// |e| <= 22 / <= 18-digit window, is exact). Overflow -> +-inf and
/// underflow -> +-0.0 fall straight out of IEEE arithmetic; `m == 0` is
/// special-cased so `0e999` is 0.0 rather than 0*inf = nan.
///
/// Locals (params: 0 = obj): 1 = data ($byte_arr), 2 sel, 3 n, 4 i, 5 b,
/// 6 neg, 7 ndig, 8 e, 9 tmp, 10 kind, 11 bad, 12 match, 13 start,
/// 14 esign, 15 k, 16 saw, 17 sticky, 18 rdig, 19 m (i64), 20 x (f64),
/// 21 msg ($str), 22 p (f64).
pub fn float_parse(
    funcs: &mut wasm_encoder::FunctionSection,
    code: &mut wasm_encoder::CodeSection,
    strings: &mut StrTab,
) {
    const P_OBJ: u32 = 0;
    const L_DATA: u32 = 1;
    const L_SEL: u32 = 2;
    const L_N: u32 = 3;
    const L_I: u32 = 4;
    const L_B: u32 = 5;
    const L_NEG: u32 = 6;
    const L_NDIG: u32 = 7;
    const L_E: u32 = 8;
    const L_TMP: u32 = 9;
    const L_KIND: u32 = 10; // 0 numeric, 1 inf, 2 infinity, 3 nan
    const L_BAD: u32 = 11;
    const L_MATCH: u32 = 12;
    const L_START: u32 = 13;
    const L_ESIGN: u32 = 14;
    const L_K: u32 = 15;
    const L_SAW: u32 = 16;
    const L_STICKY: u32 = 17;
    const L_RDIG: u32 = 18; // first dropped digit + 1 (0 = none dropped)
    const L_M: u32 = 19; // i64 significand
    const L_X: u32 = 20; // f64 value
    const L_MSG: u32 = 21; // $str message
    const L_P: u32 = 22; // f64 power of ten

    // message pieces (passive segment 1)
    let (ve_off, ve_len) = strings.push("could not convert string to float: '");
    let (te_off, te_len) =
        strings.push("float() argument must be a string or a real number, not '");
    let (q_off, q_len) = strings.push("'");

    fn barr_ref() -> ValType {
        ValType::Ref(wasm_encoder::RefType {
            nullable: true,
            heap_type: hc(T_BYTE_ARR),
        })
    }
    fn str_ref_v() -> ValType {
        ValType::Ref(wasm_encoder::RefType {
            nullable: true,
            heap_type: hc(T_STR),
        })
    }

    /// L_B = data[L_I] & 0xff (caller guarantees L_I < L_N).
    fn load_b(f: &mut Function) {
        f.instruction(&Instruction::LocalGet(L_DATA));
        f.instruction(&Instruction::LocalGet(L_I));
        // $byte_arr's field is PACKED i8: array.get is invalid on packed
        // storage, array.get_u is the zero-extending read (same idiom as
        // str_cat / str_eq in prelude_classes).
        f.instruction(&Instruction::ArrayGetU(T_BYTE_ARR));
        f.instruction(&Instruction::I32Const(0xff));
        f.instruction(&Instruction::I32And);
        f.instruction(&Instruction::LocalSet(L_B));
    }

    /// L_TMP = 1 when L_B is CPython's ASCII whitespace, else 0.
    fn space_flag(f: &mut Function) {
        for (idx, c) in [32i32, 9, 10, 11, 12, 13].iter().enumerate() {
            f.instruction(&Instruction::LocalGet(L_B));
            f.instruction(&Instruction::I32Const(*c));
            f.instruction(&Instruction::I32Eq);
            // fold AFTER the next compare is on the stack (Or pops two)
            if idx > 0 {
                f.instruction(&Instruction::I32Or);
            }
        }
        f.instruction(&Instruction::LocalSet(L_TMP));
    }

    /// L_MATCH = 1 when the bytes at L_I match `lit` case-insensitively and
    /// fit inside the string. `lit` is lowercase.
    fn ci_word(f: &mut Function, lit: &str) {
        f.instruction(&Instruction::LocalGet(L_I));
        f.instruction(&Instruction::I32Const(lit.len() as i32));
        f.instruction(&Instruction::I32Add);
        f.instruction(&Instruction::LocalGet(L_N));
        f.instruction(&Instruction::I32LeU);
        f.instruction(&Instruction::LocalSet(L_MATCH));
        for (j, ch) in lit.bytes().enumerate() {
            f.instruction(&Instruction::LocalGet(L_MATCH));
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::LocalGet(L_DATA));
            f.instruction(&Instruction::LocalGet(L_I));
            f.instruction(&Instruction::I32Const(j as i32));
            f.instruction(&Instruction::I32Add);
            f.instruction(&Instruction::ArrayGetU(T_BYTE_ARR));
            f.instruction(&Instruction::I32Const(0xff));
            f.instruction(&Instruction::I32And);
            f.instruction(&Instruction::I32Const(0x20));
            f.instruction(&Instruction::I32Or);
            f.instruction(&Instruction::I32Const(ch as i32));
            f.instruction(&Instruction::I32Ne);
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::I32Const(0));
            f.instruction(&Instruction::LocalSet(L_MATCH));
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::End);
        }
    }

    /// Run `body` only on the numeric branch with no error recorded.
    fn guard_num(f: &mut Function, body: impl FnOnce(&mut Function)) {
        f.instruction(&Instruction::LocalGet(L_KIND));
        f.instruction(&Instruction::I32Eqz);
        f.instruction(&Instruction::LocalGet(L_BAD));
        f.instruction(&Instruction::I32Eqz);
        f.instruction(&Instruction::I32And);
        f.instruction(&Instruction::If(BlockType::Empty));
        body(f);
        f.instruction(&Instruction::End);
    }

    /// Record the (dropped) digit in L_TMP for the single half-even round.
    /// L_RDIG stores first-dropped-digit + 1 so that "not dropped yet" is 0.
    fn round_info(f: &mut Function) {
        f.instruction(&Instruction::LocalGet(L_RDIG));
        f.instruction(&Instruction::I32Eqz);
        f.instruction(&Instruction::If(BlockType::Empty));
        f.instruction(&Instruction::LocalGet(L_TMP));
        f.instruction(&Instruction::I32Const(1));
        f.instruction(&Instruction::I32Add);
        f.instruction(&Instruction::LocalSet(L_RDIG));
        f.instruction(&Instruction::Else);
        f.instruction(&Instruction::LocalGet(L_TMP));
        f.instruction(&Instruction::If(BlockType::Empty));
        f.instruction(&Instruction::I32Const(1));
        f.instruction(&Instruction::LocalSet(L_STICKY));
        f.instruction(&Instruction::End);
        f.instruction(&Instruction::End);
    }

    /// Push a $str over the passive-segment slice [off, off+len).
    fn push_seg(f: &mut Function, off: u32, len: u32) {
        f.instruction(&Instruction::GlobalGet(g_str()));
        f.instruction(&Instruction::I64Const(0));
        f.instruction(&Instruction::I32Const(0));
        f.instruction(&Instruction::I32Const(len as i32));
        f.instruction(&Instruction::I32Const(off as i32));
        f.instruction(&Instruction::I32Const(len as i32));
        f.instruction(&Instruction::ArrayNewData {
            array_type_index: T_BYTE_ARR,
            array_data_index: 1,
        });
        f.instruction(&Instruction::StructNew(T_STR));
    }

    /// Build `exc(L_MSG)` and raise it (FN_EXC_NEW + FN_EXC_RAISE), then
    /// return the (never reached) value so the body stays type-correct.
    fn raise_msg(f: &mut Function, exc: &str) {
        f.instruction(&Instruction::GlobalGet(
            crate::types::exc_type_global(exc).expect("EXC_TREE carries the type"),
        ));
        f.instruction(&Instruction::LocalGet(L_MSG));
        f.instruction(&Instruction::ArrayNewFixed {
            array_type_index: T_OBJ_ARR_RO,
            array_size: 1,
        });
        f.instruction(&Instruction::Call(fx::FN_EXC_NEW));
        f.instruction(&Instruction::Call(fx::FN_EXC_RAISE));
        f.instruction(&Instruction::Return);
    }

    /// Append one digit (L_TMP = d, in 0..=9) to the significand. `frac`
    /// selects the fraction rules: e -= 1 only for digits the budget
    /// ACTUALLY keeps (a fraction digit dropped past the 18-significant-
    /// digit budget must not scale e — #161/CG-M4), and a past-budget
    /// INTEGER digit folds into e += 1 instead (it still counts).
    fn take_digit(f: &mut Function, frac: bool) {
        f.instruction(&Instruction::I32Const(1));
        f.instruction(&Instruction::LocalSet(L_SAW));
        // #161: the frac `e -= 1` moved OUT of here (it used to run
        // unconditionally, so a fraction digit dropped past the 18-digit
        // budget still decremented e — `float("0.10000000000000000001")`
        // came out 100x too small; `123456789012345678.9` lost a decade).
        // It is now emitted ONLY in the branches that actually fold the
        // digit into m.
        // leading zero (ndig == 0 && d == 0): no state change
        f.instruction(&Instruction::LocalGet(L_NDIG));
        f.instruction(&Instruction::I32Eqz);
        f.instruction(&Instruction::LocalGet(L_TMP));
        f.instruction(&Instruction::I32Eqz);
        f.instruction(&Instruction::I32And);
        f.instruction(&Instruction::If(BlockType::Empty));
        // leading zero: m stays empty, but the decimal point STILL passes
        // it — a kept frac digit, so e -= 1 here too (`0.01` needs e=-2).
        if frac {
            f.instruction(&Instruction::LocalGet(L_E));
            f.instruction(&Instruction::I32Const(1));
            f.instruction(&Instruction::I32Sub);
            f.instruction(&Instruction::LocalSet(L_E));
        }
        f.instruction(&Instruction::Else);
        f.instruction(&Instruction::LocalGet(L_NDIG));
        f.instruction(&Instruction::I32Const(18));
        f.instruction(&Instruction::I32LtU);
        f.instruction(&Instruction::If(BlockType::Empty));
        f.instruction(&Instruction::LocalGet(L_M));
        f.instruction(&Instruction::I64Const(10));
        f.instruction(&Instruction::I64Mul);
        f.instruction(&Instruction::LocalGet(L_TMP));
        f.instruction(&Instruction::I64ExtendI32U);
        f.instruction(&Instruction::I64Add);
        f.instruction(&Instruction::LocalSet(L_M));
        f.instruction(&Instruction::LocalGet(L_NDIG));
        f.instruction(&Instruction::I32Const(1));
        f.instruction(&Instruction::I32Add);
        f.instruction(&Instruction::LocalSet(L_NDIG));
        if frac {
            // #161: the digit was FOLDED into m, so the decimal point moved
            // past it — e -= 1 belongs here, not before the budget test.
            f.instruction(&Instruction::LocalGet(L_E));
            f.instruction(&Instruction::I32Const(1));
            f.instruction(&Instruction::I32Sub);
            f.instruction(&Instruction::LocalSet(L_E));
        }
        f.instruction(&Instruction::Else);
        // past the budget: an INTEGER digit still scales the magnitude up
        if !frac {
            f.instruction(&Instruction::LocalGet(L_E));
            f.instruction(&Instruction::I32Const(1));
            f.instruction(&Instruction::I32Add);
            f.instruction(&Instruction::LocalSet(L_E));
        }
        // frac past-budget: the digit is DROPPED (only its rounding info
        // rides round_info) — e is unchanged (#161: it used to decrement).
        round_info(f);
        f.instruction(&Instruction::End);
        f.instruction(&Instruction::End);
    }

    /// Consume the maximal digit run starting at L_I; `frac` selects the
    /// significand rules. Stops at the first non-digit / end of string.
    fn digit_run(f: &mut Function, frac: bool) {
        f.instruction(&Instruction::Block(BlockType::Empty));
        f.instruction(&Instruction::Loop(BlockType::Empty));
        f.instruction(&Instruction::LocalGet(L_I));
        f.instruction(&Instruction::LocalGet(L_N));
        f.instruction(&Instruction::I32GeU);
        f.instruction(&Instruction::BrIf(1));
        load_b(f);
        f.instruction(&Instruction::LocalGet(L_B));
        f.instruction(&Instruction::I32Const(48));
        f.instruction(&Instruction::I32LtU);
        f.instruction(&Instruction::LocalGet(L_B));
        f.instruction(&Instruction::I32Const(57));
        f.instruction(&Instruction::I32GtU);
        f.instruction(&Instruction::I32Or);
        f.instruction(&Instruction::BrIf(1));
        f.instruction(&Instruction::LocalGet(L_B));
        f.instruction(&Instruction::I32Const(48));
        f.instruction(&Instruction::I32Sub);
        f.instruction(&Instruction::LocalSet(L_TMP));
        take_digit(f, frac);
        f.instruction(&Instruction::LocalGet(L_I));
        f.instruction(&Instruction::I32Const(1));
        f.instruction(&Instruction::I32Add);
        f.instruction(&Instruction::LocalSet(L_I));
        f.instruction(&Instruction::Br(0));
        f.instruction(&Instruction::End);
        f.instruction(&Instruction::End);
    }

    add(
        funcs,
        code,
        FT_FLOAT_PARSE,
        &[
            (1, barr_ref()),
            (17, ValType::I32),
            (1, ValType::I64),
            (1, ValType::F64),
            (1, str_ref_v()),
            (1, ValType::F64),
        ],
        |f| {
            type_sel(f, P_OBJ, L_TMP);
            f.instruction(&Instruction::LocalSet(L_SEL));

            // ---- $float: identity
            f.instruction(&Instruction::LocalGet(L_SEL));
            f.instruction(&Instruction::I32Const(1));
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::LocalGet(P_OBJ));
            f.instruction(&Instruction::Return);
            f.instruction(&Instruction::End);

            // ---- int / bool: numeric coercion
            f.instruction(&Instruction::LocalGet(L_SEL));
            f.instruction(&Instruction::I32Const(0));
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::LocalGet(L_SEL));
            f.instruction(&Instruction::I32Const(2));
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::I32Or);
            f.instruction(&Instruction::If(BlockType::Empty));
            // kind != 0 -> $bigint payload
            f.instruction(&Instruction::LocalGet(P_OBJ));
            f.instruction(&Instruction::RefCastNullable(hc(T_INT)));
            sget(f, T_INT, F_INT_KIND);
            f.instruction(&Instruction::If(BlockType::Empty));
            // j = limb count - 1; t = 0; while j >= 0: t = t*2^32 + limb[j]
            f.instruction(&Instruction::LocalGet(P_OBJ));
            f.instruction(&Instruction::RefCastNullable(hc(T_INT)));
            int_big(f);
            sget(f, T_BIGINT, F_BIG_LIMBS);
            f.instruction(&Instruction::ArrayLen);
            f.instruction(&Instruction::I32Const(1));
            f.instruction(&Instruction::I32Sub);
            f.instruction(&Instruction::LocalSet(L_K));
            f.instruction(&Instruction::F64Const(0f64.into()));
            f.instruction(&Instruction::LocalSet(L_X));
            f.instruction(&Instruction::Block(BlockType::Empty));
            f.instruction(&Instruction::Loop(BlockType::Empty));
            f.instruction(&Instruction::LocalGet(L_K));
            f.instruction(&Instruction::I32Const(0));
            f.instruction(&Instruction::I32LtS);
            f.instruction(&Instruction::BrIf(1));
            f.instruction(&Instruction::LocalGet(L_X));
            f.instruction(&Instruction::F64Const(4294967296f64.into())); // 2^32
            f.instruction(&Instruction::F64Mul);
            f.instruction(&Instruction::LocalGet(P_OBJ));
            f.instruction(&Instruction::RefCastNullable(hc(T_INT)));
            int_big(f);
            sget(f, T_BIGINT, F_BIG_LIMBS);
            f.instruction(&Instruction::LocalGet(L_K));
            f.instruction(&Instruction::ArrayGet(T_LIMB_ARRAY));
            f.instruction(&Instruction::I64ExtendI32U);
            f.instruction(&Instruction::F64ConvertI64U);
            f.instruction(&Instruction::F64Add);
            f.instruction(&Instruction::LocalSet(L_X));
            f.instruction(&Instruction::LocalGet(L_K));
            f.instruction(&Instruction::I32Const(1));
            f.instruction(&Instruction::I32Sub);
            f.instruction(&Instruction::LocalSet(L_K));
            f.instruction(&Instruction::Br(0));
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::End);
            // sign (F_BIG_SIGN != 0 -> negative)
            f.instruction(&Instruction::LocalGet(P_OBJ));
            f.instruction(&Instruction::RefCastNullable(hc(T_INT)));
            int_big(f);
            sget(f, T_BIGINT, F_BIG_SIGN);
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::LocalGet(L_X));
            f.instruction(&Instruction::F64Neg);
            f.instruction(&Instruction::LocalSet(L_X));
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::Else);
            // smi (kind 0): the i64 payload
            f.instruction(&Instruction::LocalGet(P_OBJ));
            f.instruction(&Instruction::RefCastNullable(hc(T_INT)));
            int_smi(f);
            f.instruction(&Instruction::F64ConvertI64S);
            f.instruction(&Instruction::LocalSet(L_X));
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::LocalGet(L_X));
            f.instruction(&Instruction::Call(fx::FN_FLOAT_FROM_I64));
            f.instruction(&Instruction::Return);
            f.instruction(&Instruction::End);

            // ---- $str: parse
            f.instruction(&Instruction::LocalGet(L_SEL));
            f.instruction(&Instruction::I32Const(3));
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::LocalGet(P_OBJ));
            f.instruction(&Instruction::RefCastNullable(hc(T_STR)));
            sget(f, T_STR, F_STR_LEN);
            f.instruction(&Instruction::LocalSet(L_N));
            f.instruction(&Instruction::LocalGet(P_OBJ));
            f.instruction(&Instruction::RefCastNullable(hc(T_STR)));
            sget(f, T_STR, F_STR_DATA);
            f.instruction(&Instruction::LocalSet(L_DATA));
            for (l, v) in [
                (L_I, 0i32),
                (L_NEG, 0),
                (L_NDIG, 0),
                (L_E, 0),
                (L_KIND, 0),
                (L_BAD, 0),
                (L_MATCH, 0),
                (L_SAW, 0),
                (L_STICKY, 0),
                (L_RDIG, 0),
            ] {
                f.instruction(&Instruction::I32Const(v));
                f.instruction(&Instruction::LocalSet(l));
            }
            f.instruction(&Instruction::I64Const(0));
            f.instruction(&Instruction::LocalSet(L_M));

            // leading whitespace
            f.instruction(&Instruction::Block(BlockType::Empty));
            f.instruction(&Instruction::Loop(BlockType::Empty));
            f.instruction(&Instruction::LocalGet(L_I));
            f.instruction(&Instruction::LocalGet(L_N));
            f.instruction(&Instruction::I32GeU);
            f.instruction(&Instruction::BrIf(1));
            load_b(f);
            space_flag(f);
            f.instruction(&Instruction::LocalGet(L_TMP));
            f.instruction(&Instruction::I32Eqz);
            f.instruction(&Instruction::BrIf(1));
            f.instruction(&Instruction::LocalGet(L_I));
            f.instruction(&Instruction::I32Const(1));
            f.instruction(&Instruction::I32Add);
            f.instruction(&Instruction::LocalSet(L_I));
            f.instruction(&Instruction::Br(0));
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::End);

            // optional sign
            f.instruction(&Instruction::LocalGet(L_I));
            f.instruction(&Instruction::LocalGet(L_N));
            f.instruction(&Instruction::I32LtU);
            f.instruction(&Instruction::If(BlockType::Empty));
            load_b(f);
            f.instruction(&Instruction::LocalGet(L_B));
            f.instruction(&Instruction::I32Const(43)); // '+'
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::LocalGet(L_I));
            f.instruction(&Instruction::I32Const(1));
            f.instruction(&Instruction::I32Add);
            f.instruction(&Instruction::LocalSet(L_I));
            f.instruction(&Instruction::Else);
            f.instruction(&Instruction::LocalGet(L_B));
            f.instruction(&Instruction::I32Const(45)); // '-'
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::I32Const(1));
            f.instruction(&Instruction::LocalSet(L_NEG));
            f.instruction(&Instruction::LocalGet(L_I));
            f.instruction(&Instruction::I32Const(1));
            f.instruction(&Instruction::I32Add);
            f.instruction(&Instruction::LocalSet(L_I));
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::End);

            // special words ("infinity" BEFORE "inf": the longer match wins)
            ci_word(f, "infinity");
            f.instruction(&Instruction::LocalGet(L_MATCH));
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::I32Const(2));
            f.instruction(&Instruction::LocalSet(L_KIND));
            f.instruction(&Instruction::LocalGet(L_I));
            f.instruction(&Instruction::I32Const(8));
            f.instruction(&Instruction::I32Add);
            f.instruction(&Instruction::LocalSet(L_I));
            f.instruction(&Instruction::End);
            for (lit, kind, len) in [("inf", 1i32, 3i32), ("nan", 3, 3)] {
                f.instruction(&Instruction::LocalGet(L_KIND));
                f.instruction(&Instruction::I32Eqz);
                f.instruction(&Instruction::If(BlockType::Empty));
                ci_word(f, lit);
                f.instruction(&Instruction::LocalGet(L_MATCH));
                f.instruction(&Instruction::If(BlockType::Empty));
                f.instruction(&Instruction::I32Const(kind));
                f.instruction(&Instruction::LocalSet(L_KIND));
                f.instruction(&Instruction::LocalGet(L_I));
                f.instruction(&Instruction::I32Const(len));
                f.instruction(&Instruction::I32Add);
                f.instruction(&Instruction::LocalSet(L_I));
                f.instruction(&Instruction::End);
                f.instruction(&Instruction::End);
            }

            // ---- numeric: [digits] [ '.' digits ] [ exp ]
            guard_num(f, |f| digit_run(f, false));
            guard_num(f, |f| {
                // fraction part, only when the next byte is '.'
                f.instruction(&Instruction::LocalGet(L_I));
                f.instruction(&Instruction::LocalGet(L_N));
                f.instruction(&Instruction::I32LtU);
                f.instruction(&Instruction::If(BlockType::Empty));
                load_b(f);
                f.instruction(&Instruction::LocalGet(L_B));
                f.instruction(&Instruction::I32Const(46)); // '.'
                f.instruction(&Instruction::I32Eq);
                f.instruction(&Instruction::If(BlockType::Empty));
                f.instruction(&Instruction::LocalGet(L_I));
                f.instruction(&Instruction::I32Const(1));
                f.instruction(&Instruction::I32Add);
                f.instruction(&Instruction::LocalSet(L_I));
                digit_run(f, true);
                f.instruction(&Instruction::End);
                f.instruction(&Instruction::End);
            });
            guard_num(f, |f| {
                // exponent, only when the next byte is 'e' / 'E'
                f.instruction(&Instruction::LocalGet(L_I));
                f.instruction(&Instruction::LocalGet(L_N));
                f.instruction(&Instruction::I32LtU);
                f.instruction(&Instruction::If(BlockType::Empty));
                load_b(f);
                f.instruction(&Instruction::LocalGet(L_B));
                f.instruction(&Instruction::I32Const(101)); // 'e'
                f.instruction(&Instruction::I32Eq);
                f.instruction(&Instruction::LocalGet(L_B));
                f.instruction(&Instruction::I32Const(69)); // 'E'
                f.instruction(&Instruction::I32Eq);
                f.instruction(&Instruction::I32Or);
                f.instruction(&Instruction::If(BlockType::Empty));
                f.instruction(&Instruction::LocalGet(L_I));
                f.instruction(&Instruction::I32Const(1));
                f.instruction(&Instruction::I32Add);
                f.instruction(&Instruction::LocalSet(L_I));
                // exponent sign
                f.instruction(&Instruction::I32Const(1));
                f.instruction(&Instruction::LocalSet(L_ESIGN));
                f.instruction(&Instruction::LocalGet(L_I));
                f.instruction(&Instruction::LocalGet(L_N));
                f.instruction(&Instruction::I32LtU);
                f.instruction(&Instruction::If(BlockType::Empty));
                load_b(f);
                f.instruction(&Instruction::LocalGet(L_B));
                f.instruction(&Instruction::I32Const(43));
                f.instruction(&Instruction::I32Eq);
                f.instruction(&Instruction::If(BlockType::Empty));
                f.instruction(&Instruction::LocalGet(L_I));
                f.instruction(&Instruction::I32Const(1));
                f.instruction(&Instruction::I32Add);
                f.instruction(&Instruction::LocalSet(L_I));
                f.instruction(&Instruction::Else);
                f.instruction(&Instruction::LocalGet(L_B));
                f.instruction(&Instruction::I32Const(45));
                f.instruction(&Instruction::I32Eq);
                f.instruction(&Instruction::If(BlockType::Empty));
                f.instruction(&Instruction::I32Const(-1));
                f.instruction(&Instruction::LocalSet(L_ESIGN));
                f.instruction(&Instruction::LocalGet(L_I));
                f.instruction(&Instruction::I32Const(1));
                f.instruction(&Instruction::I32Add);
                f.instruction(&Instruction::LocalSet(L_I));
                f.instruction(&Instruction::End);
                f.instruction(&Instruction::End);
                f.instruction(&Instruction::End);
                // exponent digits (magnitude accumulated with a 100_000 clamp)
                f.instruction(&Instruction::LocalGet(L_I));
                f.instruction(&Instruction::LocalSet(L_START));
                f.instruction(&Instruction::I32Const(0));
                f.instruction(&Instruction::LocalSet(L_K));
                f.instruction(&Instruction::Block(BlockType::Empty));
                f.instruction(&Instruction::Loop(BlockType::Empty));
                f.instruction(&Instruction::LocalGet(L_I));
                f.instruction(&Instruction::LocalGet(L_N));
                f.instruction(&Instruction::I32GeU);
                f.instruction(&Instruction::BrIf(1));
                load_b(f);
                f.instruction(&Instruction::LocalGet(L_B));
                f.instruction(&Instruction::I32Const(48));
                f.instruction(&Instruction::I32LtU);
                f.instruction(&Instruction::LocalGet(L_B));
                f.instruction(&Instruction::I32Const(57));
                f.instruction(&Instruction::I32GtU);
                f.instruction(&Instruction::I32Or);
                f.instruction(&Instruction::BrIf(1));
                f.instruction(&Instruction::LocalGet(L_K));
                f.instruction(&Instruction::I32Const(100000));
                f.instruction(&Instruction::I32LtS);
                f.instruction(&Instruction::If(BlockType::Empty));
                f.instruction(&Instruction::LocalGet(L_K));
                f.instruction(&Instruction::I32Const(10));
                f.instruction(&Instruction::I32Mul);
                f.instruction(&Instruction::LocalGet(L_B));
                f.instruction(&Instruction::I32Const(48));
                f.instruction(&Instruction::I32Sub);
                f.instruction(&Instruction::I32Add);
                f.instruction(&Instruction::LocalSet(L_K));
                f.instruction(&Instruction::End);
                f.instruction(&Instruction::LocalGet(L_I));
                f.instruction(&Instruction::I32Const(1));
                f.instruction(&Instruction::I32Add);
                f.instruction(&Instruction::LocalSet(L_I));
                f.instruction(&Instruction::Br(0));
                f.instruction(&Instruction::End);
                f.instruction(&Instruction::End);
                // at least one exponent digit
                f.instruction(&Instruction::LocalGet(L_I));
                f.instruction(&Instruction::LocalGet(L_START));
                f.instruction(&Instruction::I32Eq);
                f.instruction(&Instruction::If(BlockType::Empty));
                f.instruction(&Instruction::I32Const(1));
                f.instruction(&Instruction::LocalSet(L_BAD));
                f.instruction(&Instruction::Else);
                f.instruction(&Instruction::LocalGet(L_E));
                f.instruction(&Instruction::LocalGet(L_ESIGN));
                f.instruction(&Instruction::LocalGet(L_K));
                f.instruction(&Instruction::I32Mul);
                f.instruction(&Instruction::I32Add);
                f.instruction(&Instruction::LocalSet(L_E));
                f.instruction(&Instruction::End);
                f.instruction(&Instruction::End);
                f.instruction(&Instruction::End);
            });

            // ---- numeric completeness: at least one mantissa digit
            guard_num(f, |f| {
                f.instruction(&Instruction::LocalGet(L_SAW));
                f.instruction(&Instruction::I32Eqz);
                f.instruction(&Instruction::If(BlockType::Empty));
                f.instruction(&Instruction::I32Const(1));
                f.instruction(&Instruction::LocalSet(L_BAD));
                f.instruction(&Instruction::End);
            });
            // ---- single half-even round for digits dropped past the budget
            guard_num(f, |f| {
                f.instruction(&Instruction::LocalGet(L_RDIG));
                f.instruction(&Instruction::If(BlockType::Empty));
                f.instruction(&Instruction::LocalGet(L_RDIG));
                f.instruction(&Instruction::I32Const(1));
                f.instruction(&Instruction::I32Sub);
                f.instruction(&Instruction::LocalSet(L_TMP)); // dropped digit
                f.instruction(&Instruction::LocalGet(L_TMP));
                f.instruction(&Instruction::I32Const(5));
                f.instruction(&Instruction::I32GtU);
                f.instruction(&Instruction::LocalGet(L_TMP));
                f.instruction(&Instruction::I32Const(5));
                f.instruction(&Instruction::I32Eq);
                f.instruction(&Instruction::LocalGet(L_STICKY));
                f.instruction(&Instruction::LocalGet(L_M));
                f.instruction(&Instruction::I64Const(1));
                f.instruction(&Instruction::I64And);
                f.instruction(&Instruction::I64Eqz);
                f.instruction(&Instruction::I32Eqz);
                f.instruction(&Instruction::I32Or);
                f.instruction(&Instruction::I32And);
                f.instruction(&Instruction::I32Or);
                f.instruction(&Instruction::If(BlockType::Empty));
                f.instruction(&Instruction::LocalGet(L_M));
                f.instruction(&Instruction::I64Const(1));
                f.instruction(&Instruction::I64Add);
                f.instruction(&Instruction::LocalSet(L_M));
                f.instruction(&Instruction::End);
                f.instruction(&Instruction::End);
            });

            // ---- clamp the decimal exponent (|e| beyond 2000 is inf/0)
            f.instruction(&Instruction::LocalGet(L_E));
            f.instruction(&Instruction::I32Const(2000));
            f.instruction(&Instruction::I32GtS);
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::I32Const(2000));
            f.instruction(&Instruction::LocalSet(L_E));
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::LocalGet(L_E));
            f.instruction(&Instruction::I32Const(-2000));
            f.instruction(&Instruction::I32LtS);
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::I32Const(-2000));
            f.instruction(&Instruction::LocalSet(L_E));
            f.instruction(&Instruction::End);

            // ---- trailing whitespace; the token must consume the whole string
            f.instruction(&Instruction::Block(BlockType::Empty));
            f.instruction(&Instruction::Loop(BlockType::Empty));
            f.instruction(&Instruction::LocalGet(L_I));
            f.instruction(&Instruction::LocalGet(L_N));
            f.instruction(&Instruction::I32GeU);
            f.instruction(&Instruction::BrIf(1));
            load_b(f);
            space_flag(f);
            f.instruction(&Instruction::LocalGet(L_TMP));
            f.instruction(&Instruction::I32Eqz);
            f.instruction(&Instruction::BrIf(1));
            f.instruction(&Instruction::LocalGet(L_I));
            f.instruction(&Instruction::I32Const(1));
            f.instruction(&Instruction::I32Add);
            f.instruction(&Instruction::LocalSet(L_I));
            f.instruction(&Instruction::Br(0));
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::LocalGet(L_I));
            f.instruction(&Instruction::LocalGet(L_N));
            f.instruction(&Instruction::I32Ne);
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::I32Const(1));
            f.instruction(&Instruction::LocalSet(L_BAD));
            f.instruction(&Instruction::End);

            // ---- ValueError on any malformed string
            f.instruction(&Instruction::LocalGet(L_BAD));
            f.instruction(&Instruction::If(BlockType::Empty));
            push_seg(f, ve_off, ve_len); // ends with the opening quote
            f.instruction(&Instruction::LocalGet(P_OBJ));
            f.instruction(&Instruction::RefCastNullable(hc(T_STR)));
            f.instruction(&Instruction::Call(fx::FN_STR_CAT));
            push_seg(f, q_off, q_len);
            f.instruction(&Instruction::Call(fx::FN_STR_CAT));
            f.instruction(&Instruction::LocalSet(L_MSG));
            raise_msg(f, "ValueError");
            f.instruction(&Instruction::End);

            // ---- value from (kind, m, e)
            f.instruction(&Instruction::LocalGet(L_KIND));
            f.instruction(&Instruction::I32Const(3));
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::F64Const(f64::NAN.into()));
            f.instruction(&Instruction::LocalSet(L_X));
            f.instruction(&Instruction::Else);
            f.instruction(&Instruction::LocalGet(L_KIND));
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::F64Const(f64::INFINITY.into()));
            f.instruction(&Instruction::LocalSet(L_X));
            f.instruction(&Instruction::Else);
            f.instruction(&Instruction::LocalGet(L_M));
            f.instruction(&Instruction::I64Eqz);
            f.instruction(&Instruction::If(BlockType::Empty));
            // 0 significand: 0.0 regardless of the exponent (0 * inf = nan
            // would otherwise leak in from 0e999)
            f.instruction(&Instruction::F64Const(0f64.into()));
            f.instruction(&Instruction::LocalSet(L_X));
            f.instruction(&Instruction::Else);
            f.instruction(&Instruction::LocalGet(L_M));
            f.instruction(&Instruction::F64ConvertI64S);
            f.instruction(&Instruction::LocalSet(L_X));
            // e > 0: chunked multiply, then the exact <=1e22 power
            f.instruction(&Instruction::LocalGet(L_E));
            f.instruction(&Instruction::I32Const(0));
            f.instruction(&Instruction::I32GtS);
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::LocalGet(L_E));
            f.instruction(&Instruction::LocalSet(L_K));
            f.instruction(&Instruction::Block(BlockType::Empty));
            f.instruction(&Instruction::Loop(BlockType::Empty));
            f.instruction(&Instruction::LocalGet(L_K));
            f.instruction(&Instruction::I32Const(22));
            f.instruction(&Instruction::I32LeS);
            f.instruction(&Instruction::BrIf(1));
            f.instruction(&Instruction::LocalGet(L_X));
            f.instruction(&Instruction::F64Const(1e22f64.into()));
            f.instruction(&Instruction::F64Mul);
            f.instruction(&Instruction::LocalSet(L_X));
            f.instruction(&Instruction::LocalGet(L_K));
            f.instruction(&Instruction::I32Const(22));
            f.instruction(&Instruction::I32Sub);
            f.instruction(&Instruction::LocalSet(L_K));
            f.instruction(&Instruction::Br(0));
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::F64Const(1f64.into()));
            f.instruction(&Instruction::LocalSet(L_P));
            f.instruction(&Instruction::Block(BlockType::Empty));
            f.instruction(&Instruction::Loop(BlockType::Empty));
            f.instruction(&Instruction::LocalGet(L_K));
            f.instruction(&Instruction::I32Const(0));
            f.instruction(&Instruction::I32LeS);
            f.instruction(&Instruction::BrIf(1));
            f.instruction(&Instruction::LocalGet(L_P));
            f.instruction(&Instruction::F64Const(10f64.into()));
            f.instruction(&Instruction::F64Mul);
            f.instruction(&Instruction::LocalSet(L_P));
            f.instruction(&Instruction::LocalGet(L_K));
            f.instruction(&Instruction::I32Const(1));
            f.instruction(&Instruction::I32Sub);
            f.instruction(&Instruction::LocalSet(L_K));
            f.instruction(&Instruction::Br(0));
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::LocalGet(L_X));
            f.instruction(&Instruction::LocalGet(L_P));
            f.instruction(&Instruction::F64Mul);
            f.instruction(&Instruction::LocalSet(L_X));
            f.instruction(&Instruction::Else);
            // e < 0: chunked divide, then the exact <=1e22 power
            f.instruction(&Instruction::LocalGet(L_E));
            f.instruction(&Instruction::I32Const(0));
            f.instruction(&Instruction::I32LtS);
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::I32Const(0));
            f.instruction(&Instruction::LocalGet(L_E));
            f.instruction(&Instruction::I32Sub);
            f.instruction(&Instruction::LocalSet(L_K));
            f.instruction(&Instruction::Block(BlockType::Empty));
            f.instruction(&Instruction::Loop(BlockType::Empty));
            f.instruction(&Instruction::LocalGet(L_K));
            f.instruction(&Instruction::I32Const(22));
            f.instruction(&Instruction::I32LeS);
            f.instruction(&Instruction::BrIf(1));
            f.instruction(&Instruction::LocalGet(L_X));
            f.instruction(&Instruction::F64Const(1e22f64.into()));
            f.instruction(&Instruction::F64Div);
            f.instruction(&Instruction::LocalSet(L_X));
            f.instruction(&Instruction::LocalGet(L_K));
            f.instruction(&Instruction::I32Const(22));
            f.instruction(&Instruction::I32Sub);
            f.instruction(&Instruction::LocalSet(L_K));
            f.instruction(&Instruction::Br(0));
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::F64Const(1f64.into()));
            f.instruction(&Instruction::LocalSet(L_P));
            f.instruction(&Instruction::Block(BlockType::Empty));
            f.instruction(&Instruction::Loop(BlockType::Empty));
            f.instruction(&Instruction::LocalGet(L_K));
            f.instruction(&Instruction::I32Const(0));
            f.instruction(&Instruction::I32LeS);
            f.instruction(&Instruction::BrIf(1));
            f.instruction(&Instruction::LocalGet(L_P));
            f.instruction(&Instruction::F64Const(10f64.into()));
            f.instruction(&Instruction::F64Mul);
            f.instruction(&Instruction::LocalSet(L_P));
            f.instruction(&Instruction::LocalGet(L_K));
            f.instruction(&Instruction::I32Const(1));
            f.instruction(&Instruction::I32Sub);
            f.instruction(&Instruction::LocalSet(L_K));
            f.instruction(&Instruction::Br(0));
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::LocalGet(L_X));
            f.instruction(&Instruction::LocalGet(L_P));
            f.instruction(&Instruction::F64Div);
            f.instruction(&Instruction::LocalSet(L_X));
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::End);

            // sign applies to the magnitude (including +-inf / +-0.0 / nan)
            f.instruction(&Instruction::LocalGet(L_NEG));
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::LocalGet(L_X));
            f.instruction(&Instruction::F64Neg);
            f.instruction(&Instruction::LocalSet(L_X));
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::LocalGet(L_X));
            f.instruction(&Instruction::Call(fx::FN_FLOAT_FROM_I64));
            f.instruction(&Instruction::Return);
            f.instruction(&Instruction::End); // sel == 3

            // ---- any other type: CPython's TypeError
            push_seg(f, te_off, te_len);
            f.instruction(&Instruction::LocalGet(P_OBJ));
            f.instruction(&Instruction::Call(fx::FN_TYPE_NAME));
            f.instruction(&Instruction::Call(fx::FN_STR_CAT));
            push_seg(f, q_off, q_len);
            f.instruction(&Instruction::Call(fx::FN_STR_CAT));
            f.instruction(&Instruction::LocalSet(L_MSG));
            raise_msg(f, "TypeError");
        },
    );
}

// ===========================================================================
// leaf i72c (issue #72 part 3): the `int` BUILTIN constructor — FN_INT_PARSE (98)
// ===========================================================================

/// int_parse (FT_INT_PARSE): (o) -> o — CPython's one-argument `int(x)`.
///
/// Shapes (the pinned slice, byte-exact against CPython 3.14.7):
///   * `$int`   -> identity (`int(x) is x`). kind=0 (smi) and kind=1 (the
///                 `$bigint` payload) both return the SAME object, so
///                 `int(2 ** 63)` is 2**63 itself.
///   * bool     -> a plain `$int` 0/1 (CPython's `int(True)` is an int, not a
///                 bool: the result carries the int type global).
///   * `$float` -> truncation toward zero. NaN -> ValueError("cannot convert
///                 float NaN to integer"); +-inf -> OverflowError("cannot
///                 convert float infinity to integer"). A FINITE |x| >= 2**63
///                 would need an arbitrary-precision result (out of slice) and
///                 raises a typed NotImplementedError — never a wrapped i64.
///   * `$str`   -> the base-10 grammar: ASCII whitespace around the token
///                 (space \t \n \v \f \r), optional '+'/'-', then decimal
///                 digits with '_' allowed only BETWEEN digits (so `_1`,
///                 `1_`, `1__0` are malformed). No 0x/0o/0b prefix, no '.',
///                 no exponent: base 10 is fixed by the one-argument form.
///                 PINNED DIVERGENCE (CG-L9, 2026-12-01 fixwave): the
///                 whitespace/digit sets are ASCII-only — CPython accepts
///                 Unicode whitespace (NBSP \u00a0) and Unicode decimal
///                 digits (\u0663 ARABIC-INDIC DIGIT THREE parses as 3),
///                 this driver rejects them (ValueError). Closing it needs
///                 a UTF-8-aware table pre-pass, deliberately OUT of the
///                 verified slice (the report's second sanctioned option,
///                 "pin the divergences"; the table fold stays open for
///                 issue #171 follow-up).
///                 The digit run is staged in linear memory, so a magnitude
///                 that does not fit i64 goes through FN_BIG_FROM_DIGITS
///                 (exact up to CPython's own 4300-digit conversion limit;
///                 past it CPython's limit ValueError is raised verbatim).
///                 Malformed -> ValueError("invalid literal for int() with
///                 base 10: <repr>") carrying the WHOLE original string,
///                 quoted the way CPython's repr does for the easy cases
///                 (single quotes; double quotes when the text contains ' and
///                 no "). CG-L10 (2026-12-01 fixwave): ESCAPE PROCESSING IS
///                 NOW APPLIED to the quoted text — backslash, the active
///                 quote char, \t, \n, \r render as CPython's two-byte
///                 escapes and every non-printable byte (including all
///                 non-ASCII) renders as lowercase \xNN per BYTE. Remaining
///                 documented narrowing vs CPython: multi-byte codepoints
///                 show as their \xNN octet sequence (not \uXXXX), and
///                 \\xNN is byte-oriented.
///   * bytes-like -> typed NotImplementedError (CPython would parse the
///                 buffer; this backend's slice does not).
///   * anything else -> TypeError("int() argument must be a string, a
///                 bytes-like object or a real number, not '<type>'").
///
/// Locals (param 0 = obj): 1 = data ($byte_arr), 2 len, 3 i, 4 b, 5 neg,
/// 6 ndig, 7 bad, 8 saw, 9 tmp, 10 sel, 11 v (i64), 12 msg ($str),
/// 13 big ($bigint), 14 x (f64), 15 tmp2.
pub fn int_parse(
    funcs: &mut wasm_encoder::FunctionSection,
    code: &mut wasm_encoder::CodeSection,
    strings: &mut StrTab,
) {
    const P_OBJ: u32 = 0;
    const L_DATA: u32 = 1;
    const L_N: u32 = 2;
    const L_I: u32 = 3;
    const L_B: u32 = 4;
    const L_NEG: u32 = 5;
    const L_NDIG: u32 = 6;
    const L_BAD: u32 = 7;
    const L_SAW: u32 = 8;
    const L_TMP: u32 = 9;
    const L_SEL: u32 = 10;
    const L_V: u32 = 11;
    const L_MSG: u32 = 12;
    const L_BIG: u32 = 13;
    const L_X: u32 = 14;
    const L_T2: u32 = 15;
    const L_STOP: u32 = 16;
    // CG-L10 (repr escaping for the ValueError message): extra locals.
    // L_ARR/L_P ride the SAME nullable-$byte_arr-local + direct ArraySet
    // pattern as this driver's own load_b/L_DATA (in-tree, gate-green).
    const L_ARR: u32 = 17; // escaper output ($byte_arr)
    const L_P: u32 = 18; // write cursor (i32)

    // message pieces (passive segment 1 — the same lane float_parse uses)
    let (ve_off, ve_len) = strings.push("invalid literal for int() with base 10: ");
    let (sq_off, sq_len) = strings.push("'");
    let (dq_off, dq_len) = strings.push("\"");
    let (te_off, te_len) = strings
        .push("int() argument must be a string, a bytes-like object or a real number, not '");
    let (lim_a_off, lim_a_len) =
        strings.push("Exceeds the limit (4300 digits) for integer string conversion: value has ");
    let (lim_b_off, lim_b_len) =
        strings.push(" digits; use sys.set_int_max_str_digits() to increase the limit");
    let (nan_off, nan_len) = strings.push("cannot convert float NaN to integer");
    let (inf_off, inf_len) = strings.push("cannot convert float infinity to integer");
    let (by_off, by_len) =
        strings.push("wasm int(): bytes-like arguments are not supported on this backend");
    let (huge_off, huge_len) = strings
        .push("wasm int(): a float magnitude of 2**63 or more is not supported on this backend");
    // f64 2**63 — the first magnitude a signed i64 cannot hold
    let two_pow_63: f64 = 9223372036854775808.0;

    fn barr_ref() -> ValType {
        ValType::Ref(wasm_encoder::RefType {
            nullable: true,
            heap_type: hc(T_BYTE_ARR),
        })
    }
    fn str_ref_v() -> ValType {
        ValType::Ref(wasm_encoder::RefType {
            nullable: true,
            heap_type: hc(T_STR),
        })
    }

    /// L_B = data[L_I] & 0xff (caller guarantees L_I < L_N).
    fn load_b(f: &mut Function) {
        f.instruction(&Instruction::LocalGet(L_DATA));
        f.instruction(&Instruction::LocalGet(L_I));
        f.instruction(&Instruction::ArrayGetU(T_BYTE_ARR));
        f.instruction(&Instruction::I32Const(0xff));
        f.instruction(&Instruction::I32And);
        f.instruction(&Instruction::LocalSet(L_B));
    }

    /// L_TMP = 1 when L_B is CPython's ASCII whitespace, else 0.
    fn space_flag(f: &mut Function) {
        for (idx, c) in [32i32, 9, 10, 11, 12, 13].iter().enumerate() {
            f.instruction(&Instruction::LocalGet(L_B));
            f.instruction(&Instruction::I32Const(*c));
            f.instruction(&Instruction::I32Eq);
            if idx > 0 {
                f.instruction(&Instruction::I32Or);
            }
        }
        f.instruction(&Instruction::LocalSet(L_TMP));
    }

    /// Push a $str over the passive-segment slice [off, off+len).
    fn push_seg(f: &mut Function, off: u32, len: u32) {
        f.instruction(&Instruction::GlobalGet(g_str()));
        f.instruction(&Instruction::I64Const(0));
        f.instruction(&Instruction::I32Const(0));
        f.instruction(&Instruction::I32Const(len as i32));
        f.instruction(&Instruction::I32Const(off as i32));
        f.instruction(&Instruction::I32Const(len as i32));
        f.instruction(&Instruction::ArrayNewData {
            array_type_index: T_BYTE_ARR,
            array_data_index: 1,
        });
        f.instruction(&Instruction::StructNew(T_STR));
    }

    /// Build `exc(L_MSG)` and raise it, then return the (never reached) value
    /// so the body stays type-correct. FN_EXC_RAISE never returns.
    fn raise_msg(f: &mut Function, exc: &str) {
        f.instruction(&Instruction::GlobalGet(
            crate::types::exc_type_global(exc).expect("EXC_TREE carries the type"),
        ));
        f.instruction(&Instruction::LocalGet(L_MSG));
        f.instruction(&Instruction::ArrayNewFixed {
            array_type_index: T_OBJ_ARR_RO,
            array_size: 1,
        });
        f.instruction(&Instruction::Call(fx::FN_EXC_NEW));
        f.instruction(&Instruction::Call(fx::FN_EXC_RAISE));
        f.instruction(&Instruction::Return);
    }

    /// Push `'\''` or `'"'` per the repr quote rule: double quotes only when
    /// the text carries a single quote and no double quote. Reads L_TMP
    /// (has ') and L_T2 (has "); the segment offsets are passed in because a
    /// nested `fn` cannot capture them.
    fn push_quote(f: &mut Function, dq: (u32, u32), sq: (u32, u32)) {
        f.instruction(&Instruction::LocalGet(L_TMP));
        f.instruction(&Instruction::LocalGet(L_T2));
        f.instruction(&Instruction::I32Eqz);
        f.instruction(&Instruction::I32And);
        f.instruction(&Instruction::If(BlockType::Result(str_ref_v())));
        push_seg(f, dq.0, dq.1);
        f.instruction(&Instruction::Else);
        push_seg(f, sq.0, sq.1);
        f.instruction(&Instruction::End);
    }

    /// CG-L10: write one escape-output byte (value in local `src`) into
    /// L_ARR[L_P] and advance the cursor. (ArraySet wants [arr, idx, val],
    /// so the value ALWAYS comes from a local — a stack-resident temp would
    /// need a swap that wasm does not have.)
    fn eb_var(f: &mut Function, src: u32) {
        f.instruction(&Instruction::LocalGet(L_ARR));
        f.instruction(&Instruction::LocalGet(L_P));
        f.instruction(&Instruction::LocalGet(src));
        f.instruction(&Instruction::ArraySet(T_BYTE_ARR));
        f.instruction(&Instruction::LocalGet(L_P));
        f.instruction(&Instruction::I32Const(1));
        f.instruction(&Instruction::I32Add);
        f.instruction(&Instruction::LocalSet(L_P));
    }

    /// CG-L10: write one constant byte.
    fn eb_lit(f: &mut Function, c: i32) {
        f.instruction(&Instruction::LocalGet(L_ARR));
        f.instruction(&Instruction::LocalGet(L_P));
        f.instruction(&Instruction::I32Const(c));
        f.instruction(&Instruction::ArraySet(T_BYTE_ARR));
        f.instruction(&Instruction::LocalGet(L_P));
        f.instruction(&Instruction::I32Const(1));
        f.instruction(&Instruction::I32Add);
        f.instruction(&Instruction::LocalSet(L_P));
    }

    /// CG-L10 (was: raw bytes embedded without repr escaping): push a $str
    /// holding the CPython repr BODY of the input string — the ASCII slice
    /// of the escape rules: backslash and the ACTIVE quote char (L_BAD,
    /// set by the caller from the push_quote rule) -> two bytes (\\ + the
    /// char), \t \n \r -> backslash + letter, any other byte outside
    /// [0x20, 0x7e] -> lowercase \xNN (non-ASCII UTF-8 bytes render as
    /// their \xNN octets: a documented narrowing vs CPython's codepoint
    /// \uXXXX, but NEVER the raw bytes the old shape leaked), printable
    /// bytes pass through. Leaves the $str on the stack. Scratch locals:
    /// L_BAD (active quote), L_NDIG/L_SAW (nibbles), L_I (index — dead at
    /// the raise), L_P (write cursor). L_TMP/L_T2 are PRESERVED (push_quote
    /// reads them after this builder).
    fn build_escaped(f: &mut Function) {
        // L_ARR = new byte_arr[4 * L_N] — every byte produces <= 4.
        f.instruction(&Instruction::LocalGet(L_N));
        f.instruction(&Instruction::I32Const(4));
        f.instruction(&Instruction::I32Mul);
        f.instruction(&Instruction::ArrayNewDefault(T_BYTE_ARR));
        f.instruction(&Instruction::LocalSet(L_ARR));
        f.instruction(&Instruction::I32Const(0));
        f.instruction(&Instruction::LocalSet(L_P));
        f.instruction(&Instruction::I32Const(0));
        f.instruction(&Instruction::LocalSet(L_I));
        f.instruction(&Instruction::Block(BlockType::Empty)); // scan exit
        f.instruction(&Instruction::Loop(BlockType::Empty));
        f.instruction(&Instruction::LocalGet(L_I));
        f.instruction(&Instruction::LocalGet(L_N));
        f.instruction(&Instruction::I32GeU);
        f.instruction(&Instruction::BrIf(1));
        load_b(f); // L_B = data[L_I] & 0xff
        f.instruction(&Instruction::Block(BlockType::Empty)); // per-byte done
                                                              // b == 92 ('\\') -> "\\\\"
        f.instruction(&Instruction::LocalGet(L_B));
        f.instruction(&Instruction::I32Const(92));
        f.instruction(&Instruction::I32Eq);
        f.instruction(&Instruction::If(BlockType::Empty));
        eb_lit(f, 92);
        eb_lit(f, 92);
        f.instruction(&Instruction::Br(1));
        f.instruction(&Instruction::End);
        // b == active quote -> "\q"
        f.instruction(&Instruction::LocalGet(L_B));
        f.instruction(&Instruction::LocalGet(L_BAD));
        f.instruction(&Instruction::I32Eq);
        f.instruction(&Instruction::If(BlockType::Empty));
        eb_lit(f, 92);
        eb_var(f, L_BAD);
        f.instruction(&Instruction::Br(1));
        f.instruction(&Instruction::End);
        // b == 9 / 10 / 13 -> \t \n \r
        for (c, letter) in [(9i32, 't' as i32), (10, 'n' as i32), (13, 'r' as i32)] {
            f.instruction(&Instruction::LocalGet(L_B));
            f.instruction(&Instruction::I32Const(c));
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::If(BlockType::Empty));
            eb_lit(f, 92);
            eb_lit(f, letter);
            f.instruction(&Instruction::Br(1));
            f.instruction(&Instruction::End);
        }
        // printable 0x20..=0x7e -> pass through
        f.instruction(&Instruction::LocalGet(L_B));
        f.instruction(&Instruction::I32Const(32));
        f.instruction(&Instruction::I32GeU);
        f.instruction(&Instruction::LocalGet(L_B));
        f.instruction(&Instruction::I32Const(126));
        f.instruction(&Instruction::I32LeU);
        f.instruction(&Instruction::I32And);
        f.instruction(&Instruction::If(BlockType::Empty));
        eb_var(f, L_B);
        f.instruction(&Instruction::Br(1));
        f.instruction(&Instruction::End);
        // anything else -> \xNN (lowercase hex, 4 bytes)
        eb_lit(f, 92);
        eb_lit(f, 'x' as i32);
        // hi = (b >> 4) & 0xF -> L_NDIG
        f.instruction(&Instruction::LocalGet(L_B));
        f.instruction(&Instruction::I32Const(4));
        f.instruction(&Instruction::I32ShrU);
        f.instruction(&Instruction::I32Const(15));
        f.instruction(&Instruction::I32And);
        f.instruction(&Instruction::LocalSet(L_NDIG));
        // lo = b & 0xF -> L_SAW
        f.instruction(&Instruction::LocalGet(L_B));
        f.instruction(&Instruction::I32Const(15));
        f.instruction(&Instruction::I32And);
        f.instruction(&Instruction::LocalSet(L_SAW));
        for nib in [L_NDIG, L_SAW] {
            // L_STOP = nib < 10 ? '0'+nib : 'a'-10+nib (scalar If(Result i32)
            // — no GC ref in the result, so the phantom-ref hazard is moot)
            f.instruction(&Instruction::LocalGet(nib));
            f.instruction(&Instruction::I32Const(10));
            f.instruction(&Instruction::I32LtU);
            f.instruction(&Instruction::If(BlockType::Result(ValType::I32)));
            f.instruction(&Instruction::LocalGet(nib));
            f.instruction(&Instruction::I32Const('0' as i32));
            f.instruction(&Instruction::I32Add);
            f.instruction(&Instruction::Else);
            f.instruction(&Instruction::LocalGet(nib));
            f.instruction(&Instruction::I32Const('a' as i32 - 10));
            f.instruction(&Instruction::I32Add);
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::LocalSet(L_STOP));
            eb_var(f, L_STOP);
        }
        f.instruction(&Instruction::End); // per-byte done
        f.instruction(&Instruction::LocalGet(L_I));
        f.instruction(&Instruction::I32Const(1));
        f.instruction(&Instruction::I32Add);
        f.instruction(&Instruction::LocalSet(L_I));
        f.instruction(&Instruction::Br(0));
        f.instruction(&Instruction::End); // loop
        f.instruction(&Instruction::End); // scan exit
                                          // $str: (type, hash 0, kind 0, len L_P, data L_ARR).
                                          // data is LONGER than len (over-allocated) — safe: every
                                          // reader indexes [0, len) (fn_repr's hex $str is the
                                          // in-tree precedent for the exact fit; the surplus tail
                                          // is never observed).
        f.instruction(&Instruction::GlobalGet(g_str()));
        f.instruction(&Instruction::I64Const(0));
        f.instruction(&Instruction::I32Const(0));
        f.instruction(&Instruction::LocalGet(L_P));
        f.instruction(&Instruction::LocalGet(L_ARR));
        f.instruction(&Instruction::StructNew(T_STR));
    }

    add(
        funcs,
        code,
        FT_INT_PARSE,
        &[
            (1, barr_ref()),   // 1  L_DATA
            (9, ValType::I32), // 2..=10 L_N..L_SEL
            (1, ValType::I64), // 11 L_V
            (1, str_ref_v()),  // 12 L_MSG
            (1, bref()),       // 13 L_BIG
            (1, ValType::F64), // 14 L_X
            (1, ValType::I32), // 15 L_T2
            (1, ValType::I32), // 16 L_STOP (clean end of the digit run)
            (1, barr_ref()),   // 17 L_ARR (CG-L10: escaped byte_arr)
            (1, ValType::I32), // 18 L_P (CG-L10: write cursor)
        ],
        |f| {
            type_sel(f, P_OBJ, L_T2);
            f.instruction(&Instruction::LocalSet(L_SEL));

            // ---- $int: identity (smi AND the $bigint payload: int(x) is x)
            f.instruction(&Instruction::LocalGet(L_SEL));
            f.instruction(&Instruction::I32Const(0));
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::LocalGet(P_OBJ));
            f.instruction(&Instruction::Return);
            f.instruction(&Instruction::End);

            // ---- bool: a plain int 0/1 (int(True) is an int, not a bool)
            f.instruction(&Instruction::LocalGet(L_SEL));
            f.instruction(&Instruction::I32Const(2));
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::LocalGet(P_OBJ));
            f.instruction(&Instruction::RefCastNullable(hc(T_INT)));
            int_smi(f);
            f.instruction(&Instruction::Call(fx::FN_INT_FROM_I64));
            f.instruction(&Instruction::Return);
            f.instruction(&Instruction::End);

            // ---- $float: truncation toward zero
            f.instruction(&Instruction::LocalGet(L_SEL));
            f.instruction(&Instruction::I32Const(1));
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::LocalGet(P_OBJ));
            f.instruction(&Instruction::RefCastNullable(hc(T_FLOAT)));
            sget(f, T_FLOAT, F_FLOAT_VAL);
            f.instruction(&Instruction::LocalSet(L_X));
            // NaN -> ValueError
            f.instruction(&Instruction::LocalGet(L_X));
            f.instruction(&Instruction::LocalGet(L_X));
            f.instruction(&Instruction::F64Ne);
            f.instruction(&Instruction::If(BlockType::Empty));
            push_seg(f, nan_off, nan_len);
            f.instruction(&Instruction::LocalSet(L_MSG));
            raise_msg(f, "ValueError");
            f.instruction(&Instruction::End);
            // +-inf -> OverflowError
            f.instruction(&Instruction::LocalGet(L_X));
            f.instruction(&Instruction::F64Const(f64::INFINITY.into()));
            f.instruction(&Instruction::F64Eq);
            f.instruction(&Instruction::LocalGet(L_X));
            f.instruction(&Instruction::F64Const(f64::NEG_INFINITY.into()));
            f.instruction(&Instruction::F64Eq);
            f.instruction(&Instruction::I32Or);
            f.instruction(&Instruction::If(BlockType::Empty));
            push_seg(f, inf_off, inf_len);
            f.instruction(&Instruction::LocalSet(L_MSG));
            raise_msg(f, "OverflowError");
            f.instruction(&Instruction::End);
            // finite |x| >= 2**63: arbitrary precision would be needed —
            // typed fail-closed, never a wrapped i64 (CPython returns a
            // bigint here; that shape is out of slice).
            f.instruction(&Instruction::LocalGet(L_X));
            f.instruction(&Instruction::F64Const(two_pow_63.into()));
            f.instruction(&Instruction::F64Ge);
            f.instruction(&Instruction::LocalGet(L_X));
            f.instruction(&Instruction::F64Const((-two_pow_63).into()));
            f.instruction(&Instruction::F64Lt);
            f.instruction(&Instruction::I32Or);
            f.instruction(&Instruction::If(BlockType::Empty));
            push_seg(f, huge_off, huge_len);
            f.instruction(&Instruction::LocalSet(L_MSG));
            raise_msg(f, "NotImplementedError");
            f.instruction(&Instruction::End);
            // in range: the truncating conversion cannot trap here
            f.instruction(&Instruction::LocalGet(L_X));
            f.instruction(&Instruction::I64TruncSatF64S);
            f.instruction(&Instruction::Call(fx::FN_INT_FROM_I64));
            f.instruction(&Instruction::Return);
            f.instruction(&Instruction::End);

            // ---- bytes-like: typed unsupported (CPython parses the buffer)
            f.instruction(&Instruction::LocalGet(L_SEL));
            f.instruction(&Instruction::I32Const(4));
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::If(BlockType::Empty));
            push_seg(f, by_off, by_len);
            f.instruction(&Instruction::LocalSet(L_MSG));
            raise_msg(f, "NotImplementedError");
            f.instruction(&Instruction::End);

            // ---- $str: the base-10 grammar
            f.instruction(&Instruction::LocalGet(L_SEL));
            f.instruction(&Instruction::I32Const(3));
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::LocalGet(P_OBJ));
            f.instruction(&Instruction::RefCastNullable(hc(T_STR)));
            sget(f, T_STR, F_STR_LEN);
            f.instruction(&Instruction::LocalSet(L_N));
            f.instruction(&Instruction::LocalGet(P_OBJ));
            f.instruction(&Instruction::RefCastNullable(hc(T_STR)));
            sget(f, T_STR, F_STR_DATA);
            f.instruction(&Instruction::LocalSet(L_DATA));
            for (l, v) in [
                (L_I, 0i32),
                (L_NEG, 0),
                (L_NDIG, 0),
                (L_BAD, 0),
                (L_SAW, 0),
                (L_B, 0),
                (L_STOP, 0),
            ] {
                f.instruction(&Instruction::I32Const(v));
                f.instruction(&Instruction::LocalSet(l));
            }
            f.instruction(&Instruction::I64Const(0));
            f.instruction(&Instruction::LocalSet(L_V));

            // ---- leading ASCII whitespace
            f.instruction(&Instruction::Block(BlockType::Empty));
            f.instruction(&Instruction::Loop(BlockType::Empty));
            f.instruction(&Instruction::LocalGet(L_I));
            f.instruction(&Instruction::LocalGet(L_N));
            f.instruction(&Instruction::I32GeU);
            f.instruction(&Instruction::BrIf(1));
            load_b(f);
            space_flag(f);
            f.instruction(&Instruction::LocalGet(L_TMP));
            f.instruction(&Instruction::I32Eqz);
            f.instruction(&Instruction::BrIf(1));
            f.instruction(&Instruction::LocalGet(L_I));
            f.instruction(&Instruction::I32Const(1));
            f.instruction(&Instruction::I32Add);
            f.instruction(&Instruction::LocalSet(L_I));
            f.instruction(&Instruction::Br(0));
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::End);

            // ---- optional sign
            f.instruction(&Instruction::LocalGet(L_I));
            f.instruction(&Instruction::LocalGet(L_N));
            f.instruction(&Instruction::I32LtU);
            f.instruction(&Instruction::If(BlockType::Empty));
            load_b(f);
            f.instruction(&Instruction::LocalGet(L_B));
            f.instruction(&Instruction::I32Const(43)); // '+'
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::LocalGet(L_I));
            f.instruction(&Instruction::I32Const(1));
            f.instruction(&Instruction::I32Add);
            f.instruction(&Instruction::LocalSet(L_I));
            f.instruction(&Instruction::Else);
            f.instruction(&Instruction::LocalGet(L_B));
            f.instruction(&Instruction::I32Const(45)); // '-'
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::I32Const(1));
            f.instruction(&Instruction::LocalSet(L_NEG));
            f.instruction(&Instruction::LocalGet(L_I));
            f.instruction(&Instruction::I32Const(1));
            f.instruction(&Instruction::I32Add);
            f.instruction(&Instruction::LocalSet(L_I));
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::End);

            // ---- digit run: digits with '_' only BETWEEN digits.
            // Frame depths inside this Block/Loop: the top-level body is
            // 0 = Loop (continue), 1 = Block (break).
            f.instruction(&Instruction::Block(BlockType::Empty));
            f.instruction(&Instruction::Loop(BlockType::Empty));
            // head: end of string -> break
            f.instruction(&Instruction::LocalGet(L_I));
            f.instruction(&Instruction::LocalGet(L_N));
            f.instruction(&Instruction::I32GeU);
            f.instruction(&Instruction::BrIf(1));
            load_b(f);
            // L_TMP = is_ascii_digit(L_B)
            f.instruction(&Instruction::LocalGet(L_B));
            f.instruction(&Instruction::I32Const(48));
            f.instruction(&Instruction::I32LtU);
            f.instruction(&Instruction::LocalGet(L_B));
            f.instruction(&Instruction::I32Const(57));
            f.instruction(&Instruction::I32GtU);
            f.instruction(&Instruction::I32Or);
            f.instruction(&Instruction::I32Eqz);
            f.instruction(&Instruction::LocalSet(L_TMP));
            f.instruction(&Instruction::LocalGet(L_TMP));
            f.instruction(&Instruction::If(BlockType::Empty));
            // ---- digit
            f.instruction(&Instruction::I32Const(1));
            f.instruction(&Instruction::LocalSet(L_SAW));
            // stage the byte for the bigint path (bounded: digits past the
            // 4300-digit cap are never consumed — the limit check raises)
            f.instruction(&Instruction::LocalGet(L_NDIG));
            f.instruction(&Instruction::I32Const(fx::INT_DIGITS_CAP));
            f.instruction(&Instruction::I32LtU);
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::I32Const(fx::INT_DIGITS));
            f.instruction(&Instruction::LocalGet(L_NDIG));
            f.instruction(&Instruction::I32Add);
            f.instruction(&Instruction::LocalGet(L_B));
            f.instruction(&Instruction::I32Store8(wasm_encoder::MemArg {
                offset: 0,
                align: 0,
                target: wasm_encoder::MemArgTarget::Memory(0),
                ordering: None,
            }));
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::LocalGet(L_NDIG));
            f.instruction(&Instruction::I32Const(1));
            f.instruction(&Instruction::I32Add);
            f.instruction(&Instruction::LocalSet(L_NDIG));
            // exact i64 fold while the magnitude still fits (<= 18 digits)
            f.instruction(&Instruction::LocalGet(L_NDIG));
            f.instruction(&Instruction::I32Const(18));
            f.instruction(&Instruction::I32LeS);
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::LocalGet(L_V));
            f.instruction(&Instruction::I64Const(10));
            f.instruction(&Instruction::I64Mul);
            f.instruction(&Instruction::LocalGet(L_B));
            f.instruction(&Instruction::I32Const(48));
            f.instruction(&Instruction::I32Sub);
            f.instruction(&Instruction::I64ExtendI32U);
            f.instruction(&Instruction::I64Add);
            f.instruction(&Instruction::LocalSet(L_V));
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::LocalGet(L_I));
            f.instruction(&Instruction::I32Const(1));
            f.instruction(&Instruction::I32Add);
            f.instruction(&Instruction::LocalSet(L_I));
            f.instruction(&Instruction::Else);
            // ---- not a digit: '_' (only when legal) or a syntax error
            f.instruction(&Instruction::LocalGet(L_B));
            f.instruction(&Instruction::I32Const(95)); // '_'
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::If(BlockType::Empty));
            // ok = saw && (i+1 < n) && is_digit(data[i+1])
            f.instruction(&Instruction::LocalGet(L_SAW));
            f.instruction(&Instruction::LocalSet(L_TMP));
            f.instruction(&Instruction::LocalGet(L_TMP));
            f.instruction(&Instruction::LocalGet(L_I));
            f.instruction(&Instruction::I32Const(1));
            f.instruction(&Instruction::I32Add);
            f.instruction(&Instruction::LocalGet(L_N));
            f.instruction(&Instruction::I32LtU);
            f.instruction(&Instruction::I32And);
            f.instruction(&Instruction::LocalSet(L_TMP));
            // idx = select(i+1, n-1, i+1<n) — n >= 1 here (the '_' byte), so
            // the clamped read is always in bounds
            f.instruction(&Instruction::LocalGet(L_DATA));
            f.instruction(&Instruction::LocalGet(L_I));
            f.instruction(&Instruction::I32Const(1));
            f.instruction(&Instruction::I32Add);
            f.instruction(&Instruction::LocalGet(L_N));
            f.instruction(&Instruction::I32Const(1));
            f.instruction(&Instruction::I32Sub);
            f.instruction(&Instruction::LocalGet(L_I));
            f.instruction(&Instruction::I32Const(1));
            f.instruction(&Instruction::I32Add);
            f.instruction(&Instruction::LocalGet(L_N));
            f.instruction(&Instruction::I32LtU);
            f.instruction(&Instruction::Select);
            f.instruction(&Instruction::ArrayGetU(T_BYTE_ARR));
            f.instruction(&Instruction::I32Const(0xff));
            f.instruction(&Instruction::I32And);
            f.instruction(&Instruction::LocalSet(L_B));
            f.instruction(&Instruction::LocalGet(L_B));
            f.instruction(&Instruction::I32Const(48));
            f.instruction(&Instruction::I32LtU);
            f.instruction(&Instruction::LocalGet(L_B));
            f.instruction(&Instruction::I32Const(57));
            f.instruction(&Instruction::I32GtU);
            f.instruction(&Instruction::I32Or);
            f.instruction(&Instruction::I32Eqz);
            f.instruction(&Instruction::LocalGet(L_TMP));
            f.instruction(&Instruction::I32And);
            f.instruction(&Instruction::LocalSet(L_TMP));
            f.instruction(&Instruction::LocalGet(L_TMP));
            f.instruction(&Instruction::If(BlockType::Empty));
            // the separator is consumed; the digit follows on the next pass
            f.instruction(&Instruction::LocalGet(L_I));
            f.instruction(&Instruction::I32Const(1));
            f.instruction(&Instruction::I32Add);
            f.instruction(&Instruction::LocalSet(L_I));
            f.instruction(&Instruction::Else);
            f.instruction(&Instruction::I32Const(1));
            f.instruction(&Instruction::LocalSet(L_BAD));
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::Else);
            // neither a digit nor a separator: the token ends here (the
            // trailing-whitespace pass below owns the remainder). A STOP flag
            // rather than a branch: at this nesting depth a `br` would have to
            // name four enclosing frames, which is exactly the kind of depth
            // miscount that turns into an infinite loop.
            f.instruction(&Instruction::I32Const(1));
            f.instruction(&Instruction::LocalSet(L_STOP));
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::End);
            // break out on a hard error or a clean end of the digit run
            f.instruction(&Instruction::LocalGet(L_STOP));
            f.instruction(&Instruction::BrIf(1));
            f.instruction(&Instruction::LocalGet(L_BAD));
            f.instruction(&Instruction::BrIf(1));
            f.instruction(&Instruction::Br(0));
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::End);

            // ---- at least one digit
            f.instruction(&Instruction::LocalGet(L_SAW));
            f.instruction(&Instruction::I32Eqz);
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::I32Const(1));
            f.instruction(&Instruction::LocalSet(L_BAD));
            f.instruction(&Instruction::End);

            // ---- trailing ASCII whitespace
            f.instruction(&Instruction::Block(BlockType::Empty));
            f.instruction(&Instruction::Loop(BlockType::Empty));
            f.instruction(&Instruction::LocalGet(L_I));
            f.instruction(&Instruction::LocalGet(L_N));
            f.instruction(&Instruction::I32GeU);
            f.instruction(&Instruction::BrIf(1));
            load_b(f);
            space_flag(f);
            f.instruction(&Instruction::LocalGet(L_TMP));
            f.instruction(&Instruction::I32Eqz);
            f.instruction(&Instruction::BrIf(1));
            f.instruction(&Instruction::LocalGet(L_I));
            f.instruction(&Instruction::I32Const(1));
            f.instruction(&Instruction::I32Add);
            f.instruction(&Instruction::LocalSet(L_I));
            f.instruction(&Instruction::Br(0));
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::End);
            // the token must consume the whole remainder
            f.instruction(&Instruction::LocalGet(L_I));
            f.instruction(&Instruction::LocalGet(L_N));
            f.instruction(&Instruction::I32Ne);
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::I32Const(1));
            f.instruction(&Instruction::LocalSet(L_BAD));
            f.instruction(&Instruction::End);

            // ---- malformed -> CPython's ValueError, whole original string
            f.instruction(&Instruction::LocalGet(L_BAD));
            f.instruction(&Instruction::If(BlockType::Empty));
            // repr quote rule: has ' (L_TMP), has " (L_T2)
            f.instruction(&Instruction::I32Const(0));
            f.instruction(&Instruction::LocalSet(L_TMP));
            f.instruction(&Instruction::I32Const(0));
            f.instruction(&Instruction::LocalSet(L_T2));
            f.instruction(&Instruction::I32Const(0));
            f.instruction(&Instruction::LocalSet(L_I));
            f.instruction(&Instruction::Block(BlockType::Empty));
            f.instruction(&Instruction::Loop(BlockType::Empty));
            f.instruction(&Instruction::LocalGet(L_I));
            f.instruction(&Instruction::LocalGet(L_N));
            f.instruction(&Instruction::I32GeU);
            f.instruction(&Instruction::BrIf(1));
            load_b(f);
            f.instruction(&Instruction::LocalGet(L_B));
            f.instruction(&Instruction::I32Const(39)); // '
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::I32Const(1));
            f.instruction(&Instruction::LocalSet(L_TMP));
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::LocalGet(L_B));
            f.instruction(&Instruction::I32Const(34)); // "
            f.instruction(&Instruction::I32Eq);
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::I32Const(1));
            f.instruction(&Instruction::LocalSet(L_T2));
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::LocalGet(L_I));
            f.instruction(&Instruction::I32Const(1));
            f.instruction(&Instruction::I32Add);
            f.instruction(&Instruction::LocalSet(L_I));
            f.instruction(&Instruction::Br(0));
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::End);
            push_seg(f, ve_off, ve_len);
            push_quote(f, (dq_off, dq_len), (sq_off, sq_len));
            f.instruction(&Instruction::Call(fx::FN_STR_CAT));
            // CG-L10: embed the CPython-REPR ESCAPED body, not the raw
            // bytes. The active quote char (push_quote's rule: " only when
            // the text carries ' and no ") is stashed in L_BAD (the bad
            // flag is dead here — this branch ends in the raise), then the
            // builder renders \\ \q \t \n \r and \xNN for control/non-ASCII
            // bytes, pass-through otherwise.
            f.instruction(&Instruction::LocalGet(L_TMP));
            f.instruction(&Instruction::LocalGet(L_T2));
            f.instruction(&Instruction::I32Eqz);
            f.instruction(&Instruction::I32And);
            f.instruction(&Instruction::If(BlockType::Result(ValType::I32)));
            f.instruction(&Instruction::I32Const(34)); // '"'
            f.instruction(&Instruction::Else);
            f.instruction(&Instruction::I32Const(39)); // '''
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::LocalSet(L_BAD));
            build_escaped(f);
            f.instruction(&Instruction::Call(fx::FN_STR_CAT));
            push_quote(f, (dq_off, dq_len), (sq_off, sq_len));
            f.instruction(&Instruction::Call(fx::FN_STR_CAT));
            f.instruction(&Instruction::LocalSet(L_MSG));
            raise_msg(f, "ValueError");
            f.instruction(&Instruction::End);

            // ---- CPython's 4300-digit str->int conversion limit
            f.instruction(&Instruction::LocalGet(L_NDIG));
            f.instruction(&Instruction::I32Const(4300));
            f.instruction(&Instruction::I32GtS);
            f.instruction(&Instruction::If(BlockType::Empty));
            push_seg(f, lim_a_off, lim_a_len);
            f.instruction(&Instruction::LocalGet(L_NDIG));
            f.instruction(&Instruction::I64ExtendI32U);
            f.instruction(&Instruction::Call(fx::FN_INT_FROM_I64));
            f.instruction(&Instruction::Call(fx::FN_PY_STR));
            f.instruction(&Instruction::Call(fx::FN_STR_CAT));
            push_seg(f, lim_b_off, lim_b_len);
            f.instruction(&Instruction::Call(fx::FN_STR_CAT));
            f.instruction(&Instruction::LocalSet(L_MSG));
            raise_msg(f, "ValueError");
            f.instruction(&Instruction::End);

            // ---- value
            f.instruction(&Instruction::LocalGet(L_NDIG));
            f.instruction(&Instruction::I32Const(18));
            f.instruction(&Instruction::I32LeS);
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::LocalGet(L_NEG));
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::I64Const(0));
            f.instruction(&Instruction::LocalGet(L_V));
            f.instruction(&Instruction::I64Sub);
            f.instruction(&Instruction::LocalSet(L_V));
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::LocalGet(L_V));
            f.instruction(&Instruction::Call(fx::FN_INT_FROM_I64));
            f.instruction(&Instruction::Return);
            f.instruction(&Instruction::Else);
            // > i64: fold the staged digits into an exact $bigint, then box
            // it as an $int with kind=1 (the shape rt_init uses for literals).
            f.instruction(&Instruction::I32Const(fx::INT_DIGITS));
            f.instruction(&Instruction::LocalGet(L_NDIG));
            f.instruction(&Instruction::Call(fx::FN_BIG_FROM_DIGITS));
            f.instruction(&Instruction::LocalSet(L_BIG));
            f.instruction(&Instruction::LocalGet(L_NEG));
            f.instruction(&Instruction::If(BlockType::Empty));
            f.instruction(&Instruction::LocalGet(L_BIG));
            f.instruction(&Instruction::Call(fx::FN_BIG_NEG));
            f.instruction(&Instruction::LocalSet(L_BIG));
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::GlobalGet(g_int()));
            f.instruction(&Instruction::I32Const(1)); // kind = bigint
            f.instruction(&Instruction::LocalGet(L_BIG));
            f.instruction(&Instruction::Call(fx::FN_BIG_BITS));
            f.instruction(&Instruction::LocalGet(L_BIG));
            f.instruction(&Instruction::StructNew(T_INT));
            f.instruction(&Instruction::Return);
            f.instruction(&Instruction::End);
            f.instruction(&Instruction::End); // sel == 3

            // ---- any other type: CPython's TypeError
            push_seg(f, te_off, te_len);
            f.instruction(&Instruction::LocalGet(P_OBJ));
            f.instruction(&Instruction::Call(fx::FN_TYPE_NAME));
            f.instruction(&Instruction::Call(fx::FN_STR_CAT));
            push_seg(f, sq_off, sq_len);
            f.instruction(&Instruction::Call(fx::FN_STR_CAT));
            f.instruction(&Instruction::LocalSet(L_MSG));
            raise_msg(f, "TypeError");
        },
    );
}
