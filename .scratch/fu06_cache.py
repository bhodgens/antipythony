from functools import cache
calls = 0
@cache
def fib(n):
    global calls; calls += 1
    return n if n < 2 else fib(n-1) + fib(n-2)
print(fib(10), calls)
print(cache.__name__ if hasattr(cache, '__name__') else 'obj')
