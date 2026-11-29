# G10 driver — tp_new's return value decides the object; run byte-exact on
# both arms (antipythony + CPython 3.14.7).
#
# RED (pre-fix, antipythony):
#   A is None: False | type: A | inits: 1
#   B identity: False | type: B | inits: 3      <- 1 (A) + 2 (B): the A_init
#                                                count leaks into B's line
# GREEN: identical to expected/g10_tp_new_cpython314_stdout.txt:
#   A is None: True | type: NoneType | inits: 0
#   B identity: True | type: B | inits: 2
import g10_tp_new

g10_tp_new.reset()
a = g10_tp_new.A()
print("A is None:", a is None, "| type:", type(a).__name__, "| inits:", g10_tp_new.inits(), flush=True)
b1 = g10_tp_new.B()
b2 = g10_tp_new.B()
print("B identity:", b1 is b2, "| type:", type(b1).__name__, "| inits:", g10_tp_new.inits(), flush=True)
