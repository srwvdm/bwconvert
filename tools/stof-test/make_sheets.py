# Contact sheets of candidate dust spots for labelling: for each candidate a close-up (64 px around it, enlarged 3x, stretched) and
# its surroundings (160 px, not enlarged), so one can tell a mark on quiet film from picture detail.
# Usage: [ONLY=prefix,prefix] [NAME=a] make_sheets.py <dustdata> <sheets> [blobs_per_negative hairs_per_negative hand_per_negative]
import sys, json, glob, os, random
sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), 'libs'))
import numpy as np
from PIL import Image, ImageDraw, ImageFont

P, C, Z = 160, 64, 3
COLS, ROWS = 3, 5
CW, CH = C * Z + P + 8, C * Z + 4
src, dst = sys.argv[1], sys.argv[2]
nb = int(sys.argv[3]) if len(sys.argv) > 3 else 8
nh = int(sys.argv[4]) if len(sys.argv) > 4 else 3
nd = int(sys.argv[5]) if len(sys.argv) > 5 else 0
os.makedirs(dst, exist_ok=True)
rnd = random.Random(7)
only = [x for x in os.environ.get('ONLY', '').split(',') if x]
name = os.environ.get('NAME', 's')
items = []  # (tag, index)
for jf in sorted(glob.glob(os.path.join(src, '*.json'))):
    tag = os.path.basename(jf)[:-5]
    if only and not any(tag.startswith(o) for o in only): continue
    c = json.load(open(jf))
    for kind, n in ((0, nb), (1, nh), (2, nd)):
        ids = [i for i, x in enumerate(c) if x['kind'] == kind]
        ids.sort(key=lambda i: -c[i]['strength'])
        if len(ids) > n and kind != 1: ids = [ids[k * len(ids) // n] for k in range(n)]  # spread over the strengths
        elif len(ids) > n: ids = rnd.sample(ids, n)
        items += [(tag, i) for i in ids]
rnd.shuffle(items)
per = COLS * ROWS
try:
    font = ImageFont.load_default(size=13)
except TypeError:
    font = ImageFont.load_default()
cache = {}
def patches(tag):
    if tag not in cache:
        cache.clear()
        cache[tag] = np.fromfile(os.path.join(src, tag + '.f32'), dtype=np.uint8).reshape(-1, P, P).astype(np.float32) / 255.0
    return cache[tag]
def stretch(a, lo_p=1, hi_p=99.5, min_range=0.12):
    lo, hi = np.percentile(a, lo_p), np.percentile(a, hi_p)
    if hi - lo < min_range: mid = (hi + lo) / 2; lo, hi = mid - min_range / 2, mid + min_range / 2
    return (np.clip((a - lo) / (hi - lo), 0, 1) * 255).astype(np.uint8)
index = []
for s in range(0, len(items), per):
    chunk = items[s:s + per]
    sheet = Image.new('L', (COLS * CW, ROWS * CH), 24)
    d = ImageDraw.Draw(sheet)
    for k, (tag, i) in enumerate(chunk):
        p = patches(tag)[i]
        o = (P - C) // 2
        close = Image.fromarray(stretch(p[o:o + C, o:o + C])).resize((C * Z, C * Z), Image.NEAREST)
        ctx = Image.fromarray(stretch(p, 0.5, 99.5, 0.2))
        ox, oy = (k % COLS) * CW + 2, (k // COLS) * CH + 2
        sheet.paste(close, (ox, oy))
        sheet.paste(ctx, (ox + C * Z + 4, oy + (C * Z - P) // 2))
        c = C * Z // 2
        for t in (c, c + 1):  # ticks on the close-up's borders at the candidate's centre
            d.line([(ox + t, oy), (ox + t, oy + 7)], fill=255); d.line([(ox + t, oy + C * Z - 8), (ox + t, oy + C * Z - 1)], fill=255)
            d.line([(ox, oy + t), (ox + 7, oy + t)], fill=255); d.line([(ox + C * Z - 8, oy + t), (ox + C * Z - 1, oy + t)], fill=255)
        cx = ox + C * Z + 4 + P // 2; cy = oy + (C * Z - P) // 2 + P // 2
        d.line([(cx, cy - 12), (cx, cy - 7)], fill=255); d.line([(cx, cy + 7), (cx, cy + 12)], fill=255)  # marks around the centre of the context
        d.line([(cx - 12, cy), (cx - 7, cy)], fill=255); d.line([(cx + 7, cy), (cx + 12, cy)], fill=255)
        d.rectangle([ox, oy + 9, ox + 22, oy + 25], fill=0)
        d.text((ox + 3, oy + 10), str(k + 1), fill=255, font=font)
    n = len(index)
    sheet.save(os.path.join(dst, name + '%03d.png' % n))
    index.append([[tag, i] for tag, i in chunk])
json.dump(index, open(os.path.join(dst, name + '_index.json'), 'w'))
print(len(items), 'candidates on', len(index), 'sheets')
