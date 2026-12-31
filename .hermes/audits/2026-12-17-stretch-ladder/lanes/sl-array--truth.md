# gh #483 — native `array` module face: CPython 3.14.7 oracle truth (probed live)

Probes: .scratch/arr/probe{1,2,3,4,5}.py (full outputs in .txt). Platform arm64 macOS little-endian.

## Module face
- `dir(array)` public: `ArrayType`, `array`, `typecodes`; `array.__file__` = .../array.cpython-314-darwin.so (C-ext face).
- `array.typecodes == 'bBuwhHiIlLqQfd'` (str).
- `array.__name__ == 'array'`; module __doc__ =
  'This module defines an object type which can efficiently represent\nan array of basic values: characters, integers, floating-point\nnumbers.  Arrays are sequence types and behave very much like lists,\nexcept that the type of objects stored in them is constrained.\n'
- `ArrayType is array.array` (True). `array.array.__module__ == 'array'`, `__name__ == 'array'`,
  repr(array.array) == `<class 'array.array'>`; MRO (array, object).

## itemsize matrix (this platform)
b/B=1, u=4, w=4, h/H=2, i/I=4, l/L=8, q/Q=8, f=4, d=8. (u/w are UCS-4 code-unit arrays; 'u' deprecated in 3.13+, warning only.)

## repr texts (byte-exact)
- empty: `array('i')` ; ints: `array('i', [1, 2, 3])`
- 'u'/'w': `array('u', 'ab')` (payload rendered as STR, not list)
- 'd'/'f': floats via CPython float repr after f32 round-trip:
  repr(array('f',[1/3])) == "array('f', [0.3333333432674408])", [0.1]→0.10000000149011612,
  [1e20]→1.000000200408773e+20? NO: `1.0000000200408773e+20`; [123456789.0]→123456792.0;
  nan/inf/-inf render bare `nan`,`inf`,`-inf`; -0.0 → `-0.0`.
- str(array) == repr(array).

## ctor errors
- array() → TypeError "array() takes at least 1 argument (0 given)"
- bad typecode 'x'/'c' → ValueError "bad typecode (must be b, B, u, w, h, H, i, I, l, L, q, Q, f or d)"
- typecode not str1 (bytes/None/int) → TypeError "array() argument 1 must be a unicode character, not {bytes|None|int}"
- int typecode-length? (only str len-1 accepted)
- 'i' + str init → TypeError "cannot use a str to initialize an array with typecode 'i'" (fires even for bad typecode: A('x','y') → cannot-use-str with 'x')
- 'i' + int init → TypeError "'int' object is not iterable"
- 'u' + int → TypeError "array item must be a unicode character, not int"; 'w' + int → "array item must be a unicode character, not int"
- 'i' + bytes → ValueError "bytes length not a multiple of item size" (4 bytes OK → decodes LE)
- 'u' + bytes len%4!=0 → ValueError "bytes length not a multiple of item size"
- 'u'/'w' + str → OK (each char, incl astral, one element; len counts codepoints)
- 'u'/'w' + list-of-str-len1 → OK
- 'i' + [256] → OK (i is 32-bit); 'b' + [300] → OverflowError "signed char is greater than maximum"
- 'f' + ['x'] → TypeError "must be real number, not str"; 'b' + ['x'] → TypeError "'str' object cannot be interpreted as an integer"
- int types truncate via C cast; overflow dialects per typecode (probe5):
  b: "signed char is greater|less than maximum|minimum"; B: "unsigned byte integer is greater than maximum"/"...is less than minimum"(-1);
  h/H: "signed short integer is greater than maximum"/"signed short integer is less than minimum"/"unsigned short is less than minimum";
  i/I: "signed integer is greater than maximum"/"signed integer is less than minimum"/"can't convert negative value to unsigned int";
  l/L: "Python int too large to convert to C long"/C unsigned long; q/Q neg → "can't convert negative int to unsigned", q/Q big → "int too big to convert"
