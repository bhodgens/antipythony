# Cites: S-05-4 (rows select, errno: names not raw numbers); audit
# 2026-11-28 UNSOUND findings 1+2 (select negative-fd stack corruption
# + OOB FD_ISSET read). CPython 3.14.7 reference bytes.
# Slice: stdlib-v1 (T-11, gates 02.08). select.select fd validation.
import select

# Negative fd: CPython raises ValueError with its own message (the old
# runtime FD_SET'd it -> glibc negative word index -> stack corruption).
try:
    select.select([-64], [], [], 0)
    print("neg: no error")
except ValueError as e:
    print("neg:", e)

# fd >= FD_SETSIZE: unchanged ValueError.
try:
    select.select([5000], [], [], 0)
    print("big: no error")
except ValueError as e:
    print("big:", e)

# Empty lists + zero timeout: clean ([], [], []).
print(select.select([], [], [], 0))

# Real fd round-trip: stdin (fd 0) with a zero timeout at EOF is readable.
print(select.select([0], [], [], 0))
