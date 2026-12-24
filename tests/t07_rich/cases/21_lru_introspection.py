import sys, os
sys.path.insert(0, os.environ["RICH_STAGING"])
from rich.console import Console
c = Console(width=80, force_terminal=False, legacy_windows=False, _environ={})
import functools
from rich import pretty
@functools.lru_cache(maxsize=32)
def cached_fn(x):
    return x * 2
cached_fn(1)
c.print(type(cached_fn).__name__)
c.print(cached_fn.cache_parameters())
c.print(cached_fn.cache_info())
c.print(cached_fn.__wrapped__.__name__)
c.print(pretty.pretty_repr({"cache_info_hits": cached_fn.cache_info().hits}))
