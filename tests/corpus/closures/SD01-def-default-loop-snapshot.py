# Cites: S-02-7 (defaults evaluated ONCE at def time)
# Issue #35 bug 1: a default referencing a loop variable snapshots the
# CURRENT value at each def execution (0 1 2), never re-read at call time.
fns = []
for i in range(3):
    def g(k=i):
        return k
    fns.append(g)
print(fns[0](), fns[1](), fns[2]())
