import sys
sys.path.insert(0, os.environ["RICH_STAGING"])
from rich.console import Console
c = Console(width=80, force_terminal=False, legacy_windows=False, _environ={})
from dataclasses import dataclass, field
from rich import pretty
@dataclass
class Point:
    x: int
    y: int = 0
    tags: list = field(default_factory=list)
p = Point(3, 4, ["a", "b"])
c.print(p)
pretty.pprint(p)
c.print([1, "two", 3.5, {"k": (1, 2)}, None, True])
c.print({"nested": {"deep": [1, 2, 3]}})
