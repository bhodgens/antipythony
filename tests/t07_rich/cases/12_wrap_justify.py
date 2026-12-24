import sys
sys.path.insert(0, os.environ["RICH_STAGING"])
from rich.console import Console
c = Console(width=80, force_terminal=False, legacy_windows=False, _environ={})
from rich.text import Text
long = "the quick brown fox jumps over the lazy dog again and again for width testing"
c.print(Text(long, justify="left"), no_wrap=False)
c.print(Text(long, justify="full"))
c.print(Text(long, justify="center"))
c.print(Text("supercalifragilisticexpialidocious_and_unbreakable", overflow="ellipsis"))
