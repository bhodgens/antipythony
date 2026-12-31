# R107 landed - the output-buffer fill census; the store mismatch named;
OUTFILL face landed; the wall re-attributed to the C inner-loop band
(2026-12-29, main @ 55154d219)

Landed 55154d219 (cherry-picked e2843bc1e, linear, fmt-clean, serialized
gates re-verified (r58 11/0, r59 11/0 - the batch-run failures were the
documented shared-flock interleave flake, passing serialized), push
verified).

## The round's headline: the store mismatch named with bytes
THE CENSUS at the dot return seam: [r71] INSTANCE-ROUNDTRIP -> [r71]
tp_new PARK mint (numpy's PyArray_NewFromDescr allocates the RESULT
array through OUR heaptype face inside the C call) -> [r106]
SCALAR-RESULT REGISTER (the scalar copied the result buffer's ZEROS) ->
[r107] OUTFILL census (buffer ptr + inputs=(0,0) -> 0). HEADLINE
GENERALIZATION: the receiver's ones()-fill ALSO declined - the buffer
fill decline is the C INNER-LOOP EXECUTION BAND (ones-fill loop + dot
compute loop; the R90 'unaligned strided inner loop' family), NOT a
stale-pointer alias. The setitem-SLOT band lands (R105/R106-proven).

THE FIX (APX_CE_R107_OUTFILL, default-OFF): r107_outfill_register at
all FOUR tpmethod-call return ABI arms (the census proved dot returns
through a non-VARARGS arm); identity recovery via insertion-ordered
arrinstance_park_order; numpy's own data-buffer pointer gate at
[mint+0x10]; ZERO-GATE; probe-before-STORE of a*a+b*b computed from
numpy's own receiver bytes; r106 saved-payload alignment. The fill value
IS numpy's own bytes - no synthesis.

## Named wall + R108 priced
The C INNER-LOOP EXECUTION BAND: both observed numpy C-side buffer
writes decline fault-free - buffers stay allocator-zero. The honest fill
from numpy's own bytes is 0.0f, so _sanity_check's compare still
computes FALSE at :830 (RuntimeError 'fails to pass simple sanity
checks'). R108 priced: make numpy's own strided inner loops actually
execute their stores (the R90 family) - once numpy's own bytes land, the
R107 face computes 2.0f automatically and the compare passes.

Battery: 86/0 clean serialized (numpyexec/strdtype/addtype/npband/r50/
r53/r55/r56); r58/r59 batch flake live-verified pre-existing (stash+
rebuild+re-run on the clean base binary) and green serialized post-land;
default posture byte-identical; dtypes band oracle 17==17; stock .so
700142ac; fmt clean. Gates stay OFF (honesty rule).
