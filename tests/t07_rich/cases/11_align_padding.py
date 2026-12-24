import sys
sys.path.insert(0, os.environ["RICH_STAGING"])
from rich.console import Console
c = Console(width=80, force_terminal=False, legacy_windows=False, _environ={})
from rich.text import Text
from rich.padding import Padding
c.print(Text("centered", justify="center"))
c.print(Text("right", justify="right"))
c.print(Padding("padded block", (1, 2)))
c.print(Text("left", justify="left"))
c.print("    indent\tstop")
