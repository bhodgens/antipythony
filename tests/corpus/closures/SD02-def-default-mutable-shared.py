# Cites: S-02-7 (defaults evaluated once; shared mutable default)
# Issue #35 bug 2: the mutable default is ONE object minted at def time;
# calls without the argument bind that same object.
def f(x, acc=[]):
    acc.append(x)
    return acc
print(f(1), f(2))
