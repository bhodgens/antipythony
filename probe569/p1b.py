import enum
class Color(enum.Enum):
    RED = 1
    GREEN = 2
print("direct-class-repr:", repr(Color.RED))
print("direct-class-str:", str(Color.RED))
print("direct-len:", len(Color))
print("direct-iter:", str(list(Color)))
try:
    print("direct-call:", repr(Color(2)))
except Exception as e:
    print("direct-call-err:", type(e).__name__, str(e))
print("direct-name:", repr(Color["BLUE"]))
