# descfunc_probe.py — the gh #75 mint-and-call differential driver. Run
# under BOTH antipythony native and CPython 3.14 with the extension
# importable; stdout + rc must be byte-identical.
import sys

sys.path.insert(0, ".")
import descfunc

# D1: the pybind descriptor shape minted then CALLED — raw pycfunc call,
# instancemethod call, the type-name face, and the GET_FUNCTION route.
print(descfunc.mint_and_call())

# D2: exception behavior through the im -> func -> dispatcher hop.
try:
    descfunc.mint_and_raise()
    print("no-raise (WRONG)")
except ValueError as e:
    print("caught:", e)

print("DONE")
