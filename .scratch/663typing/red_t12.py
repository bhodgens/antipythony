from typing import NamedTuple


class P(NamedTuple):
    x: int
    y: str = 'd'


print(P.__annotations__, P.__defaults__, P._fields)
