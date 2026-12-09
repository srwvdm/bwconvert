# How good is the pixel model where it matters: on quiet film (not in busy picture detail)? For each negative with a saved probability map:
# how rough the surroundings of every hand-picked spot and of every proposed component are, and recall / false alarms
# when only quiet surroundings count. Usage: quiet.py <planes> <thr> <rough_limit> [tag...]
import sys, json, os, glob
sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), 'libs'))
import numpy as np
from scipy import ndimage as ndi

planes, thr, qlim = sys.argv[1], float(sys.argv[2]), float(sys.argv[3])
tags = sys.argv[4:] or [os.path.basename(p)[:-4] for p in sorted(glob.glob(os.path.join(planes, 'probs', '*.npy')))]
tot = dict(spots=0, quiet_spots=0, hit_quiet=0, comps_quiet=0, comps=0)
rows = []
for tag in tags:
    meta = json.load(open(os.path.join(planes, tag + '.json')))
    h, w = meta['h'], meta['w']
    L = np.fromfile(os.path.join(planes, tag + '.u16'), dtype='<u2').reshape(h, w).astype(np.float32) / 65535.0
    rough = ndi.gaussian_filter(np.abs(L - ndi.gaussian_filter(L, 2.0)), 8.0)
    prob = np.load(os.path.join(planes, 'probs', tag + '.npy')).astype(np.float32) / 255.0
    mask = prob >= thr
    lab, n = ndi.label(mask)
    spots = meta['spots']
    q = lambda x, y: float(rough[min(max(int(y), 0), h - 1), min(max(int(x), 0), w - 1)])
    sq = [(s, q(s['x'], s['y'])) for s in spots]
    quiet_spots = [s for s, r in sq if r < qlim]
    def hit(s):
        r = int(max(s['r'], 3)); x, y = int(s['x']), int(s['y'])
        return mask[max(y - r, 0):y + r + 1, max(x - r, 0):x + r + 1].any()
    hq = sum(1 for s in quiet_spots if hit(s))
    idx = np.arange(1, n + 1)
    sizes = ndi.sum(mask, lab, idx); cms = ndi.center_of_mass(mask, lab, idx)
    cq = cf = 0
    for sz, (cy, cx) in zip(sizes, cms):
        if not (3 <= sz <= 3000): continue
        if any(np.hypot(cx - s['x'], cy - s['y']) <= max(s['r'], 3) + 20 for s in spots): continue
        cf += 1
        if q(cx, cy) < qlim: cq += 1
    mp = h * w / 1e6
    print('%-24s hand %3d (%3d on quiet film), found there %3d (%3.0f %%); other components %5d, on quiet film %4d  (%.1f per Mpx)' % (tag, len(spots), len(quiet_spots), hq, 100 * hq / max(len(quiet_spots), 1), cf, cq, cq / mp))
    tot['spots'] += len(spots); tot['quiet_spots'] += len(quiet_spots); tot['hit_quiet'] += hq; tot['comps_quiet'] += cq; tot['comps'] += cf
print('total: %d hand spots, %d on quiet film, %d found (%.0f %%); %d other components, %d on quiet film' % (tot['spots'], tot['quiet_spots'], tot['hit_quiet'], 100 * tot['hit_quiet'] / max(tot['quiet_spots'], 1), tot['comps'], tot['comps_quiet']))
