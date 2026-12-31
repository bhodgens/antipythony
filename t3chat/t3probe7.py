
import sys
print("P0")
import pydantic_core as pc
import pydantic
from pydantic import BaseModel

class ChatMessage(BaseModel):
    role: str
    content: str
    turn: int

cls = ChatMessage
msg = cls.__new__(cls)
v = cls.__pydantic_validator__
try:
    ret = v.validate_python({"role":"u","content":"c","turn":1}, self_instance=msg)
except SystemError as e:
    pass
d = msg.__dict__
print("1 d.get role:", d.get("role"))
print("2 hasattr msg role:", hasattr(msg, "role"))
try:
    ga = object.__getattribute__(msg, "role")
    print("3 obj.__getattribute__ role:", ga)
except Exception as e:
    print("3 obj.__getattribute__ role RAISED:", type(e).__name__, e)
try:
    ga = object.__getattribute__(msg, "turn")
    print("4 obj.__getattribute__ turn:", ga)
except Exception as e:
    print("4 obj.__getattribute__ turn RAISED:", type(e).__name__, e)
print("5 getattr(msg,'role'):", getattr(msg, "role", "MISSING"))
print("6 getattr(msg,'turn'):", getattr(msg, "turn", "MISSING"))
# CPython dict-first instance-attr read vs our runtime: probe a PLAIN class too
class Plain:
    pass
p = Plain()
object.__setattr__(p, "x", 5)
print("7 plain getattr x:", getattr(p, "x", "MISSING"), "objga:", object.__getattribute__(p, "x"))
