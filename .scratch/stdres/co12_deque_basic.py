from collections import deque
d = deque([1, 2, 3])
d.append(4)
print(d)
d.appendleft(0)
print(d)
print(d.popleft(), d.pop())
print(d)
