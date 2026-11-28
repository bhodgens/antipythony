# Cites: S-02-2 (comp target binds in comp scope), S-02-13 (cell shared with nested scope), S-02-38 (lambda own scope)
# Issue #34: a lambda defined inside a list comprehension closes over the
# comprehension's iteration variable; CPython 3.14 returns late-bound values.
fns = [(lambda: i) for i in range(3)]
print(fns[0](), fns[1](), fns[2]())
