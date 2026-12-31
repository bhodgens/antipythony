# gh #466 PEP 678 add_note/__notes__ — CPython 3.14.7 truth table (live-probed)

Storage/attr face:
- getattr(e,"__notes__") pre-note: AttributeError "'{cls}' object has no attribute '__notes__'" (cls = receiver class)
- add_note(str): lazily creates list via FULL getattr resolution (instance dict, else class MRO).
  Class-level list found through MRO -> appended IN PLACE, no instance-dict entry (probe6/override).
  Instance dict present but not a list -> TypeError "Cannot add note: __notes__ is not a list"
  (also for None, tuple, dict — but a list SUBCLASS instance is a list and appends).
- add_note returns None; notes append in order; repr is a plain list.

Errors:
- arity: TypeError "BaseException.add_note() takes exactly one argument (N given)"
  (direct-call form uses the DEFINING class BaseException; star-call uses receiver class — divergence recorded, not pinned)
- non-str: TypeError "add_note() argument must be str, not T" (no prefix; T from type NAME, None prints "None"; bool prints "bool")

Rendering (traceback.format_exception / format_exception_only / uncaught hook):
- str(e) and repr(e) NEVER show notes.
- Notes render AFTER the "ExcType: msg" footer, one line per newline-split
  segment of each note; empty note -> blank line; multi-line note -> N lines.
- Chained: each link renders its own notes inside its own section; late notes
  on the live __cause__ object appear (object identity).
- format_exception_only returns list: ['ExcType: msg\n', 'note\n', ...].

Re-raise survival: notes ride the instance attrs — bare `raise`, `raise e`,
stored-and-reraised-elsewhere, and generator.throw relays all preserve.

Not required: pickle/copy (CPython carries via __dict__; our reduce path
copies attrs, untested here).
