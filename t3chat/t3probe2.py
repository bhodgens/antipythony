
import sys
print("P0")
import pydantic_core as pc
import pydantic
from pydantic import BaseModel
from pydantic._internal import _fields

class ChatMessage(BaseModel):
    role: str
    content: str
    turn: int

cls = ChatMessage
print("A class_vars:", cls.__class_vars__)
print("B is_valid_field_name(turn):", _fields.is_valid_field_name("turn"))
attr = getattr(cls, "turn", "MISSING")
print("C getattr(cls,turn):", type(attr).__name__, repr(attr)[:60])
print("D model_config:", cls.model_config)
print("E __pydantic_fields__ has turn:", "turn" in cls.__pydantic_fields__)

# now trace _setattr_handler itself
msg = cls.__new__(cls)
print("F __new__ ok")
try:
    handler = cls._setattr_handler(msg, "turn", 1)
    print("G handler:", handler)
except Exception as e:
    print("G _setattr_handler RAISED:", type(e).__name__, e)

try:
    object.__setattr__(msg, "turn", 1)
    print("H object.__setattr__ ok, read back:", msg.turn)
except Exception as e:
    print("H object.__setattr__ RAISED:", type(e).__name__, e)

# now full __init__ but catch
try:
    msg2 = ChatMessage(role="user", content="hello", turn=1)
    print("I instantiate OK:", msg2.role, msg2.content, msg2.turn)
except Exception as e:
    print("I instantiate RAISED:", type(e).__name__, str(e)[:120])
