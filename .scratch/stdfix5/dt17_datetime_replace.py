from datetime import datetime
d = datetime(2024, 7, 15, 13, 45, 30)
print(d.replace(year=2030))
print(d.replace(hour=0, minute=0, second=0, microsecond=0))
print(repr(d.replace(tzinfo=None)))
