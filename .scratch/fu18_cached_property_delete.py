from functools import cached_property
class C:
    @cached_property
    def v(self):
        return 42
c = C()
print(c.v)
del c.v
print(c.v)
