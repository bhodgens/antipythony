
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
print("F __new__ ok, dict before:", getattr(msg, "__dict__", "NO-DICT"))

handler = cls._setattr_handler(msg, "turn", 1)
print("G handler:", handler)

# call the handler manually = what __setattr__ does
try:
    handler(msg, "turn", 1)
    print("J handler-call OK; dict now:", msg.__dict__)
    print("J2 fields_set:", msg.__pydantic_fields_set__)
except Exception as e:
    import traceback; traceback.print_exc()
    print("J handler-call RAISED:", type(e).__name__, e)

# Now simulate BaseModel.__init__ manually:
try:
    data = {"role":"user","content":"hello","turn":1}
    v = cls.__pydantic_validator__
    print("K validator:", type(v).__name__)
    ret = v.validate_python(data, self_instance=msg)
    print("L validate_python returned:", ret is msg)
    print("M dict:", msg.__dict__)
    print("N reads:", msg.role, msg.content, msg.turn)
except Exception as e:
    import traceback; traceback.print_exc()
    print("O RAISED:", type(e).__name__, str(e)[:200])
