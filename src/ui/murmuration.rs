//! Karga sürüsü: boş ekranın arkasında uçan, imlece uzak duran bir sürü (boids).
//! Derinlik katmanı ile yakın kuşlar büyük ve parlak, uzaktakiler küçük ve soluk.

use egui::{Painter, Pos2, Rect, Shape, Stroke, Vec2, pos2, vec2};

use crate::theme;

struct Bird {
    p: Vec2,
    v: Vec2,
    z: f32,
    phase: f32,
}

pub struct Murmuration {
    birds: Vec<Bird>,
    seeded: bool,
    rng: u64,
    pub energy: f32,
}

impl Default for Murmuration {
    fn default() -> Self {
        Self { birds: Vec::new(), seeded: false, rng: 0x9E37_79B9_7F4A_7C15, energy: 1.0 }
    }
}

impl Murmuration {
    fn rand(&mut self) -> f32 {
        // xorshift64*
        self.rng ^= self.rng >> 12;
        self.rng ^= self.rng << 25;
        self.rng ^= self.rng >> 27;
        ((self.rng.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 40) as f32) / (1u64 << 24) as f32
    }

    fn seed(&mut self, n: usize) {
        self.birds.clear();
        for _ in 0..n {
            let a = self.rand() * std::f32::consts::TAU;
            let r = 0.12 + self.rand() * 0.18;
            let p = vec2(0.5 + a.cos() * r * 1.6, 0.42 + a.sin() * r);
            let v = vec2(-a.sin(), a.cos()) * (0.05 + self.rand() * 0.03);
            let z = self.rand();
            let phase = self.rand() * std::f32::consts::TAU;
            self.birds.push(Bird { p, v, z, phase });
        }
        self.seeded = true;
    }

    /// Simülasyonu ilerletir ve çizer. Koordinatlar 0..1 normalize; `rect` en-boy oranı korunur.
    pub fn step_and_paint(&mut self, painter: &Painter, rect: Rect, dt: f32, time: f64, pointer: Option<Pos2>, alpha: f32) {
        if !self.seeded {
            self.seed(150);
        }
        let dt = dt.clamp(0.0, 1.0 / 20.0);
        let aspect = (rect.width() / rect.height().max(1.0)).max(0.3);
        let ptr = pointer.filter(|p| rect.contains(*p)).map(|p| vec2((p.x - rect.min.x) / rect.width(), (p.y - rect.min.y) / rect.height()));
        // Sürünün çekim merkezi yavaşça gezinir: sekiz çizen bir yol
        let t = time as f32 * 0.07;
        let attractor = vec2(0.5 + t.sin() * 0.3, 0.2 + (t * 2.0).sin() * 0.07);

        let n = self.birds.len();
        let mut acc = vec![Vec2::ZERO; n];
        for i in 0..n {
            let (mut sep, mut ali, mut coh) = (Vec2::ZERO, Vec2::ZERO, Vec2::ZERO);
            let mut count = 0.0;
            let pi = self.birds[i].p;
            for j in 0..n {
                if i == j {
                    continue;
                }
                let mut d = self.birds[j].p - pi;
                d.x *= aspect;
                let dist2 = d.length_sq();
                if dist2 < 0.02 {
                    count += 1.0;
                    ali += self.birds[j].v;
                    coh += self.birds[j].p;
                    if dist2 < 0.004 {
                        // Ters kare itme: üst üste binen kuşlar ayrılır
                        sep -= d / (dist2 + 2e-5);
                    }
                }
            }
            let bi = &self.birds[i];
            let mut a = Vec2::ZERO;
            if count > 0.0 {
                a += (ali / count - bi.v) * 1.2;
                a += (coh / count - bi.p) * 0.35;
                a += sep * 0.0006;
            }
            // Çekim: uzaktakini daha güçlü topla, sürü bulut gibi dursun
            let to = attractor - bi.p;
            a += to * (0.12 + to.length() * 0.4);
            // Kenarlardan dön
            let m = 0.06;
            if bi.p.x < m {
                a.x += (m - bi.p.x) * 4.0;
            }
            if bi.p.x > 1.0 - m {
                a.x -= (bi.p.x - (1.0 - m)) * 4.0;
            }
            if bi.p.y < m {
                a.y += (m - bi.p.y) * 4.0;
            }
            if bi.p.y > 1.0 - m {
                a.y -= (bi.p.y - (1.0 - m)) * 4.0;
            }
            // İmleçten kaç
            if let Some(pp) = ptr {
                let mut d = bi.p - pp;
                d.x *= aspect;
                let l2 = d.length_sq();
                if l2 < 0.02 {
                    a += d.normalized() * (0.02 - l2) * 22.0;
                }
            }
            acc[i] = a;
        }
        for (b, a) in self.birds.iter_mut().zip(acc) {
            b.v += a * dt * self.energy;
            let speed = b.v.length();
            let (lo, hi) = (0.045, 0.12);
            if speed > hi {
                b.v *= hi / speed;
            } else if speed < lo && speed > 0.0 {
                b.v *= lo / speed;
            }
            b.p += b.v * dt;
            b.phase += dt * (7.0 + speed * 40.0);
        }

        // Uzaktan yakına çiz
        let mut order: Vec<usize> = (0..n).collect();
        order.sort_by(|a, b| self.birds[*a].z.partial_cmp(&self.birds[*b].z).unwrap_or(std::cmp::Ordering::Equal));
        for i in order {
            let b = &self.birds[i];
            let pos = pos2(rect.min.x + b.p.x * rect.width(), rect.min.y + b.p.y * rect.height());
            let size = 2.4 + b.z * 4.2;
            let a = (0.16 + b.z * 0.46) * alpha;
            let dir = b.v.normalized();
            let side = vec2(-dir.y, dir.x);
            let flap = b.phase.sin();
            let wing_up = 0.25 + flap * 0.55;
            let back = -dir * size * 0.35;
            let lw = pos + back + side * size - dir * size * 0.15 + vec2(0.0, -wing_up * size * 0.8);
            let rw = pos + back - side * size - dir * size * 0.15 + vec2(0.0, -wing_up * size * 0.8);
            let color = theme::bone_a((a * 255.0) as u8);
            let w = 0.9 + b.z * 0.8;
            painter.add(Shape::line(vec![lw, pos, rw], Stroke::new(w, color)));
            painter.circle_filled(pos, w * 0.6, color);
        }
    }
}
