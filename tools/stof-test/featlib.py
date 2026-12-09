# Features of one candidate from the 160 x 160 patch around it (shared by train.py and stage2.py).
import sys, os
sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), 'libs'))
import numpy as np
from scipy import ndimage as ndi
P = 160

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
