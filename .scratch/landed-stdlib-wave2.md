# Stdlib wave landing 2 - JSON-STR (re-IntFlag compose, int super
().__new__, embedded re-package __path__) + the deque live-view
fix-forward (2026-12-31, main @ 5f01d8806)

Landed 55fbd9dff (cherry-picked a2b81f160 from fix/662-668-json-str;
one conflict in builtins_modules.rs resolved taking the leaf's
re-IntFlag block) + 5f01d8806 (the fix-forward below). fmt-clean,
gh661 15/0 + gh662_668 pins 12/0 + gh650 15/0 + gh663 15/0 + gh655
20/0 + gh668_gh669 17/0 verified, push verified.

## gh #662 + #668 - LANDED (55fbd9dff)
Baseline re-probe: the 9 original json REDs + st15 already fixed on
main. The NEW REDs fixed:
(1) re flag Opaque markers compose under |&^ with CPython IntFlag
reprs (definition-order members + hex anonymous tail, NOFLAG zero
face); short aliases (re.I/L/M/S/U/X/A) converted to shared long-name
markers; re.DEBUG a member. Unblocks vendored _pydecimal
(re.VERBOSE|re.DOTALL at import) - `from decimal import Decimal`
byte-exact GREEN.
(2) build_re installed MAGIC-only stubs for re._constants/_parser/
_compiler (no __path__ -> dotted walk failed -> the stub shadowed the
real vendored module). Fixed by setting the vendored package __path__
before the sub-imports; SRE_FLAG_*/PatternError/OPCODES now live.
(3) super().__new__(cls, v) on int-derived classes fell to object
.__new__ dropping the payload; added the int twin of the tuple/list
virtual __new__ arm - enum global_enum/_simple_enum(IntFlag) chains
(re.RegexFlag) work.
(4) embedded_stdlib store regenerated (data.rs + .z).

## THE FIX-FORWARD (5f01d8806) - the pin suite caught a regression
The 55fbd9dff conflict resolution dropped the wave-1 deque live-view
half: iterable_of routes Opaque deque through native_iter() FIRST,
whose arm still snapshotted <items> into a Seq (the 'deque.__iter__'
TPMETHOD row was rewired, but never reached). Restored: native_iter's
deque arm now returns the G1 SharedList cursor (PyList::get per pull,
O(1), live - a d[1]='M' store between pulls is observed).
Root-caused by the gh661 pin suite exactly as designed (14/1 RED
before, 15/0 after).

## Issue status updates
#662 closed completed; #668 closed completed; #661 closed completed
(with the fix-forward); #663 closed completed; #669 closed completed
(already-landed + green-pin). The stale findings docs
(.scratch/stdlib-{json,strmethods,collections}-findings.md) are
baseline-superseded - probe artifacts were stale-binary (R131-era
main); fresh tip: json 23/24 (1 priced caret artifact), strmethods
20/20, collections 23/24 (co10 address artifact, oracle
non-deterministic), re 24/24, datetime 23/24 (dt14 priced pair).
