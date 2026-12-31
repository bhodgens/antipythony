from datetime import date
print(type(date.today()).__name__)
d = date(2024, 7, 15)
print(d.weekday(), d.isoweekday())
print(d.strftime('%A'), d.strftime('%a'))
d2 = date(2000, 1, 1)
print(d2.weekday(), d2.isoweekday())
