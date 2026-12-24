import sys
sys.path.insert(0, os.environ["RICH_STAGING"])
from rich.console import Console
c = Console(width=80, force_terminal=False, legacy_windows=False, _environ={})
from rich import pretty
class Custom:
    def __repr__(self):
        return "<Custom 0xdeadbeef>"
    def __rich_repr__(self):
        yield "a", 1
        yield "b"
c.print(Custom())
c.print(pretty.pretty_repr({1: "one", 2: [3, 4]}))
import collections
d = collections.OrderedDict([("x", 1), ("y", 2)])
c.print(d)
nt = collections.namedtuple("NT", "p q")(5, 6)
c.print(nt)
