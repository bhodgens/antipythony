# gh #614 differential driver: the ce shim's validate_python(self_instance=..)
# face must populate validated model fields onto the instance (the S2-instantiate
# wall). Run BOTH arms and diff the tagged lines byte-exact:
#   CPython:  /opt/homebrew/bin/python3.14 gh614_validate_python_driver.py
#             (real pydantic_core — the oracle posture)
#   product:  APX_EXT_DIR=t3chat/deps antipythony run gh614_validate_python_driver.py
#             (the C shim face under test)
# Every print is a tagged pin line; the fixture is the CPython arm's stdout.
import sys

from pydantic import BaseModel


class ChatMessage(BaseModel):
    role: str
    content: str
    turn: int


m = ChatMessage(role="user", content="hello", turn=3)
print("OK", m.role, m.content, m.turn)
print("FS", sorted(m.__pydantic_fields_set__))
print("EXTRA", m.__pydantic_extra__)
print("PRIVATE", m.__pydantic_private__)

# round 2: a fresh instance must not inherit stale state
m2 = ChatMessage(role="assistant", content="bye", turn=9)
print("OK2", m2.role, m2.content, m2.turn)
print("FS2", sorted(m2.__pydantic_fields_set__))
