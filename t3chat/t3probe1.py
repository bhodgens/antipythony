
import sys
print("P0 import pydantic_core")
import pydantic_core as pc
print("P0 OK", type(pc.Model).__name__)
print("P1 import pydantic")
import pydantic
print("P1 OK", pydantic.VERSION)
from pydantic import BaseModel

class ChatMessage(BaseModel):
    role: str
    content: str
    turn: int

print("P2 introspect class")
print("handlers:", type(ChatMessage).__dict__.get("__pydantic_setattr_handlers__", "MISSING-IN-CLASS-DICT"))
inst_attrs = []
try:
    h = ChatMessage.__pydantic_setattr_handlers__
    print("handlers attr OK:", h)
except AttributeError as e:
    print("handlers attr RAISES:", e)
print("fields:", ChatMessage.__pydantic_fields__ if hasattr(ChatMessage, "__pydantic_fields__") else "NO-FIELDS-ATTR")
