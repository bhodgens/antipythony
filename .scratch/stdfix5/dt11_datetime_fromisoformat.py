from datetime import datetime
print(datetime.fromisoformat('2024-07-15T13:45:30'))
print(datetime.fromisoformat('2024-07-15 13:45:30.123456'))
print(datetime.fromisoformat('2024-07-15T13:45:30+00:00'))
print(datetime.fromisoformat('2024-07-15'))
try:
    datetime.fromisoformat('not a date')
except ValueError as e:
    print('ValueError:', e)
