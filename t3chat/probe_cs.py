import colorsys, json, itertools
out = []
for rgb in itertools.product([0.0,0.1,0.25,0.3333333333,0.5,0.6180339887,0.75,0.9,1.0], repeat=3):
    hls = colorsys.rgb_to_hls(*rgb)
    back = colorsys.hls_to_rgb(*hls)
    hsv = colorsys.rgb_to_hsv(*rgb)
    back2 = colorsys.hsv_to_rgb(*hsv)
    yiq = colorsys.rgb_to_yiq(*rgb)
    back3 = colorsys.yiq_to_rgb(*yiq)
    out.append([repr(rgb), repr(hls), repr(back), repr(hsv), repr(back2), repr(yiq), repr(back3)])
for row in out:
    print(json.dumps(row))
