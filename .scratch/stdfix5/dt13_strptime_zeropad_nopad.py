from datetime import datetime
print(datetime.strptime('2024-7-5', '%Y-%m-%d'))
print(datetime.strptime('20240705', '%Y%m%d'))
print(datetime.strptime(' 5', '%d'))
print(datetime.strptime('2024-07-15 5:3:2', '%Y-%m-%d %H:%M:%S'))
