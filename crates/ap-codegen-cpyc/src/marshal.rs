//! marshal v5 writer (subset), byte-compatible with CPython 3.14's
//! `marshal.dumps` for the object shapes the cpyc emitter produces.
//!
//! Field orders verified against CPython 3.14.7 `Python/marshal.c` and by
//! round-tripping oracle dumps (see plans/cpyc/DESIGN.md §2):
//! - TYPE_CODE 'c' (+FLAG_REF): 5× i32 then 11 objects + i32 firstlineno
//! - interned strings: 'Z' (short ascii, <256), 'A' (ascii), 't' (utf8),
//!   all +FLAG_REF (marshal always ref-flags interned strings)
//! - plain strings: 'z' (short ascii), 'a' (ascii), 'u' (utf8)
//! - ints: TYPE_INT 'i' when the value fits i32, else TYPE_LONG 'l'
//!   (u32 digit-count with sign folded into the count's sign bit, then
//!   15-bit digits LE — verified against a 41-digit const)
//! - floats: TYPE_BINARY_FLOAT 'g' (8 bytes LE)
//! - bytes: TYPE_STRING 's' (no ref flag observed on unique bytes consts;
//!   we never flag bytes)
//! - tuples: TYPE_SMALL_TUPLE ')' when len < 256, else TYPE_TUPLE '('
//! - singletons: 'N' 'T' 'F' '.'
//! - refs: TYPE_REF 'r' + i32 index
//!
//! Ref-table policy (static, matching observed oracle dumps): every object
//! placed in the ref table gets FLAG_REF; code objects and interned strings
//! always join the table; tuples/singletons/ints/floats/bytes never do.
//! The loader accepts either choice for code objects (`0x63` vs `0xe3`
//! both observed in oracle dumps), so a uniform 0xe3 is safe.

use std::collections::HashMap;

pub const TYPE_NULL: u8 = b'0';
pub const TYPE_NONE: u8 = b'N';
pub const TYPE_TRUE: u8 = b'T';
pub const TYPE_FALSE: u8 = b'F';
pub const TYPE_ELLIPSIS: u8 = b'.';
pub const TYPE_STOPITER: u8 = b'S';
pub const TYPE_INT: u8 = b'i';
pub const TYPE_LONG: u8 = b'l';
pub const TYPE_FLOAT_BIN: u8 = b'g';
pub const TYPE_STRING: u8 = b's';
pub const TYPE_UNICODE: u8 = b'u';
pub const TYPE_ASCII: u8 = b'a';
pub const TYPE_INTERNED: u8 = b't';
pub const TYPE_ASCII_INTERNED: u8 = b'A';
pub const TYPE_SHORT_ASCII: u8 = b'z';
pub const TYPE_SHORT_ASCII_INTERNED: u8 = b'Z';
pub const TYPE_SMALL_TUPLE: u8 = b')';
pub const TYPE_TUPLE: u8 = b'(';
pub const TYPE_CODE: u8 = b'c';
pub const TYPE_REF: u8 = b'r';
pub const FLAG_REF: u8 = 0x80;

/// One marshalable value. Code objects recurse.
#[derive(Debug, Clone)]
pub enum MValue {
    None,
    Bool(bool),
    Ellipsis,
    Int(i64),
    BigInt(String), // decimal digits as written
    Float(f64),
    Str(String),
    Bytes(Vec<u8>),
    Tuple(Vec<MValue>),
    /// slice(start, stop, step) const — TYPE_SLICE ':' (marshal v5+).
    Slice(Box<MValue>, Box<MValue>, Box<MValue>),
    Code(Box<MCode>),
}

/// A marshalable code object (fields in marshal write order).
#[derive(Debug, Clone)]
pub struct MCode {
    pub argcount: u32,
    pub posonlyargcount: u32,
    pub kwonlyargcount: u32,
    pub stacksize: u32,
    pub flags: u32,
    pub code: Vec<u8>,
    pub consts: Vec<MValue>,
    pub names: Vec<String>,
    pub localsplusnames: Vec<String>,
    pub localspluskinds: Vec<u8>,
    pub filename: String,
    pub name: String,
    pub qualname: String,
    pub firstlineno: u32,
    pub linetable: Vec<u8>,
    pub exceptiontable: Vec<u8>,
}

