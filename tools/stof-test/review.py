# What the pixel model proposes on a negative it has not seen, apart from the spots that were picked by hand: the components of
# its probability map (>= thr, 3..3000 pixels) that lie far from every hand-picked spot, as patches for contact sheets
# (make_sheets.py reads them as ordinary candidates). Usage: review.py <planes> <outdir> <thr> <tag>...
import sys, json, os
sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), 'libs'))
import numpy as np
from scipy import ndimage as ndi

planes, out, thr = sys.argv[1], sys.argv[2], float(sys.argv[3])
os.makedirs(out, exist_ok=True)
P = 160
for tag in sys.argv[4:]:
    meta = json.load(open(os.path.join(planes, tag + '.json')))
    h, w = meta['h'], meta['w']
    L = np.fromfile(os.path.join(planes, tag + '.u16'), dtype='<u2').reshape(h, w)
    prob = np.load(os.path.join(planes, 'probs', tag + '.npy')).astype(np.float32) / 255.0
    mask = prob >= thr
    lab, n = ndi.label(mask)
    idx = np.arange(1, n + 1)
    sizes = ndi.sum(mask, lab, idx)
    cms = ndi.center_of_mass(mask, lab, idx)
    means = ndi.mean(prob, lab, idx)
    yy, xx = np.mgrid[0:h, 0:w] if False else (None, None)
    spots = meta['spots']
    items = []
    for i, (sz, (cy, cx), mp) in enumerate(zip(sizes, cms, means)):
        if not (3 <= sz <= 3000): continue
        if any(np.hypot(cx - s['x'], cy - s['y']) <= max(s['r'], 3) + 20 for s in spots): continue
        items.append((float(mp), float(cx), float(cy), float(sz)))
    print('%s: %d components >= %.2f far from hand spots' % (tag, len(items), thr))
    top = np.float32(L.max())
    meta_out, blob = [], bytearray()
    for mp, cx, cy, sz in items:
        x, y = int(round(cx)), int(round(cy))
        ys = np.clip(np.arange(y - P // 2, y + P // 2), 0, h - 1); xs = np.clip(np.arange(x - P // 2, x + P // 2), 0, w - 1)
        patch = (L[np.ix_(ys, xs)].astype(np.float32) / 65535.0 * 255 + 0.5).astype(np.uint8)
        blob += patch.tobytes()
        meta_out.append({'kind': 0, 'x': cx, 'y': cy, 'r': float(np.sqrt(sz / np.pi)), 'strength': mp, 'len': 0})
    open(os.path.join(out, tag + '.f32'), 'wb').write(bytes(blob))
    json.dump(meta_out, open(os.path.join(out, tag + '.json'), 'w'))
