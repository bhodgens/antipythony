import sys, os
sys.path.insert(0, os.environ["RICH_STAGING"])
from rich.console import Console
c = Console(width=80, force_terminal=False, legacy_windows=False, _environ={})
from rich.traceback import Traceback
def inner():
    raise ValueError("boom value")
def outer():
    inner()
try:
    outer()
except ValueError as e:
    tb = Traceback.from_exception(type(e), e, e.__traceback__, width=80)
    c.print(tb)
