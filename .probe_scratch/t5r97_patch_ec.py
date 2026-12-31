import os
WT = "/Volumes/tmp/apwt/t5r97"
p = os.path.join(WT, "crates/ap-ce/src/exports_containers.rs")
s = open(p).read()

a = """    // gh #600 R96 — the ObjectDType legacy-setitem wire (+0x120; the
    // object-cast temp WRITE path) rides the same seam.
    crate::state::wire_objsetitem(walk_slots);"""
r = """    // gh #600 R96 — the ObjectDType legacy-setitem wire (+0x120; the
    // object-cast temp WRITE path) rides the same seam.
    crate::state::wire_objsetitem(walk_slots);
    // gh #600 R97 — the dt_slots+0x8 is_known_scalar_type wire (the
    // _discover_dtype_from_pyobject FIRST probe; the OBJECT-dtype
    // mis-resolution fix) rides the same seam.
    crate::state::wire_is_known_scalar_type(walk_slots);"""
assert a in s
s = s.replace(a, r, 1)
open(p, "w").write(s)
print("exports_containers.rs patched OK")
