# A pixel-wise dust finder learned from the spots a person picked by hand. Per pixel a few dozen numbers from several scales (how much
# darker or lighter than its surroundings, ridge and blob strength, how rough the surroundings are, how bright); boosted trees
# learn which pixels are marks. Usage: pixtrain.py <planes> [model.json]
import sys, json, glob, os, time
sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), 'libs'))
import numpy as np
from scipy import ndimage as ndi
from sklearn.ensemble import GradientBoostingClassifier, HistGradientBoostingClassifier
import pickle

planes = sys.argv[1]
rng = np.random.default_rng(3)

def load(tag):
    meta = json.load(open(os.path.join(planes, tag + '.json')))
    L = np.fromfile(os.path.join(planes, tag + '.u16'), dtype='<u2').reshape(meta['h'], meta['w']).astype(np.float32) / 65535.0
    return L, meta

def hessian_ev(L, s):
    """The two eigenvalues of the Hessian at scale s (scale-normalised): big positive = a dark ridge or blob, big negative = a light one."""
    a = ndi.gaussian_filter(L, s, order=(0, 2)) * s * s
    b = ndi.gaussian_filter(L, s, order=(2, 0)) * s * s
    c = ndi.gaussian_filter(L, s, order=(1, 1)) * s * s
    m = (a + b) / 2; r = np.sqrt(((a - b) / 2) ** 2 + c * c)
    return m + r, m - r

def feature_maps(L):
    """The feature planes of a picture (a list of float32 arrays and their names)."""
    g = {s: ndi.gaussian_filter(L, s) for s in (1.0, 2.0, 4.0, 8.0, 16.0)}
    rough = ndi.gaussian_filter(np.abs(L - g[2.0]), 8.0)  # how rough the surroundings are
    rough2 = ndi.gaussian_filter(np.abs(L - g[4.0]), 16.0)
    f, names = [], []
    def add(n, a): f.append(a.astype(np.float32)); names.append(n)
    add('c_1_4', g[1.0] - g[4.0]); add('c_2_8', g[2.0] - g[8.0]); add('c_4_16', g[4.0] - g[16.0]); add('c_0_2', L - g[2.0])
    add('level', g[16.0]); add('rough', rough); add('rough2', rough2)
    for s in (1.5, 3.0):
        hi, lo = hessian_ev(L, s)
        add('hmax_%g' % s, hi); add('hmin_%g' % s, lo)
        add('hmax_n_%g' % s, hi / (rough + 0.004)); add('hmin_n_%g' % s, lo / (rough + 0.004))
    gy, gx = np.gradient(g[2.0]); add('grad', np.hypot(gx, gy))
    add('c_1_4_n', (g[1.0] - g[4.0]) / (rough + 0.004)); add('c_2_8_n', (g[2.0] - g[8.0]) / (rough + 0.004))
    return f, names

def disc_mask(shape, spots, grow=0.0):
    m = np.zeros(shape, bool)
    for s in spots:
        r = max(s['r'], 3.0) + grow
        x0, x1, y0, y1 = int(s['x'] - r - 1), int(s['x'] + r + 2), int(s['y'] - r - 1), int(s['y'] + r + 2)
        x0, y0 = max(x0, 0), max(y0, 0); x1, y1 = min(x1, shape[1]), min(y1, shape[0])
        if x1 <= x0 or y1 <= y0: continue
        yy, xx = np.mgrid[y0:y1, x0:x1]
        m[y0:y1, x0:x1] |= np.hypot(xx - s['x'], yy - s['y']) <= r
    return m

