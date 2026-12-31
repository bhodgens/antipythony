from datetime import timedelta
td = timedelta(days=2, hours=6)
print(td / timedelta(days=1))
print(divmod(td, timedelta(days=1)))
print(td // timedelta(days=2))
print(td / 2)
