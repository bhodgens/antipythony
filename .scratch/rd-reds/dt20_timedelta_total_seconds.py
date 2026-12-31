from datetime import timedelta
print(timedelta(days=1).total_seconds())
print(timedelta(hours=1, minutes=30).total_seconds())
print(timedelta(seconds=1, microseconds=500).total_seconds())
print(timedelta().total_seconds())
print(timedelta(days=-1, seconds=86399).total_seconds())
