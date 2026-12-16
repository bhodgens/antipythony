xs = [3, 1, 2]
xs.append(5)
xs.sort()
total = sum(xs)
first = xs[0]
last = xs[-1]
sub = xs[1:3]
xs[0] = 99
print(xs, total, first, last, sub)
