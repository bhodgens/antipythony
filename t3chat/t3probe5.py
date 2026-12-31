
import sys
print("P0")
import pydantic_core as pc
print("pc file:", getattr(pc, "__file__", None))
print("pc path:", getattr(pc, "__path__", None))
import pydantic
from pydantic import BaseModel

class ChatMessage(BaseModel):
    role: str
    content: str
    turn: int

cls = ChatMessage
msg = cls.__new__(cls)
v = cls.__pydantic_validator__
print("v:", v, type(v).__name__)
sv_type = type(v)
print("sv module:", sv_type.__module__ if hasattr(sv_type, "__module__") else "?")
# call and instrument object.__setattr__ override to see what the shim writes
import builtins
orig = object.__setattr__
sets = []
class Spy:
    pass
# simpler: after failure, dump dict
try:
    ret = v.validate_python({"role":"u","content":"c","turn":1}, self_instance=msg)
    print("returned is msg:", ret is msg)
except SystemError as e:
    print("SystemError:", e)
print("dict after failure:", msg.__dict__)
