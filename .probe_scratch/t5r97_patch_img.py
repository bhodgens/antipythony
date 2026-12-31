import os, re
WT = "/Volumes/tmp/apwt/t5r97"
p = os.path.join(WT, "crates/ap-ce/src/numpy_image.rs")
s = open(p).read()

# 1. const
s = s.replace(
"""pub const V243_OBJECT_LEGACY_SETITEM: usize = 0x17ed4;""",
"""pub const V243_OBJECT_LEGACY_SETITEM: usize = 0x17ed4;
/// gh #600 R97 census (oracle ctypes + dladdr + otool first-hand): the
/// legacy numeric dt_slots +0x8 words carry TWO shared fns —
/// `python_builtins_are_known_scalar_types` (float32/float64/uint8/bool/
/// object) and `signed_integers_is_known_scalar_types` (int8/int64; falls
/// back to PyType_IsSubtype against the LONG ArrType static). The probe
/// site _discover_dtype_from_pyobject @0xd4c2c-0xd4c40 CALLS the word
/// (x0 = the meta arg — UNUSED by both bodies — x1 = [pyobj+0x8] the
/// scalar's ob_type TYPE word; w0 npy_bool nonzero = ACCEPT)."""
)
s = s.replace(
"""pub const V243_OBJECT_GETITEM: usize = 0x17ea4;""",
"""pub const V243_OBJECT_GETITEM: usize = 0x17ea4;
/// The float32-family dt_slots +0x8 is_known_scalar_type (R97 census:
/// dladdr-named on the live 700142ac image; the shared
/// python-builtins band fn — the walk-slots shell's +0x8 wire source).
pub const V243_BUILTINS_IS_KNOWN_SCALAR_TYPE: usize = 0x1084c0;
/// The signed-integers family dt_slots +0x8 (int8/int64; the subtype-walk
/// band fn). The census pairs this with the builtins fn — the shell
/// carries BOTH (the probe CALLS the +0x8 word; numpy's own families
/// differ per band).
pub const V243_SIGNED_IS_KNOWN_SCALAR_TYPE: usize = 0x108df0;"""
)

# 2. Offsets struct fields
s = s.replace(
"""    pub object_setitem: usize,""",
"""    pub object_setitem: usize,
    /// The float32-family dt_slots +0x8 is_known_scalar_type fn (R97).
    pub builtins_is_known_scalar_type: usize,
    /// The signed-integers-family dt_slots +0x8 fn (R97).
    pub signed_is_known_scalar_type: usize,"""
)

# 3. DEFAULTS
s = s.replace(
"""    object_setitem: V243_OBJECT_LEGACY_SETITEM,""",
"""    object_setitem: V243_OBJECT_LEGACY_SETITEM,
    builtins_is_known_scalar_type: V243_BUILTINS_IS_KNOWN_SCALAR_TYPE,
    signed_is_known_scalar_type: V243_SIGNED_IS_KNOWN_SCALAR_TYPE,"""
)

# 4. symtab: extend want array 12 -> 14, add names, wire into Offsets build
s = s.replace(
"""    let mut want: [Option<usize>; 12] = [None; 12];
    // names: 0 LONG_Descr 1 PyLongArrType_Type 2 PyArrayDTypeMeta_Type
    //        3 PyArrayDescr_TypeFull 4 wrap prototype 5 pylongdtype_slots
    //        6 __global_pytype_to_type_dict 7 discover 8 object_arrtype_call
    //        9 BOOL_Descr 10 OBJECT_getitem 11 OBJECT_legacy_setitem""",
"""    let mut want: [Option<usize>; 14] = [None; 14];
    // names: 0 LONG_Descr 1 PyLongArrType_Type 2 PyArrayDTypeMeta_Type
    //        3 PyArrayDescr_TypeFull 4 wrap prototype 5 pylongdtype_slots
    //        6 __global_pytype_to_type_dict 7 discover 8 object_arrtype_call
    //        9 BOOL_Descr 10 OBJECT_getitem 11 OBJECT_legacy_setitem
    //        12 builtins_is_known_scalar_type 13 signed_is_known_scalar_type"""
)
s = s.replace(
"""            "_BOOL_Descr" => want[9] = Some(value),""",
"""            "_BOOL_Descr" => want[9] = Some(value),
            "_python_builtins_are_known_scalar_types" => {
                want[12] = Some(value);
            }
            "_signed_integers_is_known_scalar_types" => {
                want[13] = Some(value);
            }"""
)
s = s.replace(
"""        object_setitem: get(11, V243_OBJECT_LEGACY_SETITEM),""",
"""        object_setitem: get(11, V243_OBJECT_LEGACY_SETITEM),
        builtins_is_known_scalar_type: get(12, V243_BUILTINS_IS_KNOWN_SCALAR_TYPE),
        signed_is_known_scalar_type: get(13, V243_SIGNED_IS_KNOWN_SCALAR_TYPE),"""
)

# 5. accessor fns
s = s.replace(
"""pub fn object_setitem() -> usize {
    offs().object_setitem
}""",
"""pub fn object_setitem() -> usize {
    offs().object_setitem
}
pub fn builtins_is_known_scalar_type() -> usize {
    offs().builtins_is_known_scalar_type
}
pub fn signed_is_known_scalar_type() -> usize {
    offs().signed_is_known_scalar_type
}"""
)

open(p, "w").write(s)
print("numpy_image.rs patched OK")
