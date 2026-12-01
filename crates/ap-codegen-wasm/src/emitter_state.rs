//! Code-emission state shared by the prelude builders and `lower.rs`.
//!
//! Function indices are FIXED at module-emit time (import funcs 0/1 first,
//! rt_init = 2, then the prelude block in `prelude::emit` order, then
//! `_start`), so both `prelude.rs` and `lower.rs` address every local
//! function by these constants — no index drift.
//!
//! SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception

pub const FN_BIG_NORM: u32 = 4;
pub const FN_BIG_FROM_I64: u32 = 5;
pub const FN_INT_FROM_I64: u32 = 6;
pub const FN_BOOL_OBJ: u32 = 7;
pub const FN_FLOAT_FROM_I64: u32 = 8;
pub const FN_HASH_I64: u32 = 9;
pub const FN_TRUTHY: u32 = 10;
pub const FN_HASH: u32 = 11;
pub const FN_FLOAT_HASH: u32 = 12;
pub const FN_EQ: u32 = 13;
pub const FN_COMPARE: u32 = 14;
pub const FN_BUILTIN_DISPATCH: u32 = 15;
pub const FN_PRINT_ONE: u32 = 16;
pub const FN_PRINT_FLUSH: u32 = 17;
pub const FN_LIST_EQ: u32 = 18;
pub const FN_TUPLE_EQ: u32 = 19;
pub const FN_DICT_EQ: u32 = 20;
pub const FN_DICT_HAS: u32 = 21;
pub const FN_INT_EQ: u32 = 22;
pub const FN_FLOAT_PY_EQ: u32 = 23;
pub const FN_STR_EQ: u32 = 24;
pub const FN_BYTES_EQ: u32 = 25;
pub const FN_NONE_EQ: u32 = 26;
pub const FN_TYPE_INDEX: u32 = 27;
pub const FN_INT_TO_STR: u32 = 28;
pub const FN_PY_STR: u32 = 29;
pub const FN_STR_FROM_BYTES: u32 = 30;
pub const FN_APPEND_I64: u32 = 31;
pub const FN_BIG_BITS: u32 = 32;
pub const FN_BIG_CMP: u32 = 33;
pub const FN_BINOP: u32 = 34;
pub const FN_UNARY: u32 = 35;
pub const FN_LEN: u32 = 36;

/// The generic call dispatcher (`pycall`, S-07-23): (fn, args, kwargs) -> o.
/// Registered by appending `prelude::dispatch` AFTER `len()` in prelude::emit
/// (function-table discipline: indices are dense, never renumbered).
pub const FN_DISPATCH: u32 = 37;
// ---------------------------------------------------------------------------
// Leaf 03.03 prelude functions SHIPPED (exceptions slice): dense append
// after FN_DISPATCH. The class-creation machinery (class_new C3 merge,
// instance_new, attr_get/set/del, cls_call, descriptor ctors, exc_raise/
// match/msg/repr/ctx, call_of, global_get, subcls registry) lands with the
// classes continuation — its function indices APPEND after FN_ISINST
// (46..) so these shipped ids never move.
// ---------------------------------------------------------------------------
pub const FN_DGET: u32 = 38; // (dict, str) -> o   (str-keyed linear)
pub const FN_DSET: u32 = 39; // (dict, str, o) -> ()
pub const FN_DHAS: u32 = 40; // (dict, str) -> i32
pub const FN_STR_CAT: u32 = 41; // (str, str) -> str
pub const FN_TYPE_NAME: u32 = 42; // (o) -> str
pub const FN_FRAME_PUSH: u32 = 43; // (str fn-name) -> ()
pub const FN_FRAME_POP: u32 = 44; // () -> ()
pub const FN_FRAME_LINE: u32 = 45; // (i32 line) -> ()
pub const FN_ISSUB: u32 = 46; // (ty, ty) -> i32
pub const FN_ISINST: u32 = 47; // (o, ty) -> i32
                               // exceptions slice (03.03 continuation of the append):
pub const FN_EXC_RAISE: u32 = 48; // (o) -> o  (validate + tb + throw)
pub const FN_EXC_MATCH: u32 = 49; // (o exc, o target) -> i32
pub const FN_EXC_MSG: u32 = 50; // (o) -> str  (S-02-29 str(e))
pub const FN_EXC_REPR: u32 = 51; // (o) -> str  (repr(e))
pub const FN_EXC_CTX_SET: u32 = 52; // (o new, o ctx, o cause) -> o
                                    // classes slice (03.03 continuation of the append):
