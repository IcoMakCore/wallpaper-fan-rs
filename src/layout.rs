// Port of the ring, deck and fan from dhrruvsharma/shell Wallpaper.qml.
use std::f32::consts::TAU;
pub const DECK_H: f32 = 299.83334;
pub fn unit(x: f32) -> f32 {
    x.clamp(0., 1.)
}
pub fn out(x: f32) -> f32 {
    1. - (1. - unit(x)).powi(3)
}
pub fn smooth(t: f32) -> f32 {
    if t < 0.5 {
        4. * unit(t).powi(3)
    } else {
        1. - 4. * unit(1. - t).powi(3)
    }
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Design {
    Carousel,
    Deck,
    Fan,
}
impl Design {
    pub fn next(self) -> Self {
        match self {
            Self::Carousel => Self::Deck,
            Self::Deck => Self::Fan,
            Self::Fan => Self::Carousel,
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Self::Carousel => "carousel",
            Self::Deck => "deck",
            Self::Fan => "fan",
        }
    }
}
#[derive(Clone, Copy, Debug)]
pub struct Card {
    pub i: usize,
    pub rect: [f32; 4],
    pub rot: f32,
    pub tilt: f32,
    pub fan: [f32; 4],
    pub depth: f32,
    pub dim: f32,
    pub opacity: f32,
    pub front: f32,
    pub zoom: f32,
}
impl Card {
    pub fn hit(&self, mx: f32, my: f32) -> bool {
        let [x, y, w, h] = self.rect;
        let (dx, dy) = (mx - x, my - y);
        if self.fan[3] > 0. {
            let [hx, hy, ang, span] = self.fan;
            let a = (my - hy * h).atan2(hx * w - mx) - ang;
            return a.sin().atan2(a.cos()).abs() < span;
        }
        let (s, c) = self.rot.sin_cos();
        // Invert the projected plane before undoing the in-plane rotation.
        let z = self.tilt.cos() - dx * self.tilt.sin() / 1024.;
        if z <= 0. {
            return false;
        }
        let (u, v) = (dx / z, dy * self.tilt.cos() / z);
        (u * c + v * s).abs() < w / 2. && (v * c - u * s).abs() < h / 2.
    }
}
pub struct Scene {
    pub w: f32,
    pub h: f32,
    pub pos: f32,
    pub deal: f32,
    pub peek: f32,
    pub choice: f32,
    pub design: Design,
    pub hub: [f32; 2],
    pub hover: Option<usize>,
    pub hover_amount: f32,
    pub current: usize,
}
impl Scene {
    pub fn cards(&self, n: usize) -> Vec<Card> {
        let Self {
            w,
            h,
            pos,
            deal,
            peek,
            choice,
            design,
            hub: [hx, hy],
            hover,
            hover_amount,
            current,
        } = *self;
        let u = ui_scale(w, h);
        let side = if design == Design::Fan { 9. } else { 7. };
        let mut cards = Vec::with_capacity(21);
        for i in (pos as usize).saturating_sub(10)..n.min(pos as usize + 11) {
            let d = i as f32 - pos;
            let a = d.abs();
            if a >= side + 1. {
                continue;
            }
            let near = unit(1. - a);
            let dealt = out(deal * (1. + 0.09 * side) - 0.09 * a);
            let lit = if hover == Some(i) && near < 0.5 {
                hover_amount
            } else {
                0.
            };
            let z = if i == current { choice } else { 0. };
            let mut c = Card {
                i,
                rect: [0.; 4],
                rot: 0.,
                tilt: 0.,
                fan: [0.; 4],
                depth: a,
                dim: 0.,
                front: near,
                opacity: unit(side + 1. - a)
                    * if i == current {
                        1.
                    } else {
                        1. - choice * choice
                    },
                zoom: z,
            };
            match design {
                Design::Carousel => {
                    let phi = d * TAU / 15. * (0.3 + 0.7 * dealt);
                    let r = 1020. * u;
                    let depth = r * (1. - phi.cos());
                    let p = 2.5 * r / (2.5 * r + depth);
                    let cw = 520. * u;
                    let ch = cw * h / w;
                    let scale = p * (1. + 0.04 * near);
                    let y = h * 0.47
                        + 0.34 * depth * p
                        + (1. - dealt) * (ch + 220. * u)
                        + peek * h * 0.75
                        - 16. * u * lit;
                    let width = cw * scale * (1. - z) + w * z;
                    c.rect = [
                        w / 2. + r * phi.sin() * p * (1. - z),
                        y + (h / 2. - y) * z,
                        width,
                        width * h / w,
                    ];
                    c.rot = (2. * phi).sin() * 14f32.to_radians() * (1. - z);
                    c.tilt = -phi.sin() * 50f32.to_radians() * (1. - z);
                    c.dim = (depth / (2. * r) * 0.8 + 0.06 * a.min(1.)).min(0.7) * (1. - 0.6 * lit);
                    c.opacity *= unit(dealt * 2.);
                    c.depth = depth;
                }
                Design::Deck => {
                    let theta = d.signum() * (a.min(1.) * 204. + (a - 1.).max(0.) * 132.) / 1846.;
                    let r = (1846. + 66. * near + 20. * lit) * u;
                    let scale = 1. + 0.22 * near;
                    let y = h + 1650. * u - r * theta.cos()
                        + ((1. - dealt) * (DECK_H * 1.35 + 140.) + peek * (DECK_H * 1.25 + 120.))
                            * u;
                    c.rect = [
                        w / 2. + r * theta.sin() * (1. - z),
                        y * (1. - z) + h * z / 2.,
                        212. * u * scale * (1. - z) + w * z,
                        DECK_H * u * scale * (1. - z) + h * z,
                    ];
                    c.rot = (theta + (1. - dealt) * d.signum() * 0.1) * (1. - z);
                    c.dim = ((a - 0.6) * 0.065).clamp(0., 0.3) * (1. - lit);
                }
                Design::Fan => {
                    let aim = ((0.5 - hy) * h).atan2((hx - 0.5) * w);
                    let max = 88f32.to_radians();
                    let dx = -aim.cos();
                    let dy = aim.sin();
                    let ray = |x: f32, v: f32| {
                        if v.abs() < 0.00001 {
                            1e9
                        } else if v < 0. {
                            -x / v
                        } else {
                            (1. - x) / v
                        }
                    };
                    let length = (ray(hx, dx) * w).min(ray(hy, dy) * h);
                    let focus = (0.55 * w.min(h) / length).atan().min(max * 0.6);
                    let f = focus + (max - focus) * choice;
                    let angle = |v: f32| {
                        let a = v.abs();
                        v.signum()
                            * deal
                            * (1. - peek)
                            * if a <= 0.5 {
                                2. * f * a
                            } else {
                                (f + (max - f) * (1. - 0.68f32.powf(a - 0.5))
                                    / (1. - 0.68f32.powf(side)))
                                .min(max)
                            }
                    };
                    let (l, r) = (angle(d - 0.5), angle(d + 0.5));
                    c.rect = [w / 2., h / 2., w, h];
                    c.fan = [hx, hy, aim + (l + r) / 2., (r - l) / 2.];
                    c.opacity *= unit(deal * 3.) * (1. - peek);
                    c.dim = (0.16 + 0.05 * a).min(0.5) * (1. - near) * (1. - 0.7 * lit);
                }
            }
            if z > 0. {
                c.depth = -1.
            }
            cards.push(c);
        }
        cards.sort_by(|a, b| b.depth.total_cmp(&a.depth));
        cards
    }
}
pub fn track(x: f32, y: f32, w: f32, h: f32, u: f32) -> [f32; 2] {
    let l = (66. * u).min(w / 2.);
    let r = w - l;
    let t = (210. * u).min(h / 2.);
    let b = (h - 66. * u).max(t);
    let x = x.clamp(l, r);
    let y = y.clamp(t, b);
    let m = (x - l).min(r - x).min(y - t).min(b - y);
    if m == r - x {
        [r / w, y / h]
    } else if m == x - l {
        [l / w, y / h]
    } else if m == b - y {
        [x / w, b / h]
    } else {
        [x / w, t / h]
    }
}

// Keep text legible on smaller panels without clipping the toolbar or settings.
pub fn ui_scale(w: f32, h: f32) -> f32 {
    (w / 1920.)
        .min(h / 1200.)
        .max(0.85)
        .min(w / 1320.)
        .min(h / 780.)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn original_geometry() {
        let mut s = Scene {
            w: 2560.,
            h: 1440.,
            pos: 25.,
            current: 25,
            deal: 1.,
            peek: 0.,
            choice: 0.,
            design: Design::Carousel,
            hover: None,
            hover_amount: 0.,
            hub: [0.97, 0.42],
        };
        let c = s.cards(287);
        assert_eq!(c.len(), 15);
        let front = c.last().unwrap();
        assert_eq!(front.i, 25);
        assert!(front.hit(1280., 677.));
        assert!((front.rect[2] - 648.96).abs() < 0.01);
        // QML mapToItem at 2560×1440, second card to the right.
        let side = c.iter().find(|c| c.i == 27).unwrap();
        let [cx, cy, w, h] = side.rect;
        let (sin, cos) = side.rot.sin_cos();
        for (sx, sy, ex, ey) in [
            (-1., -1., 1921.80, 607.572),
            (1., -1., 2379.38, 695.83),
            (-1., 1., 1877.43, 869.717),
            (1., 1., 2295.53, 1049.18),
        ] {
            let x = (sx * w * cos - sy * h * sin) / 2.;
            let y = (sx * w * sin + sy * h * cos) / 2.;
            let z = 1. + x * side.tilt.sin() / 1024.;
            assert!((cx + x * side.tilt.cos() / z - ex).abs() < 0.02);
            assert!((cy + y / z - ey).abs() < 0.02);
            assert!(side.hit(cx + (ex - cx) * 0.999, cy + (ey - cy) * 0.999));
            assert!(!side.hit(cx + (ex - cx) * 1.001, cy + (ey - cy) * 1.001));
        }
        s.choice = 1.;
        assert_eq!(
            s.cards(287).last().unwrap().rect,
            [1280., 720., 2560., 1440.]
        );
        s.design = Design::Fan;
        s.choice = 0.;
        assert!(s.cards(287).last().unwrap().hit(1280., 720.));
    }
}
