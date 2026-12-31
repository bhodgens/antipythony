from datetime import time
t = time(14, 30)
print(t.replace(hour=9, minute=5))
print(t.replace(tzinfo=None))
print(t.hour, t.minute, t.second, t.microsecond)
try:
    time(24, 0)
except ValueError as e:
    print('ValueError:', e)