pub const FN_EXC_NEW: u32 = 53; // (ty, roarr) -> o   exc instance w/ args
pub const FN_CLS_NEW: u32 = 54; // (str, ty|null) -> ty  C3 single-base build
pub const FN_INSTANCE_NEW: u32 = 55; // (ty) -> o     $instance w/ empty attrs
pub const FN_CLS_CALL: u32 = 56; // (ty, roarr) -> o  instantiate + __init__
pub const FN_ATTR_GET: u32 = 57; // (o, str) -> o     S-03-9 lookup chain
pub const FN_ATTR_SET: u32 = 58; // (o, str, o) -> () S-03-10
pub const FN_CALL_OF: u32 = 59; // (o, roarr) -> o    $function | __call__ | exc
pub const FN_MRO_DICT_GET: u32 = 60; // (ty, str) -> o first dict hit along mro
pub const FN_TB_RENDER: u32 = 61; // () -> i32        stderr traceback, rc 1
                                  // ---------------------------------------------------------------------------
                                  // Leaf 03.04 prelude drivers (generators/iterators), appended after 61 —
                                  // dense, never renumbered. FN_FIRST_USER moves +7 for this block.
                                  // ---------------------------------------------------------------------------
pub const FN_GEN_SEND: u32 = 62; // (gen o, input o) -> o   PEP-342 resume
pub const FN_ITER_OF: u32 = 63; // (o iterable) -> o       iter()
pub const FN_ITER_NEXT: u32 = 64; // (o iterator) -> o     next()
pub const FN_ITER_CONTAINS: u32 = 65; // (o, o) -> i32     `in`
pub const FN_STOP_ITER: u32 = 66; // (o value, i32 empty) -> o  StopIteration throw
pub const FN_GEN_THROW: u32 = 67; // (gen o, exc o) -> o   throw-at-point
pub const FN_GEN_CLOSE: u32 = 68; // (gen o) -> ()         close/GeneratorExit
                                  // leaf 03.04b: exc_value_of — `e.value` for StopIteration instances (GE002:
                                  // `except StopIteration as e: print('SI value', e.value)`). (o, str) -> o,
                                  // same shape as attr_get — call sites use FN_ATTR_GET (no new index; the
                                  // attribute surfaces here are wired through attr_get's special-name arms).
                                  // leaf 03.03d: super() build (S-03-17 slice), appended after the 03.04
                                  // drivers — dense, never renumbered. FN_FIRST_USER moved 69 -> 70 for it.
pub const FN_SUPER_NEW: u32 = 69; // (S o, obj o, unused o) -> o  marker build
pub const FN_TYPE_OF: u32 = 70; // (o) -> o                    type(x)
                                // leaf 03.04c: drain drivers, appended after 70 — dense, never renumbered.
                                // FN_FIRST_USER moved 70 -> 73 for this block.
pub const FN_LIST_DRAIN: u32 = 71; // (iterator o) -> o ($list)
pub const FN_SUM_DRAIN: u32 = 72; // (iterator o) -> o ($int)
                                  // leaf 03.04g: dict-from-pairs driver, appended after 72 — dense, never
                                  // renumbered. FN_FIRST_USER moves 73 -> 74 for this block.
pub const FN_DICT_DRAIN: u32 = 73; // (iterator o) -> o ($dict)
                                   // leaf wasm-super: the super-object attribute walk, appended
                                   // after 73 — dense, never renumbered. FN_FIRST_USER moves
                                   // 74 -> 75 for it.
pub const FN_SUPER_MRO_GET: u32 = 74; // (o super-obj, str) -> o  lookup after the start class
                                      // leaf wasm-super: the bound-object rule for an attribute-call
                                      // receiver, appended after 74 — dense, never renumbered.
                                      // FN_FIRST_USER moves 75 -> 76 for it.
pub const FN_BOUND_OBJ: u32 = 75; // (o receiver) -> o  self for the call (null = use the args as-is)
                                  // leaf wasm-strplus: str repetition driver, appended after py_call — dense,
                                  // never renumbered. FN_FIRST_USER moves 75 -> 76 for it.
