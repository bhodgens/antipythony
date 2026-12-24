import sys
sys.path.insert(0, os.environ["RICH_STAGING"])
from rich.console import Console
c = Console(width=80, force_terminal=False, legacy_windows=False, _environ={})
from rich.tree import Tree
t = Tree("root")
b = t.add("branch1")
b.add("leaf1")
b.add("leaf2")
t.add("branch2")
c.print(t)
