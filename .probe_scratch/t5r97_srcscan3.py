import os
WT = "/Volumes/tmp/apwt/t5r97"
p = os.path.join(WT, "crates/ap-ce/src/numpy_image.rs")
lines = open(p).read().splitlines()
for i in range(290, 300):
    print(i+1, lines[i])
print("...")
# find where Offsets is constructed / parse entry
for i, l in enumerate(lines):
    if "pub fn parse" in l or "fn offs(" in l or "OFFS" in l:
        print(i+1, l[:120])
