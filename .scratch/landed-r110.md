# R110 landed - the float-band census; the ndarray subscript surface;
the wall re-priced to PyArray_Pack's float walk (2026-12-29, main @
8c3932d78)

Landed 8c3932d78 (cherry-picked f97c16a65, linear, fmt-clean, gh650
15/0 + gh655 20/20 re-verified, push verified).

## The round's headline: the int-vs-float diff named; subscript lands
THE CENSUS (APX_CE_R110_CENSUS, read-only): R109's 'casting-impl tables
unwired for float families' premise DISPROVED - the f64 slots +0x60
ArrayMethod is POPULATED and content byte-identical-shaped to the
oracle; +0x68 dict and +0x148 family-distinct words live; setitem +0x30
wired for both bands. THE REAL INT/FLOAT DIFF (disasm first-hand,
_cblas_matrixproduct + _PyArray_FillWithScalar): the float families'
assign path is bzero-scratch -> PyArray_Pack -> raw_array_assign_scalar
- the f64/f32 PACK declines on this half-applied image (the R77
PACK-band seam) and the scratch scalar stays ZERO, so the C fill
diligently copies ZEROS over any prior store; ints take the inline
VecDot lane and never run that path. Live ARRWORD proof: the f64 buffer
carries 7.0 at the fill fn's entry and 0.0 at the very next crossing
(R107/R108 faces disproved as the author by face bisect), while the
i64 buffer keeps 0x7 across every crossing (e.dot(e)==98 oracle-exact
end-to-end).

THE SUBSCRIPT SURFACE LANDS (APX_CE_R110_SUBSCRIPT +
r110_ndarray_getitem + the methods.rs integer-indexing arm): the minted
ndarray token answers a[0] by reading NUMPY'S OWN buffer at
[mint+0x10]+idx*elsize per the descr decode (tn@+0x1c, elsize@+0x28;
+0x18 carries nd in the LOW half - 0x900000001 for 1-D, pinned this
round), negative-index normalized, fault-free. A/B: ON =
e[0]/e[1]/e[-1]==7==oracle, f[0]/g[0]==0.0 (honest buffer bytes);
OFF = the not-subscriptable TypeError.

## Named wall + R111 priced
PyArray_Pack's f64/f32 walk declines on this half-applied image - R111
priced: census PyArray_Pack's descr->dt_slots->setitem walk in-product
vs oracle, then wire/mirror the pack band behind probe-before-STORE.

Battery 108/0 clean serialized; dtypes band 17==17 record stands; stock
.so 700142ac; fmt clean. Gates stay OFF (honesty rule).
