//! 3.14 opcode numbers + inline-cache unit counts (probed against the live
//! 3.14.7 oracle `opcode.opmap` / `opcode._inline_cache_entries`, 2026-12-12).
//! Magic 3627 = bytes `2b 0e 0d 0a`.

/// `importlib.util.MAGIC_NUMBER` for CPython 3.14 (LE u16 3627 + `\r\n`).
pub const MAGIC_314: [u8; 4] = [0x2b, 0x0e, 0x0d, 0x0a];

/// .pyc header size (magic + u32 flags + u32 mtime + u32 source size).
pub const PYC_HEADER_LEN: usize = 16;

// Opcode numbers (3.14).
pub const RESUME: u8 = 128;
pub const LOAD_SMALL_INT: u8 = 94;
pub const LOAD_CONST: u8 = 82;
pub const LOAD_NAME: u8 = 93;
pub const STORE_NAME: u8 = 116;
pub const DELETE_NAME: u8 = 65;
pub const LOAD_GLOBAL: u8 = 92;
pub const STORE_GLOBAL: u8 = 115;
pub const DELETE_GLOBAL: u8 = 64;
pub const LOAD_FAST_BORROW: u8 = 86;
pub const LOAD_FAST_BORROW_LOAD_FAST_BORROW: u8 = 87;
pub const LOAD_FAST_CHECK: u8 = 88;
pub const LOAD_FAST: u8 = 84;
pub const STORE_FAST: u8 = 112;
pub const DELETE_FAST: u8 = 63;
pub const STORE_FAST_LOAD_FAST: u8 = 113;
pub const STORE_FAST_STORE_FAST: u8 = 114;
pub const LOAD_FAST_LOAD_FAST: u8 = 89;
pub const LOAD_FAST_AND_CLEAR: u8 = 85;
pub const LOAD_DEREF: u8 = 83;
pub const STORE_DEREF: u8 = 111;
pub const DELETE_DEREF: u8 = 62;
pub const LOAD_FROM_DICT_OR_DEREF: u8 = 90;
pub const MAKE_CELL: u8 = 97;
pub const COPY_FREE_VARS: u8 = 60;
pub const LOAD_ATTR: u8 = 80;
pub const STORE_ATTR: u8 = 110;
pub const DELETE_ATTR: u8 = 61;
pub const PUSH_NULL: u8 = 33;
pub const CALL: u8 = 52;
pub const CALL_KW: u8 = 55;
pub const CALL_FUNCTION_EX: u8 = 4;
pub const RETURN_VALUE: u8 = 35;
pub const RETURN_GENERATOR: u8 = 34;
pub const YIELD_VALUE: u8 = 120;
pub const YIELD_FROM: u8 = 0; // 3.14 uses SEND/END_SEND/CLEANUP_THROW shapes; not in v1
pub const SEND: u8 = 106;
pub const END_SEND: u8 = 10;
pub const CLEANUP_THROW: u8 = 7;
pub const GET_YIELD_FROM_ITER: u8 = 19;
pub const CALL_INTRINSIC_1: u8 = 53;
pub const INTRINSIC_STOPITERATION_ERROR: u32 = 3;
pub const BINARY_OP: u8 = 44;
pub const UNARY_NEGATIVE: u8 = 41;
pub const UNARY_NOT: u8 = 42;
pub const UNARY_INVERT: u8 = 40;
pub const TO_BOOL: u8 = 39;
pub const COMPARE_OP: u8 = 56;
pub const CONTAINS_OP: u8 = 57;
pub const IS_OP: u8 = 74;
pub const POP_JUMP_IF_FALSE: u8 = 100;
pub const POP_JUMP_IF_TRUE: u8 = 103;
pub const POP_JUMP_IF_NONE: u8 = 101;
pub const POP_JUMP_IF_NOT_NONE: u8 = 102;
pub const JUMP_FORWARD: u8 = 77;
pub const JUMP_BACKWARD: u8 = 75;
pub const JUMP_BACKWARD_NO_INTERRUPT: u8 = 76;
pub const NOT_TAKEN: u8 = 28;
pub const NOP: u8 = 27;
pub const GET_ITER: u8 = 16;
pub const FOR_ITER: u8 = 70;
pub const END_FOR: u8 = 9;
pub const POP_ITER: u8 = 30;
pub const POP_TOP: u8 = 31;
pub const BUILD_TUPLE: u8 = 51;
pub const BUILD_LIST: u8 = 46;
pub const BUILD_SET: u8 = 48;
pub const BUILD_MAP: u8 = 47;
pub const BUILD_SLICE: u8 = 49;
pub const BUILD_STRING: u8 = 50;
pub const LIST_APPEND: u8 = 78;
pub const SET_ADD: u8 = 107;
pub const MAP_ADD: u8 = 98;
pub const LIST_EXTEND: u8 = 79;
pub const SET_UPDATE: u8 = 109;
pub const DICT_MERGE: u8 = 66;
pub const DICT_UPDATE: u8 = 67;
pub const UNPACK_SEQUENCE: u8 = 119;
pub const UNPACK_EX: u8 = 118;
pub const COPY: u8 = 59;
pub const SWAP: u8 = 117;
pub const STORE_SUBSCR: u8 = 38;
pub const DELETE_SUBSCR: u8 = 8;
pub const BINARY_SLICE: u8 = 1;
pub const STORE_SLICE: u8 = 37;
pub const MAKE_FUNCTION: u8 = 23;
pub const SET_FUNCTION_ATTRIBUTE: u8 = 108;
pub const LOAD_BUILD_CLASS: u8 = 21;
pub const LOAD_LOCALS: u8 = 22;
pub const IMPORT_NAME: u8 = 73;
pub const IMPORT_FROM: u8 = 72;
pub const IMPORT_STAR: u8 = 0; // not in v1
pub const SETUP_ANNOTATIONS: u8 = 36;
pub const PUSH_EXC_INFO: u8 = 32;
pub const POP_EXCEPT: u8 = 29;
pub const CHECK_EXC_MATCH: u8 = 6;
pub const CHECK_EG_MATCH: u8 = 5;
pub const RAISE_VARARGS: u8 = 104;
pub const RERAISE: u8 = 105;
pub const EXIT_INIT_CHECK: u8 = 11;
pub const FORMAT_SIMPLE: u8 = 12;
pub const FORMAT_WITH_SPEC: u8 = 13;
pub const CONVERT_VALUE: u8 = 58;
pub const INTERPRETER_EXIT: u8 = 20;

