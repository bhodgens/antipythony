From the T7 rich render-band gate (gh #602, 2026-12-22). Wall A kills 13/16
corpus cases and reproduces without rich:

Unpacking a user tuple-subclass instance (incl. NamedTuple) yields an EMPTY
sequence on the product arm:

```python
class T(tuple): pass
t = T((1, 2, 3))
a, b, c = t            # ValueError: expected 3, got 0
x, y = [(i, j) for i, j in t]   # TypeError: cannot unpack non-iterable object
```

CPython 3.14.7: both unpack fine. Exact bytes + extended repros:
/Volumes/tmp/t7rich/repro24.py and .scratch/t7rich/.

Fix shape: UNPACK_SEQUENCE (and the iteration protocol generally) must read
the instance's underlying tuple payload for tuple-subclass instances, not
treat them as empty user objects. Likely the same payload-read arm as
#615 (tuple-derived instance repr renders the object-default form) - a
payload-face fix for tuple/list subclasses probably serves both. Also
compare dict/set/bytearray subclass payloads (the W110 name table covers
them).

Impact band: rich (spans genexpr at rich/text.py:811), NamedTuple unpacking
anywhere, any `for a, b in tuple_subclass` shape.
