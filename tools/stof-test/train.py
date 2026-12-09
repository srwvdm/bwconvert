# Learn which candidate spots are dust (or hair/fibre) and which are picture detail, from the labels in labels/labels.txt (made by looking at
# the contact sheets) and the spots picked by hand (always dust). Usage: train.py <dustdata> <sheets> [export.json]
import sys, json, glob, os, collections
sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), 'libs'))
import numpy as np
from scipy import ndimage as ndi
from sklearn.linear_model import LogisticRegression
from sklearn.ensemble import GradientBoostingClassifier
from sklearn.model_selection import GroupKFold
from sklearn.metrics import roc_auc_score, precision_recall_curve
from sklearn.preprocessing import StandardScaler
from sklearn.pipeline import make_pipeline

P = 160
src, sheets = sys.argv[1], sys.argv[2]
here = os.path.dirname(os.path.abspath(__file__))

def feats(p, meta):
    """Features of one candidate: p is the 160 x 160 patch (sqrt brightness, 0..1) with the candidate in the middle."""
    yy, xx = np.mgrid[0:P, 0:P]
    d = np.hypot(yy - P / 2 + 0.5, xx - P / 2 + 0.5)
    ring = p[(d >= 14) & (d < 24)]
    rmed, rstd = np.median(ring), ring.std()
    core = ndi.minimum_filter(p, 3)[P // 2 - 3:P // 2 + 4, P // 2 - 3:P // 2 + 4].min()
    depth = max(rmed - core, 1e-3)
    thr = rmed - 0.5 * depth
    mask = p < thr
    lab, n = ndi.label(mask)
    # the region at (or next to) the centre
    win = lab[P // 2 - 4:P // 2 + 5, P // 2 - 4:P // 2 + 5]
    ids = win[win > 0]
    if len(ids):
        k = np.bincount(ids).argmax()
        reg = lab == k
        ys, xs = np.nonzero(reg)
        area = len(ys)
        ext = max(ys.max() - ys.min(), xs.max() - xs.min()) + 1
        cov = np.cov(np.vstack([xs, ys])) if area > 2 else np.eye(2) * 0.1
        ev = np.sort(np.linalg.eigvalsh(cov))[::-1]
        elong = np.sqrt(ev[0] / max(ev[1], 1e-3))
        border = reg & ~ndi.binary_erosion(reg)
        gy, gx = np.gradient(ndi.gaussian_filter(p, 0.7))
        gm = np.hypot(gx, gy)
        sharp = gm[border].mean() / depth if border.any() else 0.0
        touches = float(ys.min() == 0 or xs.min() == 0 or ys.max() == P - 1 or xs.max() == P - 1)
    else:
        area, ext, elong, sharp, touches = 0, 0, 1.0, 0.0, 0.0
    far = d >= 24
    hp = p - ndi.gaussian_filter(p, 3.0)
    gy, gx = np.gradient(ndi.gaussian_filter(p, 0.7)); gm = np.hypot(gx, gy)
    texture = hp[far].std()
    edgefrac = (gm[far] > 0.04).mean()
    darkfrac = (p[far] < thr).mean()
    near = (d >= 10) & (d < 40)
    texnear = hp[near].std()
    f = [depth, depth / (rmed + 0.05), rmed, rstd, np.log1p(area), ext, elong, sharp, touches, texture, edgefrac, darkfrac, texnear,
         p[far].mean(), p[far].std(), depth / (rstd + 0.01), depth / (texnear + 0.01)]
    # what the finder said about the candidate (its kind, size, strength) is left out: a spot picked by hand has none of it
    return np.array(f, dtype=np.float32)

NAMES = ['depth', 'depth_rel', 'ring_med', 'ring_std', 'log_area', 'extent', 'elong', 'sharp', 'touches', 'texture', 'edgefrac', 'darkfrac', 'tex_near',
         'ctx_mean', 'ctx_std', 'depth_vs_ringstd', 'depth_vs_texnear']

# the labelled candidates: (data folder, labels file, sheet name prefix) -- the second set was made with a lower surround threshold
SETS = [(src, 'labels.txt', None), (os.path.join(os.path.dirname(src.rstrip('/')), 'dustdata45'), 'labels_ms.txt', {'a': 'xx+1', 'b': 'Blad_53', 'c': 'Blad_52'}),
        (os.path.join(os.path.dirname(src.rstrip('/')), 'dustdata_q'), 'labels_q.txt', None)]
rows = []  # (data folder, tag, i, label 1 dust / 0 picture, source, group)
def group_of(tag, remap):
    if remap and tag[:2] in ('a_', 'b_', 'c_'): return remap[tag[0]]
    return tag.split('_')[0] + ('_' + tag.split('_')[1] if tag.startswith('Blad') else '')
idx = {}
for jf in glob.glob(os.path.join(sheets, '*_index.json')):
    idx[os.path.basename(jf)[:-11]] = json.load(open(jf))
for folder, lf, remap in SETS:
    if not os.path.exists(os.path.join(here, 'labels', lf)): continue
    for line in open(os.path.join(here, 'labels', lf)):
        parts = line.split()
        if len(parts) != 2: continue
        sheet, s_ = parts
        ent = idx[sheet.rstrip('0123456789')][int(sheet.lstrip('abcdefghijklmnopqrstuvwxyz'))]
        for (tag, i), ch in zip(ent, s_):
            if ch in 'DP': rows.append((folder, tag, i, 1 if ch == 'D' else 0, 'look', group_of(tag, remap)))
# the spots picked by hand: dust (at most 25 per negative so no one negative dominates)
for jf in glob.glob(os.path.join(src, '*.json')):
    tag = os.path.basename(jf)[:-5]
    c = json.load(open(jf))
    hand = [i for i, x in enumerate(c) if x['kind'] == 2][:25]
    rows += [(src, tag, i, 1, 'hand', group_of(tag, None)) for i in hand]
print(len(rows), 'labelled:', collections.Counter((r[4], r[3]) for r in rows))
cache = {}
X, y, g, srcs = [], [], [], []
for folder, tag, i, lab, how, grp in rows:
    key = (folder, tag)
    if key not in cache:
        cache.clear()
        cache[key] = (np.fromfile(os.path.join(folder, tag + '.f32'), dtype=np.uint8).reshape(-1, P, P).astype(np.float32) / 255.0, json.load(open(os.path.join(folder, tag + '.json'))))
    pt, meta = cache[key]
    X.append(feats(pt[i], meta[i])); y.append(lab); g.append(grp); srcs.append(how)
X, y, g, srcs = np.array(X), np.array(y), np.array(g), np.array(srcs)
print('groups', collections.Counter(g))

if os.environ.get('QUIET'):
    look = srcs == 'look'
    tn, ef, tx = X[:, NAMES.index('tex_near')], X[:, NAMES.index('edgefrac')], X[:, NAMES.index('texture')]
    print('looked-at candidates: %d dust, %d picture' % (y[look].sum(), (1 - y[look]).sum()))
    for lim in (0.004, 0.006, 0.008, 0.012, 0.02, 1):
        sel = look & (tn < lim)
        print('  tex_near < %.3f: %3d candidates, %3d dust (%.0f %%);  of all dust %.0f %% lies here' % (lim, sel.sum(), y[sel].sum(), 100 * y[sel].mean() if sel.any() else 0, 100 * y[sel].sum() / max(y[look].sum(), 1)))
    print('hand spots tex_near percentiles 25/50/75/90:', np.round(np.percentile(tn[srcs == 'hand'], [25, 50, 75, 90]), 4))
    print('dust (looked-at) tex_near percentiles 25/50/75/90:', np.round(np.percentile(tn[look & (y == 1)], [25, 50, 75, 90]), 4))
    print('picture (looked-at) tex_near percentiles 10/25/50/75:', np.round(np.percentile(tn[look & (y == 0)], [10, 25, 50, 75]), 4))
    sys.exit(0)

def evaluate(make, name):
    scores = np.zeros(len(y))
    for tr, te in GroupKFold(n_splits=min(5, len(set(g)))).split(X, y, g):
        m = make(); m.fit(X[tr], y[tr]); scores[te] = m.predict_proba(X[te])[:, 1]
    look = srcs == 'look'
    print('%-12s AUC all %.3f  AUC looked-at only %.3f' % (name, roc_auc_score(y, scores), roc_auc_score(y[look], scores[look]) if len(set(y[look])) > 1 else float('nan')))
    return scores
s1 = evaluate(lambda: make_pipeline(StandardScaler(), LogisticRegression(C=0.5, max_iter=2000, class_weight='balanced')), 'logistic')
s2 = evaluate(lambda: GradientBoostingClassifier(n_estimators=120, max_depth=3, learning_rate=0.08, subsample=0.8, random_state=1), 'boosting')
look = srcs == 'look'
tn_ = X[:, NAMES.index('tex_near')]
for lim in (0.010, 0.012, 0.015):
    sel = look & (tn_ < lim)
    print('QUIET tex_near < %.3f: %d candidates, %d dust' % (lim, sel.sum(), y[sel].sum()))
    for thr_ in (0.3, 0.5, 0.7, 0.8, 0.9):
        k = sel & (s2 >= thr_)
        print('   boosting score >= %.1f: %3d proposals, %3d dust (precision %.0f %%), recall of the quiet dust %.0f %%, of all dust %.0f %%' % (thr_, k.sum(), y[k].sum(), 100 * y[k].mean() if k.any() else 0, 100 * y[k].sum() / max(y[sel].sum(), 1), 100 * y[k].sum() / max(y[look].sum(), 1)))
for name, s in (('logistic', s1), ('boosting', s2)):
    p, r, t = precision_recall_curve(y[look], s[look])
    for want in (0.7, 0.8, 0.9):
        ok = np.nonzero(p[:-1] >= want)[0]
        print('  LOOKED-AT ONLY %s: precision >= %.2f -> best recall %.2f (threshold %.2f); %d dust of %d candidates' % (name, want, r[ok].max() if len(ok) else 0, t[ok[r[ok].argmax()]] if len(ok) else float('nan'), y[look].sum(), look.sum()))
for name, s in (('logistic', s1), ('boosting', s2)):
    p, r, t = precision_recall_curve(y, s)
    for want in (0.8, 0.9, 0.95):
        ok = np.nonzero(p[:-1] >= want)[0]
        print('  %s: precision >= %.2f -> best recall %.2f (threshold %.2f)' % (name, want, r[ok].max() if len(ok) else 0, t[ok[r[ok].argmax()]] if len(ok) else float('nan')))
if len(sys.argv) > 3:
    m = GradientBoostingClassifier(n_estimators=120, max_depth=3, learning_rate=0.08, subsample=0.8, random_state=1).fit(X, y)
    init = float(m._raw_predict_init(X[:1])[0, 0])
    trees = []
    for est in m.estimators_[:, 0]:
        t = est.tree_
        trees.append({'left': t.children_left.tolist(), 'right': t.children_right.tolist(), 'feature': t.feature.tolist(),
                      'threshold': [float(v) for v in t.threshold], 'value': [float(v) for v in t.value[:, 0, 0]]})
    json.dump({'init': init, 'rate': float(m.learning_rate), 'trees': trees}, open(sys.argv[3], 'w'))
    print('exported', len(trees), 'trees to', sys.argv[3], '; names:', NAMES)
    # four patches and what the features and the model say about them, to check the Rust port against
    pick = [0, len(rows) // 3, 2 * len(rows) // 3, len(rows) - 1]
    fx = {'features': [], 'scores': []}
    blob = bytearray()
    for k in pick:
        folder, tag, i, lab, how, grp = rows[k]
        pt, meta = np.fromfile(os.path.join(folder, tag + '.f32'), dtype=np.uint8).reshape(-1, P, P), None
        blob += pt[i].tobytes()
        fx['features'].append([float(v) for v in X[k]])
        fx['scores'].append(float(m.predict_proba(X[k:k + 1])[0, 1]))
    open(os.path.splitext(sys.argv[3])[0] + '_fixture.bin', 'wb').write(bytes(blob))
    json.dump(fx, open(os.path.splitext(sys.argv[3])[0] + '_fixture.json', 'w'))
