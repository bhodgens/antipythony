# gh #465 leg: capsule — PyCapsule subclass/weakref/repr posture regression
2|
3|## Classification
4|LIVE-BUG (regression vs BOTH the oracle pin and our own documented posture;
5|not an accepted divergence). Pin fresh: `capsule_cpython314_stdout.txt`
6|(e965b7c6, restored fa6093c7) BYTE-EXACT vs live CPython 3.14.7 twin
7|(`.scratch/465/cpyrun/oracle_capsule.txt`, rc=0).
8|
9|## Divergence (anty arm vs pin)
10|```
11|-P6 TypeError: type 'PyCapsule' is not an acceptable base type
12|-P7 TypeError: cannot create weak reference to 'PyCapsule' object
13|-P8 AttributeError: 'PyCapsule' object has no attribute 'nonexistent_attr'
14|+P6 subclass-ok            <- subclassing PyCapsule is now ALLOWED
15|+P7 weakref-ok             <- weakrefs to capsules are now ALLOWED
16|+P8 AttributeError: 'object' object has no attribute 'nonexistent_attr'
17|                            <- type NAME resolved as 'object' at the C face
18|-P10 1                      <- refcount row: 1 -> 0
19|+P10 0
20|```
21|
22|## Evidence
23|crates/ap-run/src/capsules.rs:14-16 documents the CONTRACT: "type name
24|'PyCapsule'; not subclassable / not weakrefable". The live runtime now
25|answers subclass-ok/weakref-ok and shows the capsule's type name as
26|'object' — the capsule type registration (tp_flags PY_TPFLAGS_BASETYPE /
27|weakrefable gate + type-name face) drifted, most plausibly during the
28|heaptype/gcsupport rewires (gh#93 d9b2a560 era / gcsupport.rs weakref gate,
29|which special-cases 'int' not PyCapsule).
30|
31|Pin stays (oracle-correct). Table reason -> LIVE-BUG pointer.
32|
33|