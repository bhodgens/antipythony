from collections import deque
d = deque([1, 2, 3, 2])
d.remove(2)
print(d)
d.reverse()
print(d)
d.clear()
print(d)
try:
    d.pop()
except IndexError as e:
    print('IndexError:', e)