#[derive(Default)]
pub struct MarshalWriter {
    out: Vec<u8>,
    refs: HashMap<RcKey, u32>,
    next_ref: u32,
}

/// Hashable identity key for the ref table. Marshal refs are pointer
/// identity in CPython; our writer refs only interned strings (by content)
/// and code objects (by position), so content identity is exact here.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum RcKey {
    Str(String),
    Code(usize), // caller-assigned stable id
}

impl MarshalWriter {
    pub fn new() -> Self {
        Self::default()
    }

    fn w8(&mut self, b: u8) {
        self.out.push(b);
    }

    fn w32(&mut self, v: u32) {
        self.out.extend_from_slice(&v.to_le_bytes());
    }

    fn wi32(&mut self, v: i32) {
        self.out.extend_from_slice(&v.to_le_bytes());
    }

    /// 15-bit digit count with sign folded into the count's sign.
    fn w_bigint(&mut self, dec: &str) {
        // Parse decimal digits into 15-bit limbs via repeated division.
        let neg = dec.starts_with('-');
        let digits_str = if neg { &dec[1..] } else { dec };
        let mut limbs: Vec<u8> = digits_str
            .bytes()
            .rev() // least-significant first
            .map(|b| b - b'0')
            .collect::<Vec<_>>();
        // Decimal digit vector -> base 32768 limbs.
        let mut out_limbs: Vec<u16> = Vec::new();
        while !limbs.is_empty() {
            // trim leading zeros (high end)
            while limbs.last() == Some(&0) {
                limbs.pop();
            }
            if limbs.is_empty() {
                break;
            }
            let mut rem: u32 = 0;
            for byte in limbs.iter_mut().rev() {
                let cur = rem * 10 + *byte as u32;
                *byte = (cur / 32768) as u8;
                rem = cur % 32768;
            }
            out_limbs.push(rem as u16);
        }
        let n = out_limbs.len() as i32;
        if neg {
            self.wi32(-n);
        } else if n == 0 {
            self.wi32(0);
        } else {
            self.wi32(n);
        }
        for limb in out_limbs {
            self.out.extend_from_slice(&limb.to_le_bytes());
        }
    }

    fn w_sized(&mut self, n: usize, bytes: &[u8]) {
        self.w32(n as u32);
        self.out.extend_from_slice(bytes);
    }

    fn w_string_payload(&mut self, interned: bool, s: &str) {
        let bytes = s.as_bytes();
        let is_ascii = s.is_ascii();
        let len = s.len();
        if is_ascii {
            if len < 256 {
                let t = if interned {
                    TYPE_SHORT_ASCII_INTERNED
                } else {
                    TYPE_SHORT_ASCII
                };
                self.w8(t | flag_ref_if(interned));
                self.w8(len as u8);
                self.out.extend_from_slice(bytes);
            } else {
                let t = if interned {
                    TYPE_ASCII_INTERNED
                } else {
                    TYPE_ASCII
                };
                self.w8(t | flag_ref_if(interned));
                self.w_sized(len, bytes);
            }
        } else {
            let t = if interned {
                TYPE_INTERNED
            } else {
                TYPE_UNICODE
            };
            self.w8(t | flag_ref_if(interned));
            self.w_sized(len, bytes);
        }
    }

    pub fn write_value(&mut self, v: &MValue, code_id: usize) {
        match v {
            MValue::None => self.w8(TYPE_NONE),
            MValue::Bool(true) => self.w8(TYPE_TRUE),
            MValue::Bool(false) => self.w8(TYPE_FALSE),
            MValue::Ellipsis => self.w8(TYPE_ELLIPSIS),
            MValue::Int(i) => {
                if *i >= i32::MIN as i64 && *i <= i32::MAX as i64 {
                    self.w8(TYPE_INT);
                    self.wi32(*i as i32);
                } else {
                    self.w8(TYPE_LONG);
                    self.w_bigint(&i.to_string());
                }
            }
            MValue::BigInt(dec) => {
                self.w8(TYPE_LONG);
                self.w_bigint(dec);
            }
            MValue::Float(f) => {
                self.w8(TYPE_FLOAT_BIN);
                self.out.extend_from_slice(&f.to_bits().to_le_bytes());
            }
            MValue::Str(s) => {
                // Compile() interns every string const + all names; matches
                // oracle dumps (probed: 'Z' for short ascii consts).
                self.write_interned(s);
            }
            MValue::Bytes(b) => {
                self.w8(TYPE_STRING);
                self.w_sized(b.len(), b);
            }
            MValue::Slice(a, b, c) => {
                self.w8(b':');
                self.write_value(a, code_id);
                self.write_value(b, code_id);
                self.write_value(c, code_id);
            }
            MValue::Tuple(items) => {
                if items.len() < 256 {
                    self.w8(TYPE_SMALL_TUPLE);
                    self.w8(items.len() as u8);
                } else {
                    self.w8(TYPE_TUPLE);
                    self.w32(items.len() as u32);
                }
                for item in items {
                    self.write_value(item, code_id);
                }
            }
            MValue::Code(c) => {
                let key = RcKey::Code(code_id);
                self.w8(TYPE_CODE | FLAG_REF);
                self.refs.insert(key, self.next_ref);
                self.next_ref += 1;
                self.write_code_body(c, code_id + 1);
            }
        }
    }

