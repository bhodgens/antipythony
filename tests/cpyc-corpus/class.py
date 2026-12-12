class Point:
    def __init__(self, x, y):
        self.x = x
        self.y = y

    def mag2(self):
        return self.x * self.x + self.y * self.y

p = Point(3, 4)
m = p.mag2()
print(m, p.x, p.y)
