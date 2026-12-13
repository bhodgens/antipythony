# Cites: S-05-4 (row warnings), S-05-11 adjacency
# antipythony (gh #368): the vendored _py_warnings.warn_explicit must not
# NameError ('item') when the filter set is empty / an unrecognized action
# falls through — the AST __init__ missing-arg warning path routes through it.
# Reference bytes pinned by /opt/homebrew/bin/python3.14 (3.14.7).
import ast
import warnings

# 1. AST __init__ deprecation warnings (unexpected kwarg + missing required arg)
with warnings.catch_warnings(record=True) as w:
    warnings.simplefilter("always")
    e = ast.Expression(value=ast.Constant(1))
    print(len(w), all(x.category is DeprecationWarning for x in w))

# 2. empty filter set + unrecognized defaultaction: unrecognized-action raise
#    reports the ACTION (not NameError 'item') and is catchable
warnings.filters.clear()
warnings._filters_version += 1
warnings.defaultaction = "bogus-action"
try:
    warnings.warn("boom")
except RuntimeError as ex:
    print("RT", "bogus-action" in str(ex), "item" not in str(ex))

# 3. restored state: default action back, full AST smoke through warn paths
warnings.defaultaction = "default"
warnings.filters.append(("default", None, Warning, "", 0))
warnings._filters_version += 1
print(ast.dump(ast.Expression(value=ast.Constant(1))))
t = ast.parse("x = 1")
print(ast.dump(t))
print("done")
