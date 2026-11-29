# G6 driver — a PyErr_NewException class must be catchable exactly like a
# statically registered one: `except <cls>`, `except ValueError` (its base),
# and `except Exception` all match, in BOTH shapes:
#
#   B  no name collision      (othermod.Dyn)
#   A  collides with a PyType_FromSpec type called Box (othermod.Box): the
#      class handle round-trips through the bridge (rt() returns its argument
#      unchanged) and pre-fix comes back as the FromSpec type instead of the
#      exception class, so `except` raises
#      "TypeError: catching classes that do not inherit from BaseException
#       is not allowed"
#
# RED (pre-fix): shape A -> that TypeError; shape B -> `except Exception`
# MISSES and the exception escapes (process rc 1).
# GREEN (post-fix): byte-identical to the CPython 3.14.7 arm
# (expected/g6_dynexc_cpython314_stdout.txt).
import g6_dynexc

dyn, box = g6_dynexc.mkshapes()


def probe(label, cls, raise_fn):
    print(label, "name", getattr(cls, "__name__", "?"), flush=True)
    # C-side identity round trip (the bridge's Value->handle->Value path).
    back = g6_dynexc.rt(cls)
    print(label, "roundtrip is cls", back is cls, flush=True)
    try:
        print(label, "issubclass ValueError", issubclass(cls, ValueError), flush=True)
    except BaseException as e:
        print(label, "issubclass ->", type(e).__name__ + ":", str(e), flush=True)
    for target_label, target in (("cls", cls), ("ValueError", ValueError), ("Exception", Exception)):
        try:
            raise_fn()
        except target:
            print(label, "except", target_label, "MATCHED", flush=True)
        except BaseException as e:
            print(label, "except", target_label, "MISSED ->", type(e).__name__ + ":", str(e), flush=True)
        else:
            print(label, "except", target_label, "no raise", flush=True)
    try:
        raise_fn()
    except BaseException as e:
        print(label, "instance isinstance cls", isinstance(e, cls), flush=True)


import os

only = os.environ.get("G6_SHAPE")  # "A" or "B"; unset = both (post-fix only)

if only is None or only == "B":
    probe("B", dyn, g6_dynexc.raise_dyn)
if only is None or only == "A":
    probe("A", box, g6_dynexc.raise_box)
print("G6 SURVIVED", flush=True)