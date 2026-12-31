from datetime import datetime, timedelta
d = datetime(2024, 7, 15, 13, 45, 30)
print(d + timedelta(days=1, hours=2))
print(d - timedelta(weeks=1))
print(d + timedelta(microseconds=1))
print(d - datetime(2024, 7, 14))
