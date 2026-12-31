from datetime import datetime
d = datetime(2024, 7, 15, 13, 45, 30, 123456)
print(d.strftime('%Y-%m-%d'))
print(d.strftime('%H:%M:%S'))
print(d.strftime('%f'))
print(d.strftime('%a %A %b %B'))
print(d.strftime('%j'))
print(d.strftime('%U %W'))
print(d.strftime('%%%Y'))