def samples(tag, n_neg=120000):
    L, meta = load(tag)
    f, names = feature_maps(L)
    spots = meta['spots']
    inside = disc_mask(L.shape, spots)
    far = ~disc_mask(L.shape, spots, grow=None or 0) if False else ~disc_mask(L.shape, [dict(s, r=3 * max(s['r'], 3) + 8) for s in spots])
    # positives: in a hand spot, the pixels that stand out most from their surroundings
    local = np.abs(L - ndi.gaussian_filter(L, 6.0))
    pos = np.zeros(L.shape, bool)
    for s in spots:
        d = disc_mask(L.shape, [s])
        if not d.any(): continue
        thr = 0.5 * local[d].max()
        pos |= d & (local >= thr)
    ys, xs = np.nonzero(pos)
    # negatives: half anywhere far from the spots, half among the pixels that stand out most (the hard ones)
    cand = np.flatnonzero(far.ravel())
    uni = rng.choice(cand, size=min(n_neg // 2, len(cand)), replace=False)
    strong = np.abs(f[0]).ravel()
    thr = np.quantile(strong[cand[::37]], 0.97)
    hard_pool = cand[strong[cand] >= thr]
    hard = rng.choice(hard_pool, size=min(n_neg // 2, len(hard_pool)), replace=False)
    neg = np.concatenate([uni, hard])
    pidx = ys * L.shape[1] + xs
    idx = np.concatenate([pidx, neg])
    X = np.stack([a.ravel()[idx] for a in f], axis=1)
    y = np.concatenate([np.ones(len(pidx)), np.zeros(len(neg))])
    return X, y, names, (f, L, meta, inside)

if __name__ == '__main__':
    tags = [os.path.basename(p)[:-5] for p in sorted(glob.glob(os.path.join(planes, '*.json'))) if os.path.exists(p[:-5] + '.u16')]
    tags = [t for t in tags if json.load(open(os.path.join(planes, t + '.json')))['spots']]
    print(len(tags), 'negatives with spots:', tags)
    data = {}
    cache = os.path.join(planes, 'samples')
    os.makedirs(cache, exist_ok=True)
    for t in tags:
        t0 = time.time()
        cf = os.path.join(cache, t + '.npz')
        if os.path.exists(cf):
            z = np.load(cf); X, y = z['X'], z['y']
        else:
            X, y, names, _ = samples(t); np.savez(cf, X=X, y=y)
        data[t] = (X, y)
        print('%-26s %6d positives, %6d negatives  (%.0f s)' % (t, int(y.sum()), int((1 - y).sum()), time.time() - t0), flush=True)
    os.makedirs(os.path.join(planes, 'probs'), exist_ok=True)
    for hold in tags:  # leave one negative out: train on the others, find the marks in this one
        Xtr = np.concatenate([data[t][0] for t in tags if t != hold]); ytr = np.concatenate([data[t][1] for t in tags if t != hold])
        m = HistGradientBoostingClassifier(max_iter=150, max_depth=6, learning_rate=0.1, random_state=1).fit(Xtr, ytr)
        L, meta = load(hold)
        f, _ = feature_maps(L)
        h, w = L.shape
        prob = np.zeros(h * w, np.float32)
        flat = [a.ravel() for a in f]
        gate = np.abs(f[0].ravel()) > 0.004  # only pixels that stand out a little are judged
        ids = np.flatnonzero(gate)
        for k in range(0, len(ids), 500000):
            part = ids[k:k + 500000]
            prob[part] = m.predict_proba(np.stack([a[part] for a in flat], axis=1))[:, 1]
        prob = prob.reshape(h, w)
        np.save(os.path.join(planes, 'probs', hold + '.npy'), (prob * 255).astype(np.uint8))
        pickle.dump(m, open(os.path.join(planes, 'probs', hold + '.model.pkl'), 'wb'))
        spots = meta['spots']
        res = []
        for thr in (0.5, 0.8):
            mask = prob >= thr
            lab, n = ndi.label(mask)
            sizes = ndi.sum(mask, lab, range(1, n + 1))
            keep = [i + 1 for i, sz in enumerate(sizes) if 3 <= sz <= 3000]
            near = disc_mask((h, w), [dict(s, r=max(s['r'], 3) + 15) for s in spots])
            hits = sum(1 for s in spots if mask[max(int(s['y'] - max(s['r'], 3)), 0):int(s['y'] + max(s['r'], 3)) + 1, max(int(s['x'] - max(s['r'], 3)), 0):int(s['x'] + max(s['r'], 3)) + 1].any())
            fa = sum(1 for i in keep if not near[lab == i].any()) if keep else 0
            res.append('thr %.1f: recall %3d/%d  components far from any spot %4d' % (thr, hits, len(spots), fa))
        print('%-26s ' % hold + ' | '.join(res), flush=True)
