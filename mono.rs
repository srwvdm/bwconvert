//! Black-and-white film seen through a colour camera: the three channels of the scan show the same silver image, so they are made
//! to agree before anything else is done with them.
//!
//! Silver is grey. Once the film base (the clear film, which is tinted a little and lit by a light that is not white for the camera) is taken
//! away per channel, the density of the red and the blue channel is a fixed multiple of the density of the green one:
//! `D_c = a_c * D_green`. On the scans this was made for, `a_red` was 0.991 and `a_blue` 1.014, constant from density 0.2 to 1.1 within 0.3 %.
//! The multiples come from the picture itself ([`fit`]: a line through the origin over blocks of 6 x 6 pixels, so the grain is averaged away).
//!
//! [`apply`] then writes one transmittance, the same for the three channels, as a weighted mean of the three channels' own estimates of it:
//! `t = sum(w_c * (p_c / base_c)^(1 / a_c))`, `p'_c = base_c * t`. The film base itself does not move (`t = 1` there), so everything that looks
//! at the film base afterwards keeps working. Two things follow:
//!
//! - **neutral by construction**: in colour the picture has no colour left (red = green = blue everywhere, in every tone), however the light
//!   or the camera's channels are balanced; no colour temperature has to be set;
//! - **less noise**: the weights `w_c` follow the noise of the channels. The sensor's noise in a channel is that of its photons, so its
//!   information is its number of photosites (green has two to the red's and the blue's one) times its light, and `w_c` is that, taken
//!   from the film base: `w ~ (1, 2, 1) * base`. On the scan this was measured on (relative noise of red 2.32 %, green 0.94 %, blue 1.42 %
//!   with uncorrelated noise), that is 0.74 % where Rec. 709 luminance, which counts the unbalanced raw channels, gave 0.83 %.
//!   Grain is silver and the same in every channel, so it does not change.
//!
//! None of this holds for colour film, which has three images of its own: [`crate::Settings::mono`] switches it off.

/// The size of the blocks the multiples are fitted on.
const BLOCK: usize = 6;
/// Densities (of green, from the film base) the fit uses: under 0.15 the density is mostly noise, over 1.3 the red and the blue
/// channel (a fraction of the green one's light) come near the black level of the sensor.
const FIT_FROM: f32 = 0.15;
const FIT_TO: f32 = 1.3;
/// Fewest blocks, and least rms density of the blocks, a fit may rest on; with less the multiples stay 1.
const FIT_MIN_BLOCKS: usize = 3000;
const FIT_MIN_RMS: f32 = 0.30;
/// The multiples stay within this; outside it something other than silver is in the picture.
const FIT_LIMITS: (f32, f32) = (0.8, 1.25);

/// The density of a transmittance `x` against the film base, `None` when it is not a usable number.
fn density(x: f32) -> Option<f32> { (x.is_finite() && x > 1e-6).then(|| -x.log10()) }

/// The multiples `[a_red, 1, a_blue]` of the green density that the red and the blue density are, from the picture (`buf`, `cw` x `ch`)
/// and the film base. `None` when the picture does not hold enough range to tell (a blank or very flat negative): then 1 is used.
pub fn fit(buf: &[[f32; 3]], cw: usize, ch: usize, base: [f32; 3]) -> Option<[f32; 3]> {
    if !base.iter().all(|b| b.is_finite() && *b > 0.0) || cw < BLOCK || ch < BLOCK { return None; }
    let (mut sgg, mut sgr, mut sgb, mut n) = (0f64, 0f64, 0f64, 0usize);
    for by in 0..ch / BLOCK {
        for bx in 0..cw / BLOCK {
            let mut sum = [0f32; 3];
            for yy in 0..BLOCK { for xx in 0..BLOCK { let p = buf[(by * BLOCK + yy) * cw + bx * BLOCK + xx]; for k in 0..3 { sum[k] += p[k]; } } }
            let m: Vec<f32> = (0..3).map(|k| sum[k] / (BLOCK * BLOCK) as f32 / base[k]).collect();
            let (Some(dr), Some(dg), Some(db)) = (density(m[0]), density(m[1]), density(m[2])) else { continue };
            if !(FIT_FROM..FIT_TO).contains(&dg) { continue; }
            sgg += (dg * dg) as f64; sgr += (dg * dr) as f64; sgb += (dg * db) as f64; n += 1;
        }
    }
    if n < FIT_MIN_BLOCKS || (sgg / n as f64).sqrt() < FIT_MIN_RMS as f64 { return None; }
    let ok = |a: f64| (FIT_LIMITS.0 as f64..=FIT_LIMITS.1 as f64).contains(&a);
    let (ar, ab) = (sgr / sgg, sgb / sgg);
    (ok(ar) && ok(ab)).then_some([ar as f32, 1.0, ab as f32])
}

/// The weights of the three channels in the mean (they add up to 1): the number of photosites of the channel (red 1, green 2, blue 1)
/// times its light at the film base.
pub fn weights(base: [f32; 3]) -> [f32; 3] {
    let w = [base[0], 2.0 * base[1], base[2]];
    let total: f32 = w.iter().sum();
    w.map(|v| v / total)
}