pub const FN_STR_REPEAT: u32 = 76; // (i64 count, str) -> str  's' * n
                                   // leaf wasm-w2w3 (W3): attr read with the CPython AttributeError raise on
                                   // miss, appended after FN_STR_REPEAT — dense, never renumbered. FN_FIRST_USER
                                   // moves 77 -> 78 for it.
pub const FN_ATTR_GET_EXC: u32 = 77; // (o obj, str name) -> o  attr_get + raise
                                     // ---------------------------------------------------------------------------
                                     // leaf wasm-bigint (issue #31): bigint promotion drivers, appended after
                                     // FN_ATTR_GET_EXC — dense, never renumbered. FN_FIRST_USER moves 78 -> 87.
                                     // ---------------------------------------------------------------------------
pub const FN_BIG_POW: u32 = 78; // ($bigint base, i64 exp) -> $bigint  magnitude-only pow
pub const FN_BIG_FROM_DIGITS: u32 = 79; // (ptr, len) -> $bigint  literal materialization
pub const FN_BIG_FIX: u32 = 80; // (op i32, a i64, b i64) -> o  binop overflow continuation
pub const FN_BIG_UADD_W: u32 = 81; // ($bigint, $bigint) -> $bigint  |a|+|b|
pub const FN_BIG_UMUL_W: u32 = 82; // ($bigint, $bigint) -> $bigint  |a|*|b|
pub const FN_BIG_ADDSIG: u32 = 83; // ($bigint, $bigint) -> $bigint  signed add
pub const FN_BIG_USUB_W: u32 = 84;
pub const FN_BIG_NEG: u32 = 85; // ($bigint) -> $bigint  sign-inverted copy
pub const FN_BIG_DECSTR: u32 = 86; // ($int) -> $str  full decimal print
/// leaf wasm-d9 (D9): float repr driver, appended AFTER FN_BIG_DECSTR — the
/// emit call sits last in lower.rs's prelude chain (emit order IS index
/// assignment), so 87 is the first free slot. FN_FIRST_USER moves 87 -> 88
/// in this same change; FT_F_STR=116 appends at the types.rs tail.
pub const FN_FLOAT_REPR: u32 = 87; // (f64) -> $str  float repr
/// leaf bughunt Dnew3: function repr driver, appended AFTER FN_FLOAT_REPR —
/// the emit call sits last in lower.rs's prelude chain (emit order IS index
/// assignment, so 88 is the first free slot). FN_FIRST_USER moves 88 -> 89
/// in this same change; FT_FN_REPR=117 appends at the types.rs tail.
pub const FN_FN_REPR: u32 = 88; // (o) -> $str  "<function A.m at 0x1f>"
/// leaf i43 (issue #43): the six Dragon4 bignum primitives that back the
/// shortest-round-trip float repr. They are appended AFTER FN_FN_REPR — the
/// emit calls sit last in lower.rs's prelude chain (emit order IS index
/// assignment), so 89 is the first free slot and the block owns 89..=94.
/// FN_FIRST_USER moves 89 -> 95 in this same change; FT_BN_* (118..=123)
/// append at the types.rs tail.
pub const FN_BN_SET64: u32 = 89; // (ptr i32, v i64) -> ()   cell = u64
pub const FN_BN_SHL: u32 = 90; // (ptr i32, bits i32) -> ()  cell <<= bits
pub const FN_BN_MUL10: u32 = 91; // (ptr i32) -> ()            cell *= 10
pub const FN_BN_CMP: u32 = 92; // (a i32, b i32) -> i32    -1 / 0 / 1
pub const FN_BN_SUB: u32 = 93; // (a i32, b i32) -> ()      a -= b (a >= b)
pub const FN_BN_COPY: u32 = 94; // (dst i32, src i32) -> ()  dst = src
/// First wasm function index of the EMITTED user functions (Item::FnDef /
/// Stmt::LocalDef), which follow the prelude densely. `_start` is
/// computed at emit time as FN_FIRST_USER + n_user_fns.
/// leaf wasm-strplus: str_repeat appended AFTER emit_super_mro (lower.rs) —
/// emit order IS index assignment: 76 = the next slot after FN_BOUND_OBJ(75).
/// FN_FIRST_USER moves 76 -> 77 for it.
/// leaf wasm-w2w3: attr_get_or_raise appended in emit_all AFTER tb_render —
/// FN_FIRST_USER moves 77 -> 78 for it (attr_get_or_raise is 77).
/// leaf wasm-bigint: FN_BIG_POW(78)..FN_BIG_DECSTR(86) appended after
/// attr_get_or_raise — FN_FIRST_USER 78 -> 87.
/// leaf wasm-d9 (D9): FN_FLOAT_REPR(87) appended after emit_big_drivers —
/// FN_FIRST_USER 87 -> 88.
/// leaf bughunt Dnew3: FN_FN_REPR(88) appended after float_repr —
/// FN_FIRST_USER 88 -> 89.
/// leaf i43 (issue #43): FN_BN_SET64(89)..FN_BN_COPY(94) appended after
/// fn_repr — FN_FIRST_USER 89 -> 95.
/// leaf i61 (issue #61): FN_FLOAT_PARSE(97) appended after the D10/D2 block
/// — FN_FIRST_USER 97 -> 98.
/// leaf i72c (issue #72 part 3): FN_INT_PARSE(98) appended after the float
/// driver — FN_FIRST_USER 98 -> 99.
/// NOTE: main's FN_APPEND_F64(76)/FN_FLOAT_TO_STR(77)/FN_WIDEN_128(78)
/// constants are PHANTOM — those three helpers are emitted inside emit()
/// at indices ~35-37 (emit runs first), so their const values are wrong on
/// main and any call to them traps with 'unknown function'. Found while
/// renumbering this leaf; calls never reached it because no wasm corpus
/// case printed a float. The constants need renumbering to the real
/// emit-order slots in a follow-up leaf.
/// bh-wasm D10/D2 (2026-11-29, main/T5 wave-p): big-operand binop drivers,
/// appended AFTER the bughunt tail block (FN_BN_COPY = 94) — dense append;
/// FN_FIRST_USER moves 95 -> 97.
pub const FN_BIG_OBJ_ARITH: u32 = 95; // (op i32, a o, b o) -> o  exact big-operand int arith
pub const FN_BIG_MOD_SMI: u32 = 96; // (a o, m i64) -> i64   Python % by a positive i64