- bool accepted where int is (append(True) → 1); float → int TypeError "'float' object cannot be interpreted as an integer".
- iterable init: list/tuple/range/iter/other-array(f element→int conversion: A('i',A('d',[1.9])) → TypeError "'float' object cannot be interpreted as an integer"; A('b',A('i',[1])) → [1]).

## properties
- .typecode (str), .itemsize (int), dir(A('i')) includes copy/clear/byteswap/frombytes... (full list in probe3).
- no copy(); has clear().

## methods
- append/extend/insert/index/count/remove/pop/reverse/tobytes/frombytes/fromlist/tolist/buffer_info/byteswap.
- extend(list) OK; extend(other-typecode array) → TypeError "can only extend with array of same kind" (u+w too);
  f.extend(str) → TypeError "must be real number, not str"; i.extend(str) → TypeError "'str' object cannot be interpreted as an integer".
- fromlist: non-list → TypeError "arg must be list"; tuple → same.
- index missing → ValueError "array.index(x): x not in array"; remove missing → ValueError "array.remove(x): x not in array".
- pop empty → IndexError "pop from empty array"; pop(10) → IndexError "pop index out of range".
- insert clamps like list (insert(10,2) appends; insert(-1,9) before last).
- buffer_info() → (addr, len) — addr nonzero; pin len only.
- byteswap() swaps items in place (i [1,2] → tobytes hex 0000000100000002).
- frombytes returns None (in-place).
- tolist: u/w → list of 1-char strs; int types → ints; f → f32-rounded f64s.
- tobytes == native LE buffer bytes.

## indexing/slicing
- a[5] oob → IndexError "array index out of range"; a['a'] → TypeError "array indices must be integers"; a[0.0] → same.
- slices return same-typecode array; a[10:20] → empty array.
- a[i] = coerce; wrong type → "'str' object cannot be interpreted as an integer" / "'float' object cannot be interpreted as an integer".
- setslice a[1:3]=array OK; = list → TypeError 'can only assign array (not "list") to array slice'.
- del a[i] / del a[i:j] supported.
- __len__/len() = item count.

## operators
- a + a(same kind) → new array; a + list → TypeError 'can only append array (not "list") to array'; a + other-kind array → TypeError "bad argument type for built-in operation".
- a * int (incl 0, negative → empty), __rmul__ same; a * float → TypeError "can't multiply sequence by non-int of type 'float'".
- == compares CONTENT cross-typecode (i == B same values → True; u == w same chars → True; f == d same → True); vs list/other → False (not NotImplemented-leak). != mirror. ordering (== /< etc list-like over coerced elements).
- unhashable: TypeError "unhashable type: 'array.array'".
- bool() = len>0.

## buffer interop (what anyio needs + bytes())
- bytes(array) → raw buffer bytes (anyio uses array('i',filenos) then passes to send_fds; TestClient chain just needs import + array('i') ctor + append).
- memoryview(array) → format 'i'/'d'/'B'..., itemsize = typecode size, nbytes = len*itemsize; tobytes() = raw.
- array('i', memoryview(array(...))) ctor accepts memoryview (bytes-like).
- bytearray(array) works.

## pickle
- pickle.dumps uses array._array_reconstructor (protocol 5 here); __reduce__() raises TypeError "cannot pickle 'array' object" directly. OUT of scope for v1 face (module has no _array_reconstructor in our face; pickle stays OUT — anyio chain doesn't pickle arrays).

## anyio floor (T4 S5)
anyio/_backends/_asyncio.py: `import array`; `fds = array.array("i")` (1603); `fdarray = array.array("i", filenos)` (1649). So: import + array('i') ctor + array('i', list-of-ints) ctor must work; full pinned face for the differential.

## Deviations (documented, engine v0 posture)
- tofile/fromfile not implemented (needs real file-object byte IO) — raise NotImplementedError? NO: keep method present but the face v0 = implemented for memory ops; tofile/fromfile land in later lane (issue floor doesn't list them).
- buffer_info address is a synthetic stable nonzero handle (address nondeterministic on oracle too; pins mask it).
- 'u' DeprecationWarning not emitted (warnings infra out of scope for these rows).
