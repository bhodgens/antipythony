"""t5_detach pin probe — byte-exact differential vs CPython 3.14.

The module _pin AddObjects a static type image (PinBase) whose metaclass
is another static image (_PinMeta) — the torch._C.TensorBase posture.
Census lines pin: the ns entry's TYPE, its type-name, and the attr read
(the detach shape: `TensorBase.detach` must resolve to a callable-ish
member, not raise 'str' object has no attribute ...).

SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
"""

import _pin

# DETACH-CENSUS-START
ns_obj = _pin.PinBase
print("PIN-TYPE", type(ns_obj).__name__)
print("PIN-TYPENAME", getattr(type(ns_obj), "__name__", "?"))
try:
    ident = _pin.get_pin_base() is ns_obj
except Exception as e:
    print("PIN-IDENT-ERR", type(e).__name__)
else:
    print("PIN-IDENT", int(ident))
try:
    sub_ok = issubclass(type(ns_obj), type)
except Exception as e:
    print("PIN-ISSUB-ERR", type(e).__name__)
else:
    print("PIN-ISSUB", int(sub_ok))
# The gh #188 shape: an attr read on the receiver must NEVER raise
# "'str' object has no attribute ..." — the pre-fix bridge installed a
# plain str where CPython keeps the type object.
try:
    nm = ns_obj.__name__
    print("PIN-NAME-OK", nm.rsplit(".", 1)[-1])
except Exception as e:
    print("PIN-NAME-ERR", type(e).__name__, str(e)[:60])
# DETACH-CENSUS-END
