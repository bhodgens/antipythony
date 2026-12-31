# gh #650 enum REDs FIXED - 28/28 GREEN, landed on main (2026-12-28, main @ 4221b237)

Landed 4221b237 (cherry-picked de1a4367, rebased over 55c13f6f, fmt-
clean, push verified). Orchestrator verified first-hand on the merged,
rebased main: gh650 pin 15/15, probe-enum 28 cases GREEN 28 / RED 0.

## The fixes (3 sites, all 4 REDs flipped, zero sibling regressions)
- SITE 1 (RED-1 c03): py_str_of's payload_instance gate now exempts
  enum members (_name_ instance attr) and the object-virtual __str__
  marker arm answers the str _value_ payload directly - print(E.A)
  renders 'apple' byte-exact.
- SITE 2 (RED-2 c04 + RED-3 c19, interp.rs eval_binop): flag-classified
  (MRO-carries-'Flag') member-vs-member delegation arms - both payloads
  unwrap to plain int for plain-IntEnum pairs and IntFlag ARITHMETIC
  (E.A+E.B==3) while Flag-class BITWISE member-vs-member keeps the
  composite dispatch; flag-member bitwise arm routes member|primitive
  through the vendored Flag.__or__/__and__/__xor__ slot - in-range
  results re-wrap as members (Q.R|0 == <Q.R: 4>), composites mint
  (Q.R|3 == <Q.R|W|1: 7>), rejected partners raise the ENUM-named
  TypeError ('P' and 'int').
- SITE 3 (RED-4 c22, vendored_stdlib/types.py): mappingproxy shim gained
  CPython's mappingproxy_str face (str = dict spelling) and
  __module__='builtins'.

En-route regression caught pre-landing: the flag gate initially
regressed Q.R+1 (IntFlag arithmetic) - final gates split on a bitwise
predicate.

## Gates
- probe-enum 28/28 GREEN (fresh release binary; baseline 24/4).
- gh650_enum_differential pin 15/15 (re-verified post-rebase on main).
- ap-cli enum 86/0; ap-run enum 116/0; t5_npband 10/10; strdtype 11/11;
  gh599_strenum 13/13; metaclass_enum 14/14; fmt clean; 16-row sibling
  A/B matrix byte-exact vs oracle.
