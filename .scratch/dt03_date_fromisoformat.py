from datetime import date
print(date.fromisoformat('2024-07-15'))
print(date.fromisoformat('20240715'))
try:
    date.fromisoformat('2024-13-01')
except ValueError as e:
    print('ValueError:', e)
try:
    date.fromisoformat('2024-7-15')
except ValueError as e:
    print('ValueError:', e)
