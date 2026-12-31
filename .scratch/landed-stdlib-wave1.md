# Stdlib wave landing 1 - typing (t12/t26 faces), collections follow-up
(deque live-view), ospath pathlib green-pin (2026-12-31, main @
95a678b6b)

Landed 95a678b6b (cherry-picked 707bb06e5 + 57c3d69c7 + cd8e3452c,
linear, fmt-clean, gh663 pins 15/0 + gh661 pins 15/0 + gh650 15/0 +
gh655 20/0 verified, push verified).

## gh #663 typing - LANDED (707bb06e5)
Discovery: most typing REDs were already GREEN on fresh main (residual
faces of 7bf09544d - the old findings ran against a stale snapshot).
The REAL tip REDs fixed: t12 NamedTuple attr-miss faces (dir(type)
did-you-mean suffix at the remaining emitters + the tb_caret band
anchoring the attribute occurrence, oracle-exact) and t26
type(P).__module__ answering 'typing'. Pins gh663_typing_differential
7-case RED-first: 15/0.

## gh #661 collections - LANDED (57c3d69c7)
KEY FINDING: the 5 named REDs were ALREADY FIXED on main by 53ef2b365
(findings doc stale). The leaf verified 24 probe cases green on its own
binary and landed one follow-up: the deque iterator live-view (SharedList
cursor replacing the <items> snapshot). New pin suite
gh661_collections_differential: 15/0.

## gh #669 ospath - ALREADY LANDED on main (98d0f3cc3)
No new fix shape needed - the VENDORED_WINS band + the _Environ
live-process-env fallback + putenv/unsetenv sync widening all in. Leaf
contributed the pathlib green-pin (cd8e3452c) joining the gh668/gh669
pin suite.

## Known-RED pins on main (expected)
gh668_gh669_str_ospath_differential: 15/2 - the 2 REDs
(isdigit_unicode_digit_classes, isdecimal_strict_nd) are the gh #668
str-method REDs, pinned RED-first by design; the fix is in flight on
fix/662-668-json-str (the leaf's own suite is 12/0 green on its
binary). They flip GREEN when that leaf lands.

Issue statuses to update when the json-str leaf lands: #661/#663 ->
closed completed; #669 -> closed (already-landed + green-pin).
