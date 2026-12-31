from datetime import date, timedelta
d = date(2024, 2, 28)
print(d + timedelta(days=1))
print(d + timedelta(days=2))
print(date(2024, 3, 1) - timedelta(days=1))
print((date(2024, 12, 31) - date(2024, 1, 1)).days)
print(date(2024, 1, 1) - date(2024, 12, 31))
