class P5:
    def __set_name__(self, owner, name):
        print("P5 SN")
class C5:
    y = P5()
print("class-body SN done")
