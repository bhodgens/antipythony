# R82 landed - the copy-meta flags wire; the decline author named (DescrNew product) (2026-12-27, main @ a80791dd)

Landed a80791dd (cherry-picked f75b6a9d from fix/t5-r82, linear,
fmt-clean, push verified). The chain's honest state: the copy-meta flags
wire is live and stable (6 consecutive clean all-faces-ON runs, zero
faults), x.dot(x) executes - and the deterministic stop REMAINS the
NPY_DT_is_legacy decline at __init__.py:822. The decline author is NOW
NAMED: the dot RESULT descr is a PyArray_DescrNew product whose ob_type
= copy->ob_type = &PyArrayDescr_TypeFull (byte 2, bit0 clear → the
user-dtype decline). R82's copy wire covers the BAND statics' copy-meta;
the DescrNew RESULT product is numpy's own mint, constructed C-side.

## What landed (R82, four levers A/B'd live)
1. dtf+0x3c0 := 9 byte-store: NET-HARMFUL, reverted (import dies earlier
   at _type_aliases; bit1 is load-bearing).
2. dtf bit0-set + static+0x3c8 rewire: re-opened the R79/R80
   set_typeinfo wrap crash, reverted.
3. LANDED: copy+0x3c0 := 9 wire ONLY (17 wires/run stable, in
   writable_descr_copy_for under APX_CE_R82_RESULTFLAGS) + the
   walk-shell +0x3c0 := 9 + the post-exec re-wire arm + the census arms.
GROUND TRUTH: PyArray_ObjectType @e8884 reads ldrb [x8,#0x3c0] where x8
= descr->ob_type(+0x8) - the descr TYPEOBJ word is the numpy-1.x layout
on this image (the R76/R81 naming corrected); the oracle ctypes census
reads descr->ob_type = the WRAPPED DTypeMeta (flags byte 9).

## The honest verdict
6 consecutive clean all-faces-ON runs (crash-free only) - the probe does
NOT reach NUMPY-OK. Gate NOT flipped. Battery 108/0; fmt clean; .so
stock.

## R83 priced
Intercept the DescrNew product (give the result descr the flags/live-meta
posture at its construction seam) or give dtf a full live-meta twin.
Byte-patching dtf is A/B-proven harmful both ways - the intercept is the
priced path.