/// Inline-cache units per opcode (`opcode._inline_cache_entries` on 3.14).
/// A "unit" is 2 bytes: opcode byte + oparg byte.
pub fn cache_units(op: u8) -> usize {
    match op {
        LOAD_GLOBAL | STORE_ATTR => 4,
        BINARY_OP => 5,
        CALL | CALL_KW => 3,
        LOAD_ATTR => 9,
        COMPARE_OP | CONTAINS_OP | FOR_ITER | JUMP_BACKWARD | UNPACK_SEQUENCE | STORE_SUBSCR
        | SEND => 1,
        POP_JUMP_IF_FALSE | POP_JUMP_IF_TRUE | POP_JUMP_IF_NONE | POP_JUMP_IF_NOT_NONE => 1,
        TO_BOOL => 3,
        _ => 0,
    }
}

/// Total unit size of one instruction (opcode + oparg + caches).
pub fn instr_units(op: u8) -> usize {
    1 + cache_units(op)
}

/// BINARY_OP sub-opargs (NB_ opargs from the 3.14 opcode module, probed).
pub const BINOP_ADD: u32 = 0;
pub const BINOP_AND: u32 = 1;
pub const BINOP_FLOORDIV: u32 = 2;
pub const BINOP_LSHIFT: u32 = 3;
pub const BINOP_MATRIX_MULTIPLY: u32 = 4;
pub const BINOP_MULTIPLY: u32 = 5;
pub const BINOP_REMAINDER: u32 = 6;
pub const BINOP_OR: u32 = 7;
pub const BINOP_POWER: u32 = 8;
pub const BINOP_RSHIFT: u32 = 9;
pub const BINOP_SUBTRACT: u32 = 10;
pub const BINOP_TRUE_DIVIDE: u32 = 11;
pub const BINOP_XOR: u32 = 12;
pub const BINOP_INPLACE_ADD: u32 = 13;
pub const BINOP_INPLACE_AND: u32 = 14;
pub const BINOP_INPLACE_FLOORDIV: u32 = 15;
pub const BINOP_INPLACE_LSHIFT: u32 = 16;
pub const BINOP_INPLACE_MATRIX_MULTIPLY: u32 = 17;
pub const BINOP_INPLACE_MULTIPLY: u32 = 18;
pub const BINOP_INPLACE_REMAINDER: u32 = 19;
pub const BINOP_INPLACE_OR: u32 = 20;
pub const BINOP_INPLACE_POWER: u32 = 21;
pub const BINOP_INPLACE_RSHIFT: u32 = 22;
pub const BINOP_INPLACE_SUBTRACT: u32 = 23;
pub const BINOP_INPLACE_TRUE_DIVIDE: u32 = 24;
pub const BINOP_INPLACE_XOR: u32 = 25;
pub const BINOP_SUBSCR: u32 = 26;

/// COMPARE_OP opargs on 3.14: `oparg = cmp_idx << 5 | rest`, plus a 0x10
/// hint bit when the result feeds a POP_JUMP_IF_* (probed pairs:
/// statement context vs `if` context: < 2/18, <= 42/58, == 72/88,
/// != 103/119, > 132/148, >= 172/188).
pub fn compare_oparg(cmp_idx: usize, jump_hint: bool) -> u32 {
    let rest: u32 = match cmp_idx {
        0 => 2,  // <
        1 => 10, // <=
        2 => 8,  // ==
        3 => 7,  // !=
        4 => 4,  // >
        5 => 12, // >=
        _ => 0,  // caller never passes beyond 6 ops
    };
    (cmp_idx as u32) << 5 | rest | if jump_hint { 0x10 } else { 0 }
}

// localsplus kind flag bits (probed: `def f(a, b=2, *args, c, d=4, **kw)`
// marshalled kinds = 26 26 24 24 2a 2c).
pub const KIND_ARG_POS: u8 = 0x02;
pub const KIND_ARG_KW: u8 = 0x04;
pub const KIND_ARG_VAR: u8 = 0x08;
pub const KIND_HIDDEN: u8 = 0x10;
pub const KIND_LOCAL: u8 = 0x20;
pub const KIND_CELL: u8 = 0x40;
pub const KIND_FREE: u8 = 0x80;

// co_flags bits.
pub const CO_OPTIMIZED: u32 = 0x1;
pub const CO_NEWLOCALS: u32 = 0x2;
pub const CO_VARARGS: u32 = 0x4;
pub const CO_VARKEYWORDS: u32 = 0x8;
pub const CO_NESTED: u32 = 0x10;
pub const CO_GENERATOR: u32 = 0x20;
pub const CO_COROUTINE: u32 = 0x80;
pub const CO_METHOD: u32 = 0x8000000;
