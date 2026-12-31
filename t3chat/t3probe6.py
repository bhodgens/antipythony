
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
print("A __dict__ present on inst:", "__dict__" in dir(msg) if False else hasattr(msg, "__dict__"))
d = msg.__dict__
print("B dict repr:", d)
print("C dict type:", type(d).__name__)
try:
    r = d["turn"]
    print("D d['turn'] =", r)
except Exception as e:
    print("D dict['turn'] RAISED:", type(e).__name__, e)
try:
    r = d.get("turn", "MISSING")
    print("E d.get('turn') =", r)
except Exception as e:
    print("E d.get RAISED:", type(e).__name__, e)
print("F len(d):", len(d))
print("G list(d):", list(d))
try:
    it = iter(d)
    print("H iter ok, first:", next(it))
except Exception as e:
    print("H iter RAISED:", type(e).__name__, e)
