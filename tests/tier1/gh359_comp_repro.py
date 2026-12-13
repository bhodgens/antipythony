"""gh #359 adaptive-tier comp-anomaly — deterministic reproduction probe.

Shape (from the W2 build-layout probes, reduced to the minimal trigger):
a module global initialized None, rebound inside a JIT-routed function
that then calls a comprehension-bearing function DURING the same body.
The comp pseudo-frame's iterable read resolves the module global through
the LIVE globals dict; pre-fix the JIT'd caller's store sat in its slot
array until fn exit, so the comp saw the stale pre-call value (None) ->
deterministic TypeError with the traceback attributed inside the comp
pseudo-frame of a different function than the caller passed.

Asserts BOTH observable faces of the anomaly:
  1. the comp must see the REBOUND value (a list), not the pre-call one;
  2. the traceback of a genuinely-None iterable must attribute frames to
     the functions that actually ran (the comp's caller chain), which the
     pre-fix store seam scrambled.

Run: APX_TIER=adaptive antipythony tests/tier1/gh359_comp_repro.py
Pre-fix behavior: rc=1, `TypeError: 'NoneType' object is not iterable`
raised out of module scope (6/6 deterministic). Post-fix: rc=0.
Tree/bytecode tiers are pass-through controls (rc=0 pre- and post-fix).
"""
import sys

_REPEAT = None


def comp_reader():
    """The comp pseudo-frame under test: reads the module global LIVE."""
    return [k for k in _REPEAT]


def jit_writer():
    """JIT-routable body: stores a global mid-body, then calls the comp
    fn BEFORE exit — the window where the pre-fix store was invisible."""
    global _REPEAT
    _REPEAT = [1] * 6144
    # Nested call while the body is still executing: the pre-fix lowering
    # had not flushed the global store yet, so comp_reader iterated None.
    return len(comp_reader())


def main():
    r = jit_writer()
    assert r == 6144, "comp saw the stale pre-call global: %r" % (r,)
    # Face 2: with the global genuinely None NOW (post-body), the TypeError
    # must still raise and its traceback must name comp_reader (the fn that
    # executed the comp), not some unrelated frame.
    global _REPEAT
    _REPEAT = None
    try:
        comp_reader()
    except TypeError:
        tb = sys.exc_info()[2]
        names = [fr.name for fr in __import__("traceback").extract_tb(tb)]
        assert "comp_reader" in names, "traceback lost the executing fn: %r" % (names,)
    else:
        raise AssertionError("iterating None must raise TypeError")
    print("gh359_comp_repro: OK")


main()
