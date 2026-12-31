from functools import cached_property
class Circle:
    def __init__(self, r):
        self.r = r
        self.computations = 0
    @cached_property
    def area(self):
        self.computations += 1
        return 3.14159 * self.r ** 2
c = Circle(2)
print(round(c.area, 4), c.computations)
print(round(c.area, 4), c.computations)
print('area' in c.__dict__)
