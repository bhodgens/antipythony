# Cites: S-01-17, C-24 (attribute-miss error text is observable behavior); GitHub issue #8
# Pins: del module.missing raises CPython's exact AttributeError text; the
# same del on an EXISTING attr unbinds silently (attribute reads after the
# unbind fail with the standard missing-attr text).
import json
del json.dumps
try:
    json.dumps
except AttributeError as e:
    print("unbind:", repr(str(e)))
try:
    del json.no_such_attr_x
except AttributeError as e:
    print(repr(str(e)))
try:
    import types
    del types.no_such_attr_y
except AttributeError as e:
    print(repr(str(e)))
