Found by the sibling-base sweep in the str/Enum leaf (fix/599-strenum,
landed 50aee682) - pre-existing residual, not a regression.

Tuple-derived instance repr: `class G(tuple): pass` then `repr(G((1, 2)))`
renders the default object form (`<G object at 0x...>`) instead of `'(1, 2)'`.

The synthesized-builtin-base payload face serves int/bytes/str (parked
__ap_int__/__ap_bytes__/__ap_str__ payloads with repr/str arms) but has no
tuple/list arm - the derived instance's payload is parked but the repr face
does not know how to render it.

Gate probe: `class G(tuple): pass; g = G((1, 2)); print(repr(g))` must print
`(1, 2)` byte-identical vs /opt/homebrew/bin/python3.14 (3.14.7). Same
question for `class H(list): pass` (list repr arm).
