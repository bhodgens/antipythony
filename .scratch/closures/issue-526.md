**Face:** `RW.__qualname__ = "REWRITTEN"` on a slots class does not stick - the member-descriptor AttributeError message renders the OLD name and the read returns the old qualname (CPython 3.14.7 emits the LIVE qualname in both).

Repro (oracle A/B, first-hand):
```
class RW:
    __slots__ = ("z",)
RW.__qualname__ = "REWRITTEN"
try:
    RW().z
except AttributeError as e:
    print("rewritten", str(e))
print("slot read:", RW.__qualname__)
# ap  (main 35be7fac): rewritten 'REWRITTEN' object has no attribute 'z' / slot read: RW
# oracle 3.14.7:       rewritten 'REWRITTEN' object has no attribute 'z' / slot read: REWRITTEN
```

Interesting split: the AttributeError MESSAGE already honors the rewrite (renders REWRITTEN) but the `RW.__qualname__` READ still returns `RW` - the write parks in the class dict without rewriting the TypeRef qualname slot, so the two surfaces disagree with each other. The message emitter reads the parked dict; the read answers the stale slot.

**Pin:** `crates/ap-run/tests/attrs_faces_differential.rs::qualname_rewrite_pending_470` - red on clean origin/main (b50773d3, verified first-hand 2026-12-19 with a per-tree-rebuilt ap-run-eval helper; NOT introduced by 35be7fac). The test's flip-to-oracle expectation (`e3dba4a5`) predates the wave-3 merge where main's `eff_name` slot reads were kept as superset; the qualname-stickiness half regressed or never landed.

Fix shape: the `__qualname__` write on a UserClass must rewrite the TypeRef qualname slot (the stickiness seam), not just park in the class dict - then both the read and the message emitter agree.