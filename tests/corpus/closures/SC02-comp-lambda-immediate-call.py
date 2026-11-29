# Cites: S-02-2 (comp target binds in comp scope), S-02-13 (cell shared with nested scope), S-02-38 (lambda own scope)
# Issue #34 shape 2: the lambda is CALLED inside the comprehension, so the
# cell must deliver the CURRENT iteration value per element.
print([(lambda: j)() for j in range(3)])