/// Writes the equalised scan into `buf`: every pixel gets the same transmittance in the three channels, as said at the top. `a` are the
/// multiples of [`fit`], `base` the film base. Does nothing for a film base that is not a usable number.
pub fn apply(buf: &mut [[f32; 3]], base: [f32; 3], a: [f32; 3]) {
    if !base.iter().all(|b| b.is_finite() && *b > 0.0) { return; }
    let w = weights(base);
    let inv = a.map(|v| if v.is_finite() && v > 0.0 { 1.0 / v } else { 1.0 });
    let straight = inv.map(|v| (v - 1.0).abs() < 1e-4);
    let threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4);
    let chunk = buf.len().div_ceil(threads).max(1);
    std::thread::scope(|sc| {
        for part in buf.chunks_mut(chunk) {
            sc.spawn(move || for px in part.iter_mut() {
                let mut t = 0f32;
                for k in 0..3 {
                    let x = (px[k] / base[k]).max(0.0);
                    t += w[k] * if straight[k] { x } else { x.powf(inv[k]) };
                }
                *px = [base[0] * t, base[1] * t, base[2] * t];
            });
        }
    });
}

/// [`fit`] and [`apply`] in one: equalises the picture on `base` and says the multiples it used (`[1, 1, 1]` when the picture was too
/// flat to fit them). `None` when the film base is not a usable number (nothing is done).
pub fn equalise(buf: &mut [[f32; 3]], cw: usize, ch: usize, base: [f32; 3]) -> Option<[f32; 3]> {
    if !base.iter().all(|b| b.is_finite() && *b > 0.0) { return None; }
    let a = fit(buf, cw, ch, base).unwrap_or([1.0; 3]);
    apply(buf, base, a);
    Some(a)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A picture of silver on a tinted film base: density `d` in green, `a` times it in red and blue, with noise in each channel.
    fn picture(base: [f32; 3], a: [f32; 3], w: usize, h: usize) -> Vec<[f32; 3]> {
        let mut seed = 12345u32;
        let mut noise = move || { seed = seed.wrapping_mul(1664525).wrapping_add(1013904223); ((seed >> 8) as f32 / (1u32 << 24) as f32 - 0.5) * 0.02 };
        (0..w * h).map(|i| {
            let d = 1.2 * ((i % w) as f32 / w as f32);
            [0, 1, 2].map(|k| base[k] * 10f32.powf(-d * a[k]) * (1.0 + noise()))
        }).collect()
    }

    #[test]
    fn the_multiples_of_the_green_density_are_found() {
        let (base, a) = ([0.14, 0.49, 0.42], [0.991, 1.0, 1.014]);
        let buf = picture(base, a, 600, 400);
        let got = fit(&buf, 600, 400, base).expect("a fit");
        assert!((got[0] - a[0]).abs() < 0.004 && (got[2] - a[2]).abs() < 0.004 && got[1] == 1.0, "{got:?}");
    }

    #[test]
    fn a_picture_without_range_gives_no_fit_and_a_wild_one_neither() {
        let base = [0.14, 0.49, 0.42];
        let flat = vec![[0.14 * 0.9, 0.49 * 0.9, 0.42 * 0.9]; 600 * 400];
        assert!(fit(&flat, 600, 400, base).is_none());
        // red twice as dense as green is not silver
        assert!(fit(&picture(base, [2.0, 1.0, 1.0], 600, 400), 600, 400, base).is_none());
        assert!(fit(&flat, 600, 400, [0.0, 1.0, 1.0]).is_none());
    }

    #[test]
    fn after_equalising_the_channels_are_the_same_and_the_film_base_stays() {
        let (base, a) = ([0.14, 0.49, 0.42], [0.99, 1.0, 1.02]);
        let mut buf = picture(base, a, 600, 400);
        buf[0] = base;
        let used = equalise(&mut buf, 600, 400, base).expect("done");
        assert!((used[0] - a[0]).abs() < 0.005);
        for px in &buf {
            let t: Vec<f32> = (0..3).map(|k| px[k] / base[k]).collect();
            assert!((t[0] - t[1]).abs() < 1e-5 && (t[2] - t[1]).abs() < 1e-5, "{t:?}");
        }
        // the film base is where it was (transmittance 1 in the first pixel)
        assert!((buf[0][1] / base[1] - 1.0).abs() < 1e-4);
    }

    #[test]
    fn the_mean_is_quieter_than_the_green_channel_alone() {
        // the noise of a channel: relative size 1 / sqrt(photosites * light); the weights are that information, normalised
        let base = [0.05, 0.18, 0.14];
        let w = weights(base);
        assert!((w.iter().sum::<f32>() - 1.0).abs() < 1e-6 && w[1] > w[0] && w[1] > w[2]);
        let sigma = [0, 1, 2].map(|k| 1.0 / ([1.0, 2.0, 1.0][k] * base[k]).sqrt());
        let mixed = (0..3).map(|k| (w[k] * sigma[k]).powi(2)).sum::<f32>().sqrt();
        assert!(mixed < sigma[1], "{mixed} {}", sigma[1]);
    }

    #[test]
    fn an_unusable_film_base_changes_nothing() {
        let mut buf = vec![[0.1, 0.2, 0.3]; 10];
        assert!(equalise(&mut buf, 5, 2, [f32::NAN, 1.0, 1.0]).is_none());
        apply(&mut buf, [0.0, 1.0, 1.0], [1.0; 3]);
        assert_eq!(buf[0], [0.1, 0.2, 0.3]);
    }
}
