From the str/Enum leaf (fix/599-strenum, landed 50aee682) - T3 next stop.

t3chat S2-instantiate: `ChatMessage(role, content, turn)` fails with
AttributeError `'ChatMessage' object has no attribute 'turn'` wrapped in
`SystemError: <built-in function validate_python> returned a result with an
exception set`.

The pydantic BaseModel.__init__ -> __pydantic_validator__.validate_python
shim face must populate validated fields onto the instance (or surface the
inner error cleanly instead of the wrapped SystemError). Blocking the t3chat
ladder at S2-instantiate (the stage after the newly-passed S2 import).

CPython arm: S2-instantiate green (`msg.role msg.content msg.turn` printed).
