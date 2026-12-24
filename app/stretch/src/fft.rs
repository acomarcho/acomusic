//! A Fourier transform for real signals, sizes 2^n. Stockham's version, so it needs no reordering.

use std::f32::consts::PI;

pub struct Fft {
    n: usize,
    /// cos and -sin of i/n turns, for the inner transform of n/2 points and the step to a real one.
    turns: Vec<(f32, f32)>,
    a: (Vec<f32>, Vec<f32>),
    b: (Vec<f32>, Vec<f32>),
}

impl Fft {
    pub fn new(n: usize) -> Fft {
        assert!(n.is_power_of_two() && n >= 8);
        let turns = (0..n).map(|i| (2.0 * PI * i as f32 / n as f32).sin_cos()).map(|(s, c)| (c, -s)).collect();
        let half = || (vec![0.0; n / 2], vec![0.0; n / 2]);
        Fft { n, turns, a: half(), b: half() }
    }

    /// The first n/2 + 1 frequencies of `x`.
    pub fn forward(&mut self, x: &[f32], re: &mut [f32], im: &mut [f32]) {
        let h = self.n / 2;
        for (i, two) in x[..self.n].as_chunks::<2>().0.iter().enumerate() { (self.a.0[i], self.a.1[i]) = (two[0], two[1]) }
        self.run();
        let (zr, zi) = &self.a;
        for k in 0..=h / 2 {
            let j = (h - k) % h;
            let (er, ei) = (0.5 * (zr[k] + zr[j]), 0.5 * (zi[k] - zi[j]));
            let (or, oi) = (0.5 * (zi[k] + zi[j]), 0.5 * (zr[j] - zr[k]));
            let (c, s) = self.turns[k];
            let (tr, ti) = (or * c - oi * s, or * s + oi * c);
            (re[k], im[k]) = (er + tr, ei + ti);
            (re[h - k], im[h - k]) = (er - tr, ti - ei);
        }
    }

    /// Back again, times n/2.
    pub fn inverse(&mut self, re: &[f32], im: &[f32], x: &mut [f32]) {
        let h = self.n / 2;
        for k in 0..h {
            let (er, ei) = (0.5 * (re[k] + re[h - k]), 0.5 * (im[k] - im[h - k]));
            let (dr, di) = (0.5 * (re[k] - re[h - k]), 0.5 * (im[k] + im[h - k]));
            let (c, s) = self.turns[k];
            let (or, oi) = (dr * c + di * s, di * c - dr * s);
            // Swapping the parts turns the transform around.
            (self.a.1[k], self.a.0[k]) = (er - oi, ei + or);
        }
        self.run();
        for (i, two) in x[..self.n].as_chunks_mut::<2>().0.iter_mut().enumerate() { *two = [self.a.1[i], self.a.0[i]] }
    }

    /// The complex transform of `a`, n/2 points, in place.
    fn run(&mut self) {
        let total = self.n / 2;
        let (mut n, mut s) = (total, 1);
        while n > 1 {
            let radix = if n % 4 == 0 { 4 } else { 2 };
            let m = n / radix;
            // One turn of this pass is this many steps in the table.
            let step = self.n / n;
            let ((xr, xi), (yr, yi)) = (&self.a, &mut self.b);
            for p in 0..m {
                let from = |k: usize| (&xr[s * (p + m * k)..][..s], &xi[s * (p + m * k)..][..s]);
                let (yr, yi) = (&mut yr[s * radix * p..][..s * radix], &mut yi[s * radix * p..][..s * radix]);
                if radix == 2 {
                    let ((ar, ai), (br, bi)) = (from(0), from(1));
                    let ((y0r, y1r), (y0i, y1i)) = (yr.split_at_mut(s), yi.split_at_mut(s));
                    for q in 0..s {
                        (y0r[q], y0i[q]) = (ar[q] + br[q], ai[q] + bi[q]);
                        (y1r[q], y1i[q]) = (ar[q] - br[q], ai[q] - bi[q]);
                    }
                    continue;
                }
                let ((ar, ai), (br, bi), (cr, ci), (dr, di)) = (from(0), from(1), from(2), from(3));
                let ((y0r, r), (y0i, i)) = (yr.split_at_mut(s), yi.split_at_mut(s));
                let ((y1r, r), (y1i, i)) = (r.split_at_mut(s), i.split_at_mut(s));
                let ((y2r, y3r), (y2i, y3i)) = (r.split_at_mut(s), i.split_at_mut(s));
                let (w1, w2, w3) = (self.turns[p * step], self.turns[2 * p * step], self.turns[3 * p * step]);
                for q in 0..s {
                    let (apcr, apci, amcr, amci) = (ar[q] + cr[q], ai[q] + ci[q], ar[q] - cr[q], ai[q] - ci[q]);
                    let (bpdr, bpdi, bmdr, bmdi) = (br[q] + dr[q], bi[q] + di[q], br[q] - dr[q], bi[q] - di[q]);
                    (y0r[q], y0i[q]) = (apcr + bpdr, apci + bpdi);
                    let (tr, ti) = (amcr + bmdi, amci - bmdr);
                    (y1r[q], y1i[q]) = (tr * w1.0 - ti * w1.1, tr * w1.1 + ti * w1.0);
                    let (tr, ti) = (apcr - bpdr, apci - bpdi);
                    (y2r[q], y2i[q]) = (tr * w2.0 - ti * w2.1, tr * w2.1 + ti * w2.0);
                    let (tr, ti) = (amcr - bmdi, amci + bmdr);
                    (y3r[q], y3i[q]) = (tr * w3.0 - ti * w3.1, tr * w3.1 + ti * w3.0);
                }
            }
            std::mem::swap(&mut self.a, &mut self.b);
            n = m;
            s *= radix;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn there_and_back() {
        for n in [8, 512, 1024, 2048, 4096] {
            let mut fft = Fft::new(n);
            let x: Vec<f32> = (0..n).map(|i| ((i * i * 7 + 3 * i) % 101) as f32 / 50.0 - 1.0).collect();
            let (mut re, mut im, mut back) = (vec![0.0; n / 2 + 1], vec![0.0; n / 2 + 1], vec![0.0; n]);
            fft.forward(&x, &mut re, &mut im);
            for k in [0, 1, 3, n / 2] {
                let (r, i) = x.iter().enumerate().fold((0.0f64, 0.0f64), |(r, i), (t, x)| {
                    let (s, c) = (2.0 * std::f64::consts::PI * ((t * k) % n) as f64 / n as f64).sin_cos();
                    (r + f64::from(*x) * c, i - f64::from(*x) * s)
                });
                assert!((f64::from(re[k]) - r).abs() < 0.01 && (f64::from(im[k]) - i).abs() < 0.01, "{n} {k}: {} {} not {r} {i}", re[k], im[k]);
            }
            fft.inverse(&re, &im, &mut back);
            assert!(x.iter().zip(&back).all(|(a, b)| (a * n as f32 / 2.0 - b).abs() < 0.01), "{n}");
        }
    }
}
