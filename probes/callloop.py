def helper(x):
    return x + 1
def f(n):
    total = 0
    i = 0
    while i < n:
        total = helper(total + i)
        i += 1
    return total
print(f(2000000))
