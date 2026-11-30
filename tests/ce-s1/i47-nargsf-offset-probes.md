# Issue #47 probe — PY_VECTORCALL_ARGUMENTS_OFFSET in nargsf

Regression artifacts for GitHub issue #47 (found while fixing G1, bughunt
cluster 03). Same ce-s1 convention as the cluster 02/03/04 docs: one C
extension + one driver + one pinned stdout, dual-compiled
(`-DAPX_CPYTHON_BUILD` against `apx_cpython_compat.h`) so the pin is a
differential against CPython 3.14.7.

| Site | Source | Driver | Pinned output | Oracle |
|---|---|---|---|---|
| `PyObject_Vectorcall`, `PyObject_VectorcallDict` | `i47_nargsoffset.c` | `i47_nargsoffset_driver.py` | `expected/i47_nargsoffset_cpython314_stdout.txt` | CPython 3.14.7, byte-exact both arms |

Unit pin (no runtime needed): `apx_instance_value_reads_the_map_never_takes_it`
in `crates/ap-ce/tests/ce_s1_units.rs` (second site of the issue).

## The contract

`PY_VECTORCALL_ARGUMENTS_OFFSET` is bit `1 << (8*sizeof(size_t) - 1)`. CPython
OR-s it into `nargsf` when the callee may overwrite `args[-1]` (a writable
backup slot), so:

    count   = nargsf & !PY_VECTORCALL_ARGUMENTS_OFFSET
    args    = the pointer the CALLER already offset (the callee must not
              re-offset it, and must not write args[-1] unless it needs to)

The convention this codebase adopted (first written in
`PyObject_VectorcallMethod`, exports_pydantic.rs) is a function-local
`const VECTORCALL_ARGUMENTS_OFFSET: usize = 1 << (usize::BITS - 1);` followed
by `nargsf & !VECTORCALL_ARGUMENTS_OFFSET` BEFORE the value is read anywhere.
Issue #47 applied that same shape to the two remaining entry points:

- `crates/ap-ce/src/exports.rs:799` — `PyObject_Vectorcall`
  (`let n = nargsf & !VECTORCALL_ARGUMENTS_OFFSET;`)
- `crates/ap-ce/src/exports_pydantic.rs:1354` — `PyObject_VectorcallDict`
  (same line shape; the comment points at the Vectorcall one)

## Build / run

```bash
BIN=$PWD/target/debug/antipythony       # or your CARGO_TARGET_DIR
APX_INCLUDE=$PWD/include $BIN build-ext tests/ce-s1/i47_nargsoffset.c \
    -o tests/ce-s1/libi47_nargsoffset.so
cd tests/ce-s1 && $BIN run i47_nargsoffset_driver.py   # diff vs expected/
```

CPython arm (oracle side, same source):

```bash
cc -shared -fPIC -DAPX_CPYTHON_BUILD -Itests/ce-s1 \
   $(python3.14-config --includes) -O2 -Wl,-undefined,dynamic_lookup \
   tests/ce-s1/i47_nargsoffset.c -o /tmp/cpy47/i47_nargsoffset.so
cp tests/ce-s1/i47_nargsoffset_driver.py /tmp/cpy47/
cd /tmp/cpy47 && python3.14 i47_nargsoffset_driver.py
```

## Rows

Every row calls the same callable twice from C — unflagged (`vec + 1`, n) and
flagged (`vec + 1`, `n | OFFSET`) — over one shared array whose element 0 is a
writable backup slot. The C side returns
`(unflagged_result, flagged_result, backup_slot_untouched)`.

| Row | Surface | nargsf |
|---|---|---|
| A vc n=2 fn | `PyObject_Vectorcall`, plain function | 2 / 2\|OFFSET |
| B vc n=2 callable | `PyObject_Vectorcall`, `__call__` instance | 2 / 2\|OFFSET |
| C vc n=1 | `PyObject_Vectorcall` | 1 / 1\|OFFSET |
| D vc n=0 | `PyObject_Vectorcall` | 0 / 0\|OFFSET |
| E vcd n=2 no kw | `PyObject_VectorcallDict`, kwdict NULL | 2 / 2\|OFFSET |
| F vcd n=2 kw | `PyObject_VectorcallDict`, kwdict `{"c": 100}` | 2 / 2\|OFFSET |

## RED (pre-fix, base 269ea9c5)

With the two masking hunks reverted in place (same build lane, nothing else
changed), the flagged half read `nargsf` as a plain count, i.e. ~2^63 elements.
Both sites abort; `PyObject_Vectorcall` is hit first, so site 2 was isolated
with a one-row driver:

```
$ BIN run i47_nargsoffset_driver.py
thread '<unnamed>' (131257985) panicked at crates/ap-ce/src/exports.rs:797:9:
unsafe precondition(s) violated: slice::from_raw_parts requires the pointer to be aligned and non-null, and the total size of the slice not to exceed `isize::MAX`

This indicates a bug in the program. This Undefined Behavior check is optional, and cannot be relied on for safety.
note: run with `RUST_BACKTRACE=1` environment variable to display a backtrace
thread caused non-unwinding panic. aborting.
Abort trap: 6                      # rc 134

$ BIN run <one-row vcd_pair driver>
thread '<unnamed>' (131258917) panicked at crates/ap-ce/src/exports_pydantic.rs:1353:9:
unsafe precondition(s) violated: slice::from_raw_parts requires the pointer to be aligned and non-null, and the total size of the slice not to exceed `isize::MAX`
...
Abort trap: 6                      # rc 134
```

Unit pin RED (`cargo test -p ap-ce --test ce_s1_units`, accessor reverted to
`take_runtime_value`):

```
thread 'apx_instance_value_reads_the_map_never_takes_it' panicked at crates/ap-ce/tests/ce_s1_units.rs:138:9:
assertion `left == right` failed: resolve must succeed on round 1
  left: -1
 right: 0
test result: FAILED. 13 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out
```

## GREEN (post-fix)

Every row prints, and each row's two results are identical with the backup
slot intact — the pinned bytes:

```
A vc n=2 fn (('f', 7, 0), ('f', 7, 0), True)
B vc n=2 callable (('call', 11, 2), ('call', 11, 2), True)
C vc n=1 (('one', 7), ('one', 7), True)
D vc n=0 ('zero', 'zero', True)
E vcd n=2 no kw (('f', 7, 0), ('f', 7, 0), True)
F vcd n=2 kw (('f', 7, 100), ('f', 7, 100), True)
```

Gates on the fixed tree (exports.rs + exports_pydantic.rs + unit test):

```
cargo test -p ap-ce          -> 18 suites ok / 124 passed / 0 failed   (rc 0)
cargo test -p ap-cli --test build_ext_gate
                             -> ok. 5 passed; 0 failed (rc 0)
cargo run -p xtask -- pins --check
                             -> OK (1027 pin files / 365 cases; host darwin-aarch64)
```
