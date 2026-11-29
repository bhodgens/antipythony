# Cites: S-02-2 (comp target binds in comp scope), S-02-12/S-02-13 (cells), S-02-38 (lambda own scope)
# Issue #34 shape 3: comprehension nested inside a function; the lambda
# must capture the COMP scope's variable, not the enclosing function's.
def f():
    return [lambda: i for i in range(3)]
fns = f()
print(fns[0](), fns[1](), fns[2]())
