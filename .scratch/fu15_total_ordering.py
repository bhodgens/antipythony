from functools import total_ordering
@total_ordering
class Num:
    def __init__(self, v):
        self.v = v
    def __eq__(self, other):
        return self.v == other.v
    def __lt__(self, other):
        return self.v < other.v
print(Num(1) < Num(2), Num(2) > Num(1), Num(1) <= Num(1), Num(1) >= Num(2), Num(1) == Num(1))
