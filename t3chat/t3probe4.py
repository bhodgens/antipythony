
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
print("validator type:", type(v).__name__)
print("validate method owner:", type(v).validate_python)

# manual call: does the shim's setattr path actually take effect?
data = {"role":"user","content":"hello","turn":1}
ret = v.validate_python(data, self_instance=msg)
print("returned is msg:", ret is msg)
print("dict after:", msg.__dict__)
for k in ("role","content","turn"):
    print("read", k, "=", getattr(msg, k, "MISSING"))
print("fields_set:", getattr(msg, "__pydantic_fields_set__", "MISSING"))
print("extra:", getattr(msg, "__pydantic_extra__", "MISSING"))
