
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

# Simulate corrected ordering: fields_set first, then per-field setattr
object.__setattr__(msg, "__pydantic_fields_set__", set())
object.__setattr__(msg, "__pydantic_extra__", None)
object.__setattr__(msg, "__pydantic_private__", None)
for k, v in (("role","u"),("content","c"),("turn",1)):
    setattr(msg, k, v)   # goes through pydantic __setattr__ handler now
print("dict:", msg.__dict__)
print("reads:", msg.role, msg.content, msg.turn)
print("fields_set:", msg.__pydantic_fields_set__)
print("ORDERING-HYPOTHESIS-CONFIRMED")