/// leaf i61 (issue #61): the `float` builtin constructor driver, appended
/// AFTER the D10/D2 block — dense append; FN_FIRST_USER moves 97 -> 98.
pub const FN_FLOAT_PARSE: u32 = 97; // (o) -> o  float(...) constructor

/// leaf i72c (issue #72 part 3): the `int` BUILTIN CONSTRUCTOR driver,
/// appended AFTER FN_FLOAT_PARSE — its emit call sits last in lower.rs's
/// prelude chain (emit order IS index assignment), so 98 is the first free
/// slot. FN_FIRST_USER moves 98 -> 99 in this same change; FT_INT_PARSE=126
/// appends at the types.rs tail. Signature (o) -> o: $int identity (smi and
/// $bigint payload), bool -> 0/1, $float truncation toward zero, and the
/// CPython base-10 $str grammar (whitespace, sign, digits with '_' only
/// between digits, the 4300-digit conversion limit), with ValueError /
/// TypeError / OverflowError on CPython's exact messages.
pub const FN_INT_PARSE: u32 = 98; // (o) -> o  int(...) constructor

pub const FN_FIRST_USER: u32 = 99;

/// rt_init is index 3 (03.03 layout: 0 fd_write, 1 abort_msg, 2 proc_exit,
/// 3 rt_init — proc_exit joined the imports for the uncaught-traceback
/// boundary; every later const shifted +1 accordingly).
pub const FN_RT_INIT: u32 = 3;

