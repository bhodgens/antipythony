
import sys
import pydantic_core as pc
import pydantic
from pydantic import BaseModel

class ChatMessage(BaseModel):
    role: str
    content: str
    turn: int

cls = ChatMessage
msg = cls.__new__(cls)
d = msg.__dict__
d["role"]="u"; d["content"]="c"; d["turn"]=1
d["__pydantic_fields_set__"] = {"role","content","turn"}
d["__pydantic_extra__"] = None
d["__pydantic_private__"] = None
print("reads:", msg.role, msg.content, msg.turn)
print("fs:", msg.__pydantic_fields_set__)
print("extra is None:", msg.__pydantic_extra__ is None)
# and BaseModel.__init__ full path:
msg2 = ChatMessage(role="user", content="hello", turn=1)
print("full init:", msg2.role, msg2.content, msg2.turn)
