# C-API cluster 03 probes — value conversion + vectorcall (G1, G3, G9, G11)

Regression artifacts for leaf `plans/bughunt-opens-20261128/05-c-api/03-capi-conversion.md`.
Each finding has one C extension + one driver + one pinned stdout. The C sources
follow the ce-s1 convention: they compile against `include/apx_python.h`
(antipythony) and, where CPython defines the same calls, against
`apx_cpython_compat.h` with `-DAPX_CPYTHON_BUILD` (the differential oracle).

| Finding | Source | Driver | Pinned output | Oracle |
|---|---|---|---|---|
| G1 vectorcall abort | `g1_vectorcall.c` | `g1_vectorcall_driver.py` | `expected/g1_vectorcall_cpython314_stdout.txt` | CPython 3.14, byte-exact (also runs on antipythony) |
| G3 double conversion | `g3_doubleconv.c` | `g3_doubleconv_driver.py` | `expected/g3_doubleconv_cpython314_stdout.txt` | CPython 3.14, byte-exact (also runs on antipythony) |
| G11 NULL arguments | `g11_nullargs.c` | `g11_nullargs_driver.py` | `expected/g11_nullargs_antipythony_stdout.txt` | **none** — CPython aborts (see below) |
| G9 token identity | `g9_excidentity.c` | `g9_excidentity_driver.py` | `expected/g9_excidentity_antipythony_stdout.txt` | none (data symbols on CPython) |

## Running them

```bash
APX_INCLUDE=$PWD/include ./target/debug/antipythony build-ext tests/ce-s1/g1_vectorcall.c \
    -o tests/ce-s1/libg1_vectorcall.so
# (repeat for g3_doubleconv, g11_nullargs, g9_excidentity; the loader looks beside
#  the driver script first, so build into the directory you run from)
./target/debug/antipythony run tests/ce-s1/g1_vectorcall_driver.py
```

`g1_vectorcall_driver.py` row `E` imports `g3_doubleconv`, so build both.
`g11_nullargs_driver.py` accepts a row selector through the environment
(`antipythony run` takes no script arguments):

```bash
G11_ROW=n_float ./target/debug/antipythony run tests/ce-s1/g11_nullargs_driver.py
```

The CPython arm for G1/G3:

```bash
cc -shared -fPIC -DAPX_CPYTHON_BUILD -Itests/ce-s1 $(python3.14-config --includes) \
   -O2 tests/ce-s1/g1_vectorcall.c -o g1_vectorcall.so $(python3.14-config --ldflags --embed)
python3.14 tests/ce-s1/g1_vectorcall_driver.py
```

## Deliberate divergences from CPython (recorded, not accidental)

1. **G11: NULL object arguments.** CPython 3.14 dereferences every one of these
   and dies (SIGSEGV/SIGBUS) — passing NULL where an object is required is
   undefined behaviour there. We return the API's own error value with a
   `SystemError` set (`PyFloat_AsDouble` → `-1.0`, `PyUnicode_AsUTF8AndSize` →
   NULL, `PyTuple_Size` → `-1`, `PyDict_SetItemString` → `-1`,
   `PyModule_AddObject` → `-1`, `PyType_GetName` → NULL). No CPython pin exists
   for this probe **by design**.
2. **G11: `PyLong_AsLong(NULL)`** answers `-1` with a **TypeError**
   (`'<null>' object cannot be interpreted as an integer`) rather than the
   SystemError the other six use: its non-int arm already owned that dialect for
   any non-int value, and NULL now joins it.
3. **G11: `PyModule_AddObject(m, NULL, v)`** now sets `SystemError` instead of
   returning a bare `-1` (a failure return must carry an exception; CPython
   crashes on the NULL name).
4. **G1: NULL / misaligned handles in general.** `value_conv` rejects NULL and
   non-8-aligned handles as "no value" (the callers raise), where CPython
   dereferences. Aligned garbage pointers still fault exactly as CPython does —
   telling those apart needs a live-handle registry, which this layer does not
   keep.
5. **G3: a NULL slot inside an argument tuple/list** is skipped, not
   dereferenced (CPython aborts on a NULL vector slot). A resolvable slot always
   survives, so the callee's argc is the one C marshalled.
6. **G1: the AttributeError text raised by `PyObject_VectorcallMethod`** names the
   converted object's display type (`'object' object has no attribute 'nope'`)
   where CPython names the class (`'C' object has no attribute 'nope'`). The pin
   prints the exception TYPE only; the message divergence is pre-existing and
   filed for the error-dialect band, not fixed here.
