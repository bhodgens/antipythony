# R74 landed - the strcmp band fixed; residual ~15% tail crash unnamed (2026-12-26, main @ 7f1b14a5)

Landed 7f1b14a5 (cherry-picked 2595d344, linear, fmt-clean, push
verified). Verified first-hand on the merged tip: default posture 20 runs
= 17 clean / 3 crash (the residual tail band, see below); R59 pin 11/11.

## Landed
The marker-receiver doc-attach SKIP (ce_bridge.rs +49): identity-true on
ObjKind::BuiltinFn (the marker contract, not a name pattern), returning
Value::None BEFORE from_value mints the junk block. Skipped attach is
parent-exact (numpy's _add_docstring try/except catches Exception).

Root cause named (otool + .ips): numpy's arr_add_docstring PyCFunction
arm reached with a PYTHON-side BuiltinFn MARKER as the doc-attach
receiver; from_value's marker arm mints a LAYOUT PyCFunctionObject with
a half-initialized ml_doc -> strcmp reads near-NULL. Live census
(APX_CE_R74_TRACE): the ENTIRE default-posture receiver population is
BuiltinFn markers.

## Improvement: ~3-10% -> ~15% crash rate (measured 17/20 clean)
The strcmp band crash is GONE. What remains is a RESIDUAL ~2% SIGSEGV at
the post-_add_newdocs tail, UNNAMED: no .ips was ever produced (the
crash reporter is silent for these events - checked DiagnosticReports +
Retired over 9+ hours). R75's first move: capture it via lldb headless
on a LOCAL-disk binary copy (the dyld-slice stall lesson - /Volumes/tmp
binaries stall debugserver).

Note: my own verification found the crash DOES sometimes produce stderr
output via the fence ("Segmentation fault: 11") but lldb-instrumented
runs complete clean - timing-sensitive, same class as R59-R61.

## R75 priced
1. Capture the residual-tail crash: lldb headless with the LOCAL-disk
   binary + repeated runs (the intermittent needs volume), or enable
   FAULTPC permanently for the band.
2. If it is the strcmp family on the Type-kind 'object' receiver: extend
   the R52 junk-tp_dict skip arm to Type-kind receivers.
3. Then all-faces-ON >=10 clean + gate decision + full #600 chain.

Battery on the landed tip: R59 pin 11/11 (post-push spot-check).
Disk recovered: 61G free after target-dir reclaim.
