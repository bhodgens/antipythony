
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
try:
    msg = cls(role="u", content="c", turn=1)
    print("1 instantiate OK:", msg.role, msg.content, msg.turn)
except SystemError as e:
    print("2 SystemError:", str(e)[:120])
except Exception as e:
    print("3 other:", type(e).__name__, str(e)[:120])

# check __init__ override status
print("4 __init__ overridden?:", cls.__pydantic_custom_init__)
print("5 __init__ is base:", getattr(cls.__init__, "__pydantic_base_init__", "NO-ATTR"))
print("6 cls.__init__:", cls.__init__)
