# R96 SETITEM CENSUS — live ground truth (oracle + disasm), 2026-12-28

## Oracle census (ctypes in-process, /Users/caimlas/.venv/bin/python, numpy 2.4.3,
## stock .so 700142ac re-verified by sha256 before the census)

The OBJECT DType's dt_slots block, read off `np.dtype(object)`:
- descr+0x8 ob_type = the wrapped ObjectDType meta; meta flags=0x1, type_num=17
- [meta+0x3c8] dt_slots, words +0xd0..+0x168, dladdr-named:
  - +0x110 = **0x0 (UNUSED)**
  - +0x118 = `_OBJECT_getitem` (0x17ea4 rel — R94-verified)
  - **+0x120 = `_OBJECT_legacy_setitem` (0x17ed4 rel)** — the setitem word
  - +0x128 copyswapn, +0x130 copyswap, +0x138 compare, +0x140 argmax,
    +0x148 OBJECT_dot, +0x160 nonzero, +0x168 fill

## WIP premise DISPROVED (both halves)
1. "+0x110 = setitem": FALSE — +0x110 reads 0x0 on the oracle. The R96 WIP
   wire (walk_slots+0x110 := _OBJECT_setitem) would have written a DEAD
   word and left the real setitem word (+0x120) at 0.
2. "setitem = _OBJECT_setitem (0xdc24)": FALSE for dt_slots — 0xdc24 is
   nm-verified present but is the ndim-1 SETITEM fallback fn; it NEVER
   occupies a dt_slots word. The dt_slots setitem is _OBJECT_legacy_setitem
   (0x17ed4), one slot above getitem.

## Disasm corroboration (stock .so, otool -tV first-hand)
- The any->object cast WRITE loop `strided_to_strided_any_to_object`
  (@0x10d214) reads the WRITE callback from **auxdata+0x28**
  (`ldr x8,[x20,#0x28]; blr x8` @0x10d27c) — the sibling of the
  R94-decoded auxdata+0x20 getitem read; that auxdata block is built in
  `any_to_object_get_loop` (@0x10d09c), which fills [+0x20] from
  [meta+0x3c8 -> +0x118] (the R94 decode, unchanged) and fills the
  +0x28-adjacent words from the same dt_slots shape — the setitem word
  lands there from dt_slots+0x120 on a real image.
- `_PyArray_MatrixProduct2` (@0x133e00) OBJECT-mis-resolution named:
  `bl _PyArray_ObjectType` (@0x133e44) — PyArray_ObjectType's dispatch
  (dtype-agnostic) yields 0x19 (NPY_OBJECT) when
  `_discover_dtype_from_pyobject` (@0xd4bf8) declines: its first probe is
  `[meta+0x3b8] is_known_scalar_type` (dt_slots+0x8), which the WALK-SHELL
  (0x200 zeroed) answers 0 → cbz skip → x0 stays None → PyArray_ObjectType
  answers its default... the scalar-family default (NPY_DEFAULT_TYPE 0xc
  for the float32 ndarray case) then misroutes — the mis-resolution point
  is **_discover_dtype_from_pyobject's is_known_scalar_type decline on the
  walk-slots shell**, NOT MatrixProduct2 itself.
