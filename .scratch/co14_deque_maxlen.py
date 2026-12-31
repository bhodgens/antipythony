from collections import deque
d = deque([1, 2], maxlen=3)
print(d, d.maxlen)
d.extend([3, 4])
print(d)
d.appendleft(9)
print(d)
e = deque(maxlen=2)
e += 'ab'
print(e)
