#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod agent;
mod app;
mod config;
mod model;
mod theme;
mod ui;

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Open Crow")
            .with_app_id("open-crow")
            .with_decorations(false)
            .with_transparent(false)
            .with_inner_size([1360.0, 860.0])
            .with_min_inner_size([760.0, 520.0])
            .with_icon(std::sync::Arc::new(app_icon(256))),
        centered: true,
        ..Default::default()
    };
    eframe::run_native("Open Crow", options, Box::new(|cc| Ok(Box::new(app::App::new(cc)))))
}

/// Pencere simgesi: koyu yuvarlak kare üzerinde kemik rengi karga. Çizim `theme::crow_mark`
/// ile aynı geometriden, 4x4 örneklemeyle yumuşatılarak üretilir.
fn app_icon(n: u32) -> egui::IconData {
    type P = (f32, f32);
    let head: Vec<P> = vec![(14.6, 4.6), (18.4, 6.1), (23.2, 8.0), (18.6, 9.3), (16.0, 11.2), (12.6, 9.0), (12.8, 6.0)];
    let body: Vec<P> = vec![(12.6, 9.0), (16.0, 11.2), (15.2, 15.8), (11.6, 19.2), (7.0, 19.6), (8.6, 13.2)];
    let tail: Vec<P> = vec![(7.0, 19.6), (11.6, 19.2), (5.4, 23.0), (1.4, 23.2)];
    let wing: Vec<P> = vec![(12.4, 10.4), (4.0, 8.0), (9.0, 15.2)];
    let inside = |poly: &[P], x: f32, y: f32| {
        let mut c = false;
        let mut j = poly.len() - 1;
        for i in 0..poly.len() {
            let (xi, yi) = poly[i];
            let (xj, yj) = poly[j];
            if ((yi > y) != (yj > y)) && (x < (xj - xi) * (y - yi) / (yj - yi) + xi) {
                c = !c;
            }
            j = i;
        }
        c
    };
    let bg = [0x17u8, 0x15, 0x13];
    let bone = [0xEEu8, 0xE7, 0xD8];
    let wing_c = [0xB0u8, 0xAA, 0x9E];
    let mut rgba = vec![0u8; (n * n * 4) as usize];
    let ss = 4;
    for py in 0..n {
        for px in 0..n {
            let mut acc = [0f32; 4];
            for sy in 0..ss {
                for sx in 0..ss {
                    let fx = (px as f32 + (sx as f32 + 0.5) / ss as f32) / n as f32;
                    let fy = (py as f32 + (sy as f32 + 0.5) / ss as f32) / n as f32;
                    // yuvarlak kare maske
                    let r = 0.22;
                    let dx = (fx - 0.5).abs() - (0.5 - r);
                    let dy = (fy - 0.5).abs() - (0.5 - r);
                    let outside = dx.max(0.0).hypot(dy.max(0.0)) > r;
                    if outside {
                        continue;
                    }
                    // karga koordinatı: 24 birimlik kutu, kenarda pay
                    let cx = (fx - 0.5) * 30.0 + 12.4;
                    let cy = (fy - 0.5) * 30.0 + 13.6;
                    let col = if inside(&wing, cx, cy) {
                        wing_c
                    } else if inside(&head, cx, cy) || inside(&body, cx, cy) || inside(&tail, cx, cy) {
                        bone
                    } else {
                        bg
                    };
                    acc[0] += col[0] as f32;
                    acc[1] += col[1] as f32;
                    acc[2] += col[2] as f32;
                    acc[3] += 255.0;
                }
            }
            let k = (ss * ss) as f32;
            let i = ((py * n + px) * 4) as usize;
            let a = acc[3] / k;
            if a > 0.0 {
                let cov = acc[3] / 255.0;
                rgba[i] = (acc[0] / cov) as u8;
                rgba[i + 1] = (acc[1] / cov) as u8;
                rgba[i + 2] = (acc[2] / cov) as u8;
                rgba[i + 3] = a as u8;
            }
        }
    }
    egui::IconData { rgba, width: n, height: n }
}
