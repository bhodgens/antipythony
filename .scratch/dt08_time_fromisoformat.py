from datetime import time
print(time.fromisoformat('13:45:30'))
print(time.fromisoformat('13:45'))
print(time.fromisoformat('13:45:30.123456'))
print(time.fromisoformat('134530'))
try:
    time.fromisoformat('25:00')
except ValueError as e:
    print('ValueError:', e)
