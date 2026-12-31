
import sys, traceback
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
# Manually replicate BaseModel.__init__ body:
try:
    v = msg.__pydantic_validator__
    print("1 validator attr on instance OK:", v)
except AttributeError as e:
    print("1 instance has no __pydantic_validator__:", e)
    v = cls.__pydantic_validator__

# How does the instance get the validator? through the class. Call it with self_instance
try:
    ret = v.validate_python({"role":"u","content":"c","turn":1}, self_instance=msg)
    print("2 validate OK ret is msg:", ret is msg)
    print("3 now setattr-handlers leg: empty dict get ->", cls.__pydantic_setattr_handlers__.get("turn"))
except Exception as e:
    import traceback; traceback.print_exc()
    print("4 RAISED:", type(e).__name__, str(e)[:200])

# full __init__ call with traceback
msg2 = cls.__new__(cls)
try:
    cls.__init__(msg2, **{"role":"u","content":"c","turn":1})
    print("5 __init__ OK", msg2.role, msg2.turn)
except Exception as e:
    print("6 __init__ RAISED:")
    traceback.print_exc()
