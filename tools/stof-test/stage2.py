# Second stage: judge the components the pixel model proposes. A component is "marked" when it lies at a spot picked by hand; the rest are
# unmarked (picture detail, or dust nobody picked). A classifier on the numbers taken from the patch around each component is
# tested by leave-one-film-out: how well does it rank the marked ones above the others? Usage: stage2.py <planes> [thr]
import sys, json, os, glob, collections
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__))); sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), "libs"))
import numpy as np
from scipy import ndimage as ndi
from sklearn.ensemble import GradientBoostingClassifier
from sklearn.metrics import roc_auc_score, average_precision_score
import featlib

planes = sys.argv[1]
thr = float(sys.argv[2]) if len(sys.argv) > 2 else 0.4
P = featlib.P
rng = np.random.default_rng(5)
MAXNEG = 250

def group(tag):
    return tag.split('_')[0] + ('_' + tag.split('_')[1] if tag.startswith('Blad') else '')

def components(tag):
    meta = json.load(open(os.path.join(planes, tag + '.json')))
    h, w = meta['h'], meta['w']
    L = np.fromfile(os.path.join(planes, tag + '.u16'), dtype='<u2').reshape(h, w)
    prob = np.load(os.path.join(planes, 'probs', tag + '.npy')).astype(np.float32) / 255.0
    mask = prob >= thr
    lab, n = ndi.label(mask)
    idx = np.arange(1, n + 1)
    sizes = ndi.sum(mask, lab, idx); cms = ndi.center_of_mass(mask, lab, idx); mean = ndi.mean(prob, lab, idx); mx = ndi.maximum(prob, lab, idx)
    sl = ndi.find_objects(lab)
    spots = meta['spots']
    comps = []
    for i, (sz, (cy, cx), mp, mxp) in enumerate(zip(sizes, cms, mean, mx)):
        if not (3 <= sz <= 3000): continue
        o = sl[i]
        ext = max(o[0].stop - o[0].start, o[1].stop - o[1].start)
        marked = any(np.hypot(cx - s['x'], cy - s['y']) <= max(s['r'], 3) + 6 for s in spots)
        comps.append((cx, cy, float(sz), float(mp), float(mxp), float(ext), marked))
    pos = [c for c in comps if c[6]]
    neg = [c for c in comps if not c[6]]
    if len(neg) > MAXNEG: neg = [neg[i] for i in rng.choice(len(neg), MAXNEG, replace=False)]
    return L, pos + neg, len(comps) - len(pos), len(spots)

def patch(L, cx, cy):
    h, w = L.shape
    x, y = int(round(cx)), int(round(cy))
    ys = np.clip(np.arange(y - P // 2, y + P // 2), 0, h - 1); xs = np.clip(np.arange(x - P // 2, x + P // 2), 0, w - 1)
    return (L[np.ix_(ys, xs)].astype(np.float32) / 65535.0 * 255 + 0.5).astype(np.uint8).astype(np.float32) / 255.0

tags = [os.path.basename(p)[:-4] for p in sorted(glob.glob(os.path.join(planes, 'probs', '*.npy')))]
X, y, g, T = [], [], [], []
allneg = {}
for t in tags:
    L, comps, nneg_all, nspots = components(t)
    allneg[t] = (nneg_all, nspots)
    for cx, cy, sz, mp, mxp, ext, marked in comps:
        f = featlib.feats(patch(L, cx, cy), {'kind': 0, 'r': 0, 'strength': 0, 'len': 0})
        X.append(np.concatenate([f, [np.log1p(sz), mp, mxp, ext]])); y.append(1 if marked else 0); g.append(group(t)); T.append(t)
    print('%-24s %4d marked components, %6d unmarked (%d kept)' % (t, sum(1 for c in comps if c[6]), nneg_all, sum(1 for c in comps if not c[6])), flush=True)
X, y, g, T = np.array(X), np.array(y), np.array(g), np.array(T)
print('groups', dict(collections.Counter(g)))
for hold in sorted(set(g)):
    tr, te = g != hold, g == hold
    if y[te].sum() == 0 or y[tr].sum() == 0: continue
    m = GradientBoostingClassifier(n_estimators=150, max_depth=3, learning_rate=0.08, subsample=0.8, random_state=1).fit(X[tr], y[tr])
    s = m.predict_proba(X[te])[:, 1]
    # on the real mix: negatives were subsampled, so the precision is per kept sample (a lower bound on how many unmarked there really are)
    print('%-10s AUC %.3f  average precision %.3f  (marked share in test %.2f)' % (hold, roc_auc_score(y[te], s), average_precision_score(y[te], s), y[te].mean()))
    # the real mix: every unmarked sample stands for (all unmarked of its negative) / (the ones kept)
    wts = np.array([1.0 if yy else allneg[tt][0] / max(1, sum(1 for a, b in zip(T[te], y[te]) if a == tt and not b)) for tt, yy in zip(T[te], y[te])])
    order = np.argsort(-s)
    tp = np.cumsum(y[te][order] * wts[order]); fp = np.cumsum((1 - y[te][order]) * wts[order])
    for rec in (0.2, 0.4, 0.6):
        k = np.searchsorted(tp / max(tp[-1], 1e-9), rec)
        k = min(k, len(order) - 1)
        print('           recall %.0f %%: precision %.1f %% (score >= %.2f, %d proposals in the whole test set)' % (100 * rec, 100 * tp[k] / max(tp[k] + fp[k], 1e-9), s[order][k], int(tp[k] + fp[k])))
