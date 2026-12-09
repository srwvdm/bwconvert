# The proposals of the two stages for one negative that was held out, best first, as patches for contact sheets, so that they can be judged by
# eye (not only against the spots picked by hand). Usage: topk.py <planes> <tag> <outdir> [K=60] [pool=1200]
import sys, json, os, glob
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__))); sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), 'libs'))
import numpy as np
from scipy import ndimage as ndi
from sklearn.ensemble import GradientBoostingClassifier
import featlib

planes, tag, out = sys.argv[1], sys.argv[2], sys.argv[3]
K = int(sys.argv[4]) if len(sys.argv) > 4 else 60
POOL = int(sys.argv[5]) if len(sys.argv) > 5 else 1200
P = featlib.P
rng = np.random.default_rng(11)
os.makedirs(out, exist_ok=True)

def group(t):
    return t.split('_')[0] + ('_' + t.split('_')[1] if t.startswith('Blad') else '')

def comps_of(t, thr):
    meta = json.load(open(os.path.join(planes, t + '.json')))
    h, w = meta['h'], meta['w']
    L = np.fromfile(os.path.join(planes, t + '.u16'), dtype='<u2').reshape(h, w)
    prob = np.load(os.path.join(planes, 'probs', t + '.npy')).astype(np.float32) / 255.0
    mask = prob >= thr
    lab, n = ndi.label(mask)
    idx = np.arange(1, n + 1)
    sizes = ndi.sum(mask, lab, idx); cms = ndi.center_of_mass(mask, lab, idx); mean = ndi.mean(prob, lab, idx); mx = ndi.maximum(prob, lab, idx)
    sl = ndi.find_objects(lab)
    out_c = []
    for i, (sz, (cy, cx), mp, mxp) in enumerate(zip(sizes, cms, mean, mx)):
        if not (3 <= sz <= 3000): continue
        o = sl[i]
        ext = max(o[0].stop - o[0].start, o[1].stop - o[1].start)
        marked = any(np.hypot(cx - s['x'], cy - s['y']) <= max(s['r'], 3) + 6 for s in meta['spots'])
        out_c.append((cx, cy, float(sz), float(mp), float(mxp), float(ext), marked))
    return L, out_c

def patch(L, cx, cy):
    h, w = L.shape
    x, y = int(round(cx)), int(round(cy))
    ys = np.clip(np.arange(y - P // 2, y + P // 2), 0, h - 1); xs = np.clip(np.arange(x - P // 2, x + P // 2), 0, w - 1)
    return (L[np.ix_(ys, xs)].astype(np.float32) / 65535.0 * 255 + 0.5).astype(np.uint8)

def feats_of(L, c):
    cx, cy, sz, mp, mxp, ext, marked = c
    f = featlib.feats(patch(L, cx, cy).astype(np.float32) / 255.0, {'kind': 0, 'r': 0, 'strength': 0, 'len': 0})
    return np.concatenate([f, [np.log1p(sz), mp, mxp, ext]])

# stage 2 trained on every other film group (as in stage2.py)
tags = [os.path.basename(p)[:-4] for p in sorted(glob.glob(os.path.join(planes, 'probs', '*.npy')))]
X, y = [], []
for t in tags:
    if group(t) == group(tag): continue
    L, cs = comps_of(t, 0.4)
    pos = [c for c in cs if c[6]]; neg = [c for c in cs if not c[6]]
    if len(neg) > 250: neg = [neg[i] for i in rng.choice(len(neg), 250, replace=False)]
    for c in pos + neg:
        X.append(feats_of(L, c)); y.append(1 if c[6] else 0)
    print('trained on', t, flush=True)
m = GradientBoostingClassifier(n_estimators=150, max_depth=3, learning_rate=0.08, subsample=0.8, random_state=1).fit(np.array(X), np.array(y))

L, cs = comps_of(tag, 0.6)
cs.sort(key=lambda c: -c[3])
cs = cs[:POOL]
F = np.array([feats_of(L, c) for c in cs])
sc = m.predict_proba(F)[:, 1]
order = np.argsort(-sc)[:K]
meta_out, blob = [], bytearray()
for rank, i in enumerate(order):
    cx, cy, sz, mp, mxp, ext, marked = cs[i]
    blob += patch(L, cx, cy).tobytes()
    meta_out.append({'kind': 0, 'x': cx, 'y': cy, 'r': float(np.sqrt(sz / np.pi)), 'strength': float(sc[i]), 'len': 0, 'marked': bool(marked), 'rank': rank})
open(os.path.join(out, tag + '.f32'), 'wb').write(bytes(blob))
json.dump(meta_out, open(os.path.join(out, tag + '.json'), 'w'))
print('%d of %d components in the pool; top %d: %d lie at a hand-picked spot' % (len(cs), len(cs), K, sum(1 for m_ in meta_out if m_['marked'])))
