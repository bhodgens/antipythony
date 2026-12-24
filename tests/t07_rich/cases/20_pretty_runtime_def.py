import sys, os
sys.path.insert(0, os.environ["RICH_STAGING"])
from rich.console import Console
c = Console(width=80, force_terminal=False, legacy_windows=False, _environ={})
from rich import pretty
def runtime_fn(a, b=2):
    """Runtime doc."""
    return a + b
import inspect
c.print(str(inspect.signature(runtime_fn)))
c.print(inspect.getsource(runtime_fn))
c.print(pretty.pretty_repr({"fn": runtime_fn.__name__, "doc": runtime_fn.__doc__}))
class Plain: pass
c.print(Plain.__name__)
c.print(bool(Plain.__doc__ is None))
