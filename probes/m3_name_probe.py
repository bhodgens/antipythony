"""M3 L12 name-resolution differential probe.

Exercise the lookup_name paths (locals / free cells / class-ns / globals /
builtins / module-globals fallback / NameError) + attr lookups, printing
facts byte-compared vs CPython 3.14.
"""
import sys

# 1. plain local/global/builtin resolution
x = 10
def f():
    y = x + 5
    return y
print("f:", f())

# 2. closure (free cell) resolution
def maker():
    v = []
    def inner():
        v.append(1)
        return len(v)
    return inner
g = maker()
print("closure:", g(), g())

# 3. class-body name resolution before globals (T1-d shape)
__name__check = "kept"
class C:
    __name__ = "C"
    def get(self):
        return self.__name__
print("classns:", C().get(), C.__name__)

# 4. builtins shadowing
print("len:", len([1, 2, 3]))

# 5. NameError text (exact message)
try:
    print(missing_name_xyz)
except NameError as e:
    print("NameError:", str(e))

# 6. UnboundLocalError text
def ub():
    q = None
    del q
    try:
        return q
    except UnboundLocalError as e:
        return str(e)
print("UnboundLocal:", ub())

# 7. nested closures (2-level chain)
def outer():
    a = 1
    def mid():
        b = a + 1
        def core():
            return b + a
        return core
    return mid()
print("nested:", outer()())

# 8. global keyword write-through
counter = 0
def bump():
    global counter
    counter += 1
    return counter
bump(); bump()
print("global:", counter)

# 9. del of a global, then read -> NameError
temp_g = 5
del temp_g
try:
    print(temp_g)
except NameError as e:
    print("del-global:", str(e))

# 10. comprehension name resolution + walrus
vals = [i * 2 for i in range(5)]
print("comp:", vals)
if (w := 7) > 5:
    print("walrus:", w)

# 11. exception class name resolution (S-03-32)
try:
    raise ValueError("boom")
except ValueError as e:
    print("exc:", str(e))

# 12. hot loop over names (perf shape; output = checksum)
total = 0
for i in range(200_000):
    total = total + i % 7
print("checksum:", total)

# 13. attribute miss message
class D:
    pass
try:
    D().nope
except AttributeError as e:
    print("attr-miss:", str(e))

# 14. module-global read inside function defined at module level
helper = lambda k: k * 3
print("lambda:", helper(4))

# 15. nonlocal chain
def nlm():
    z = 0
    def setz():
        nonlocal z
        z = z + 9
    setz()
    return z
print("nonlocal:", nlm())
