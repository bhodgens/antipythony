"""S2 probe driver: staged pydantic 2.14.1 import chain (issue #20 dependency chain).

Stages:
  S0: import pydantic_core (shim)
  S1: import pydantic (the __init__ + lazy-import surface)
  S2: from pydantic import BaseModel
  D : instantiate + field round-trip
"""
import sys

print("STAGE S0 pydantic_core")
import pydantic_core  # noqa: F401
print("S0 OK", pydantic_core.__version__)

print("STAGE S1 import pydantic")
import pydantic  # noqa: F401
print("S1 OK", pydantic.__version__)

print("STAGE S2 from pydantic import BaseModel")
from pydantic import BaseModel

print("S2 OK", BaseModel.__name__)


class ChatMessage(BaseModel):
    role: str
    content: str


print("STAGE D instantiate")
m = ChatMessage(role="user", content="hi")
print("D OK", m.role, m.content)
print("DONE")