/// Linear-memory scratch layout (S-07-41 print buffer + digit scratch).
/// 0..64 iovec scratch; 64..1024 reserved; 1024.. print buffer; 4096..
/// digit-assembly scratch.
pub const PRINT_BUF: i32 = 16384;
pub const DIGIT_SCRATCH: i32 = 32768;
/// leaf wasm-bigint continuation: the DECSTR limb-copy cells (i32 LE) sit
/// ABOVE the digit scratch — digits grow DOWNWARD from DIGIT_SCRATCH, so
/// the region [DIGIT_SCRATCH, LIMB_SCRATCH) stays free (4 KB = 1024 limbs).
pub const LIMB_SCRATCH: i32 = 36864;
/// leaf wasm-strplus: print-start SAVE STACK (16 i32 slots — one per nesting
/// level; a slot is only occupied while its print statement is between the
/// save and the restore emissions, and nested prints occupy HIGHER slots).
/// Print statements are never re-entered at the same depth concurrently on
/// the single-threaded slice, so 16 levels bound the deepest legal nesting.
pub const PRINT_SAVES: i32 = 33920;
/// leaf wasm-d9 (D9): float-repr FORMAT scratch — 64 bytes ABOVE every other
/// scratch block (LIMB_SCRATCH's 4 KB cell region ends at 40960; the print
/// buffer is bounded below PRINT_SAVES=33920 by design). FN_FLOAT_REPR writes
/// sign + digits + '.' + exponent (< 24 bytes since leaf i43: at most 17
/// significant digits, 3 exponent digits), then copies the used prefix into
/// the $str's GC array, so no later allocation can observe the bytes.
pub const FLOAT_SCRATCH: i32 = 40960;
/// leaf i43 (issue #43): Dragon4 bignum cells for the shortest-repr search.
/// Layout per cell: [len:u32][limb0:u32]...[limb62:u32] = 256 bytes, u32
/// little-endian limbs. A subnormal needs < 36 limbs for each of R / S / MP /
/// MM (S = 2^1076 is the widest), so 63 limbs per cell is 1.7x headroom and
/// no bounds check is emitted. R=41088 S=41344 MP=41600 MM=41856 T1=42112
/// T2/DIGITS=42624 (24 ASCII digits + pad) — all below the 2-page (128 KiB)
/// memory minimum and above every other scratch block.
pub const FXS_BN_R: i32 = 41088;
pub const FXS_BN_S: i32 = 41344;
pub const FXS_BN_MP: i32 = 41600;
pub const FXS_BN_MM: i32 = 41856;
pub const FXS_BN_T1: i32 = 42112;
pub const FXS_BN_DIGITS: i32 = 42624;
/// leaf i72c (issue #72 part 3): the `int(str)` digit staging buffer.
/// FN_INT_PARSE copies the ASCII digit run of a base-10 string here (skipping
/// the legal '_' separators) so a >i64 magnitude can be folded by the existing
/// FN_BIG_FROM_DIGITS(ptr, len) driver, which reads LINEAR memory. 4352 bytes
/// covers CPython's 4300-digit str->int conversion limit plus slack; the
/// writer is bounded (it drops digits past the cap, and the limit check raises
/// before any of them are consumed). Placed above every other scratch block
/// (FXS_BN_* ends at 42880) and well below the 128 KiB memory minimum.
pub const INT_DIGITS: i32 = 45056;
/// Cap on how many digits FN_INT_PARSE stages in INT_DIGITS: one more than the
/// 4300-digit conversion limit, so every digit the bigint path can consume is
/// present while the store stays bounded for arbitrarily long inputs.
pub const INT_DIGITS_CAP: i32 = 4301;

// ---------------------------------------------------------------------------
// $binop / $unop / $compare opcode encoding (spec S-07-45 prelude op table).
// ---------------------------------------------------------------------------

#[allow(non_snake_case)]
pub mod OPS {
    pub const ADD: i32 = 0;
    pub const SUB: i32 = 1;
    pub const MUL: i32 = 2;
    pub const DIV: i32 = 3;
    pub const FLOORDIV: i32 = 4;
    pub const MOD: i32 = 5;
    pub const POW: i32 = 6;
    pub const LSHIFT: i32 = 7;
    pub const RSHIFT: i32 = 8;
    pub const AND: i32 = 9;
    pub const XOR: i32 = 10;
    pub const OR: i32 = 11;
    pub const NEG: i32 = 12;
    pub const ABS: i32 = 13;
    pub const INVERT: i32 = 14;
    pub const BOOL: i32 = 15;
    pub const NOT: i32 = 16;

    pub const EQ: i32 = 0;
    pub const NE: i32 = 1;
    pub const LT: i32 = 2;
    pub const LE: i32 = 3;
    pub const GT: i32 = 4;
    pub const GE: i32 = 5;
    /// `in` (dict membership is the only container op this leaf lowers).
    pub const IN: i32 = 6;
}
