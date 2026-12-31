from datetime import date
d = date(2024, 7, 15)
print(d.replace(year=2025))
print(d.replace(month=1, day=1))
print(d == date(2024, 7, 15), d < date(2025, 1, 1))
print(d.year, d.month, d.day)
try:
    date(2023, 2, 29)
except ValueError as e:
    print('ValueError:', e)