    pub fn write_interned(&mut self, s: &str) {
        let key = RcKey::Str(s.to_string());
        if let Some(idx) = self.refs.get(&key).copied() {
            self.w8(TYPE_REF);
            self.wi32(idx as i32);
            return;
        }
        self.w_string_payload(true, s);
        self.refs.insert(key, self.next_ref);
        self.next_ref += 1;
    }

    fn write_code_body(&mut self, c: &MCode, base_id: usize) {
        self.wi32(c.argcount as i32);
        self.wi32(c.posonlyargcount as i32);
        self.wi32(c.kwonlyargcount as i32);
        self.wi32(c.stacksize as i32);
        self.wi32(c.flags as i32);
        // co_code bytes: flagged (allocated) like every other ref'd object
        self.w8(TYPE_STRING | FLAG_REF);
        self.next_ref += 1;
        self.w_sized(c.code.len(), &c.code);
        // consts
        self.write_value(&MValue::Tuple(c.consts.clone()), base_id);
        // names (interned tuple)
        self.write_interned_tuple(&c.names, base_id);
        // localsplusnames
        self.write_interned_tuple(&c.localsplusnames, base_id);
        // localspluskinds: bytes (flagged, ref slot allocated)
        self.w8(TYPE_STRING | FLAG_REF);
        self.next_ref += 1;
        self.w_sized(c.localspluskinds.len(), &c.localspluskinds);
        // filename, name, qualname (interned)
        self.write_interned(&c.filename);
        self.write_interned(&c.name);
        self.write_interned(&c.qualname);
        self.wi32(c.firstlineno as i32);
        // linetable
        self.w8(TYPE_STRING | FLAG_REF);
        self.next_ref += 1;
        self.w_sized(c.linetable.len(), &c.linetable);
        // exceptiontable
        self.w8(TYPE_STRING | FLAG_REF);
        self.next_ref += 1;
        self.w_sized(c.exceptiontable.len(), &c.exceptiontable);
    }

    fn write_interned_tuple(&mut self, names: &[String], _base_id: usize) {
        if names.len() < 256 {
            self.w8(TYPE_SMALL_TUPLE);
            self.w8(names.len() as u8);
        } else {
            self.w8(TYPE_TUPLE);
            self.w32(names.len() as u32);
        }
        for n in names {
            self.write_interned(n);
        }
    }

    pub fn finish(self) -> Vec<u8> {
        self.out
    }
}

const fn flag_ref_if(interned: bool) -> u8 {
    if interned {
        FLAG_REF
    } else {
        0
    }
}

/// Build the 16-byte .pyc header: magic, flags=0, mtime=0, size=0
/// (byte-stable, loadable by direct execution — probed on 3.14.7).
pub fn pyc_header() -> [u8; 16] {
    let mut h = [0u8; 16];
    h[..4].copy_from_slice(&crate::opcodes::MAGIC_314);
    h
}

/// Marshal the whole module code object into the final .pyc bytes.
pub fn marshal_pyc(module_code: &MCode) -> Vec<u8> {
    let mut w = MarshalWriter::new();
    w.write_value(&MValue::Code(Box::new(module_code.clone())), 0);
    let mut out = Vec::new();
    out.extend_from_slice(&pyc_header());
    out.extend_from_slice(&w.finish());
    out
}
