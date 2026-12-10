pub const WIDTH: usize = 192;
pub const HEIGHT: usize = 180;
pub const BACKGROUND: u32 = 0x101110;

use std::io::{self, Write};
use std::path::Path;

const INK: u32 = 0x39332b;
const SHADE: u32 = 0x6d6251;
const UMBER: u32 = 0x8d7658;
const GOLD: u32 = 0xb49a70;
const SAND: u32 = 0xc9b38c;
const CREAM: u32 = 0xe1d6bb;
const IVORY: u32 = 0xeee8d8;
const LIGHT: u32 = 0xf8f3e5;
const TRANSPARENT: u32 = 0xff000000;

struct Canvas {
    pixels: Vec<u32>,
    width: usize,
    height: usize,
}

impl Canvas {
    fn new(width: usize, height: usize, color: u32) -> Self {
        Self {
            pixels: vec![color; width * height],
            width,
            height,
        }
    }

    fn dot(&mut self, x: i32, y: i32, color: u32) {
        if x >= 0 && y >= 0 && (x as usize) < self.width && (y as usize) < self.height {
            self.pixels[y as usize * self.width + x as usize] = color;
        }
    }

    fn ellipse(&mut self, x: i32, y: i32, rx: i32, ry: i32, color: u32) {
        for dy in -ry..=ry {
            for dx in -rx..=rx {
                if dx * dx * ry * ry + dy * dy * rx * rx <= rx * rx * ry * ry {
                    self.dot(x + dx, y + dy, color);
                }
            }
        }
    }

    fn line(&mut self, from: (i32, i32), to: (i32, i32), color: u32) {
        let (mut x, mut y) = from;
        let dx = (to.0 - x).abs();
        let dy = -(to.1 - y).abs();
        let sx = if x < to.0 { 1 } else { -1 };
        let sy = if y < to.1 { 1 } else { -1 };
        let mut error = dx + dy;
        loop {
            self.dot(x, y, color);
            if (x, y) == to {
                break;
            }
            let twice = 2 * error;
            if twice >= dy {
                error += dy;
                x += sx;
            }
            if twice <= dx {
                error += dx;
                y += sy;
            }
        }
    }

    fn polygon(&mut self, points: &[(i32, i32)], color: u32) {
        let low = points.iter().map(|(_, y)| *y).min().unwrap_or(0);
        let high = points.iter().map(|(_, y)| *y).max().unwrap_or(0);
        for y in low..=high {
            let mut crossings = Vec::new();
            for (a, b) in points.iter().zip(points.iter().cycle().skip(1)) {
                if (a.1 <= y && b.1 > y) || (b.1 <= y && a.1 > y) {
                    crossings.push(a.0 + (y - a.1) * (b.0 - a.0) / (b.1 - a.1));
                }
            }
            crossings.sort_unstable();
            for pair in crossings.as_chunks::<2>().0 {
                for x in pair[0]..=pair[1] {
                    self.dot(x, y, color);
                }
            }
        }
    }

    fn rotated(&mut self, layer: &Self, x: i32, y: i32, angle: f64) {
        let (sin, cos) = angle.sin_cos();
        let cx = layer.width as f64 / 2.0;
        let cy = layer.height as f64 / 2.0;
        for dy in -5..layer.height as i32 + 5 {
            for dx in -5..layer.width as i32 + 5 {
                let u = ((dx as f64 - cx) * cos + (dy as f64 - cy) * sin + cx).round() as i32;
                let v = (-(dx as f64 - cx) * sin + (dy as f64 - cy) * cos + cy).round() as i32;
                if u < 0 || v < 0 || u >= layer.width as i32 || v >= layer.height as i32 {
                    continue;
                }
                let color = layer.pixels[v as usize * layer.width + u as usize];
                if color != TRANSPARENT {
                    self.dot(x + dx, y + dy, color);
                }
            }
        }
    }
}

fn pulse(t: f64, center: f64, width: f64) -> f64 {
    (1.0 - (t - center).abs() / width).clamp(0.0, 1.0)
}

fn head(gaze: i32, blink: f64) -> Canvas {
    let mut head = Canvas::new(96, 84, TRANSPARENT);
    head.ellipse(48, 37, 37, 34, INK);
    head.ellipse(48, 36, 36, 33, UMBER);
    head.ellipse(46, 32, 33, 29, GOLD);
    head.ellipse(45, 29, 29, 25, SAND);
    for y in (8..37).step_by(4) {
        for x in (19..78).step_by(5) {
            if ((x - 48) * (x - 48)) * 4 + (y - 36) * (y - 36) * 5 < 3500 {
                head.line(
                    (x, y),
                    (x + 1, y + 2),
                    if (x + y) % 3 == 0 { CREAM } else { UMBER },
                );
            }
        }
    }
    let disk = [
        (48, 20),
        (40, 14),
        (29, 13),
        (19, 17),
        (13, 27),
        (13, 38),
        (18, 48),
        (29, 58),
        (39, 65),
        (48, 70),
        (57, 65),
        (68, 58),
        (78, 48),
        (83, 38),
        (83, 27),
        (77, 17),
        (67, 13),
        (56, 14),
    ];
    head.polygon(&disk, SHADE);
    let inside: Vec<_> = disk
        .iter()
        .map(|(x, y)| (48 + (*x - 48) * 94 / 100, 43 + (*y - 43) * 94 / 100))
        .collect();
    head.polygon(&inside, CREAM);
    head.ellipse(32, 34, 16, 20, IVORY);
    head.ellipse(64, 34, 16, 20, IVORY);
    head.polygon(
        &[
            (20, 40),
            (32, 51),
            (48, 62),
            (64, 51),
            (76, 40),
            (66, 55),
            (48, 68),
            (30, 55),
        ],
        IVORY,
    );
    for side in [-1, 1] {
        for step in 0..7 {
            let x = 48 + side * (23 + step / 2);
            let y = 46 + step * 2;
            head.line((x, y), (x - side * 3, y + 2), CREAM);
        }
        let eye = 48 + side * 14 + gaze;
        head.ellipse(eye, 35, 8, 10, CREAM);
        let open = (7.0 * (1.0 - blink)).round() as i32;
        if open > 0 {
            head.ellipse(eye, 35, 6, open, 0x63513a);
            head.ellipse(eye + gaze.signum(), 35, 5, open, 0x171814);
            if open >= 5 {
                head.dot(eye - 2, 32, LIGHT);
                head.dot(eye - 1, 32, LIGHT);
                head.dot(eye + 2, 38, 0x777467);
            }
            head.line((eye - 5, 29), (eye - 1, 27), SHADE);
            head.line((eye + 1, 27), (eye + 5, 29), SAND);
        } else {
            head.line((eye - 6, 35), (eye, 37), SHADE);
            head.line((eye, 37), (eye + 6, 35), SHADE);
        }
        head.line((eye - side * 7, 27), (eye + side * 3, 25), SAND);
        head.line((eye + side * 3, 25), (eye + side * 7, 28), CREAM);
    }
    head.polygon(&[(47, 34), (49, 34), (52, 45), (48, 55), (45, 45)], GOLD);
    head.line((47, 39), (47, 49), LIGHT);
    head.line((48, 52), (48, 55), SHADE);
    let mut dressed = Canvas::new(120, 112, TRANSPARENT);
    for y in 0..head.height {
        for x in 0..head.width {
            let color = head.pixels[y * head.width + x];
            if color != TRANSPARENT {
                dressed.dot(x as i32 + 12, y as i32 + 24, color);
            }
        }
    }
    dressed.polygon(
        &[
            (22, 33),
            (29, 17),
            (42, 5),
            (59, 1),
            (77, 4),
            (90, 14),
            (101, 30),
            (93, 35),
            (82, 33),
            (70, 32),
            (55, 33),
            (43, 33),
        ],
        0x632b27,
    );
    dressed.polygon(
        &[
            (25, 32),
            (32, 18),
            (45, 7),
            (60, 3),
            (75, 6),
            (86, 15),
            (95, 29),
            (93, 31),
            (80, 31),
            (69, 30),
            (54, 31),
            (40, 33),
        ],
        0xb84739,
    );
    dressed.polygon(
        &[
            (31, 25),
            (38, 14),
            (50, 8),
            (63, 6),
            (75, 10),
            (59, 10),
            (48, 15),
            (41, 28),
        ],
        0xd7614c,
    );
    dressed.line((45, 18), (40, 30), 0x91382f);
    dressed.line((69, 17), (82, 22), 0x91382f);
    dressed.ellipse(59, 34, 36, 8, CREAM);
    dressed.ellipse(57, 32, 34, 7, IVORY);
    dressed.line((29, 29), (39, 27), LIGHT);
    dressed.line((43, 26), (60, 25), LIGHT);
    dressed.line((65, 26), (81, 28), LIGHT);
    for x in (29..91).step_by(6) {
        dressed.line((x, 36), (x + 2, 37), SAND);
        dressed.dot(x + 1, 29, LIGHT);
    }
    dressed.ellipse(101, 35, 8, 9, CREAM);
    dressed.ellipse(100, 33, 7, 7, IVORY);
    dressed.ellipse(98, 31, 3, 3, LIGHT);
    dressed.dot(102, 40, SAND);
    dressed
}

pub fn render(seconds: f64) -> Vec<u32> {
    let t = if seconds.is_finite() {
        seconds.rem_euclid(12.0)
    } else {
        0.0
    };
    let turn = (std::f64::consts::TAU * t / 12.0).sin();
    let breath = (std::f64::consts::TAU * t / 4.0).sin();
    let bob = (breath * 0.8).round() as i32;
    let gaze = if (0.8..2.7).contains(&t) {
        -1
    } else if (6.7..9.0).contains(&t) {
        1
    } else {
        0
    };
    let blink = pulse(t, 3.84, 0.13)
        .max(pulse(t, 9.9, 0.13))
        .max(pulse(t, 10.22, 0.11));
    let stretch = (pulse(t, 7.7, 0.9) * 4.0).round() as i32;
    let mut c = Canvas::new(WIDTH, HEIGHT, BACKGROUND);
    c.ellipse(96, 167, 41, 3, 0x1c1e1a);
    c.polygon(&[(58, 164), (129, 164), (135, 168), (55, 168)], 0x34372f);
    c.line((58, 164), (128, 164), 0x636452);
    c.line((64, 166), (132, 166), 0x43453b);
    c.polygon(&[(85, 142), (107, 142), (105, 162), (88, 162)], INK);
    for x in [89, 94, 99, 104] {
        c.line((x, 143), (x - 1, 160), UMBER);
        c.line((x - 1, 151), (x, 153), SAND);
    }
    c.ellipse(96, 121 - bob, 43, 37, INK);
    c.ellipse(96, 120 - bob, 41, 36, UMBER);
    c.ellipse(96, 122 - bob, 36, 34, SAND);
    c.ellipse(94, 122 - bob, 33 + (breath * 0.5).round() as i32, 33, CREAM);
    c.ellipse(91, 120 - bob, 27, 30, IVORY);
    c.ellipse(95, 94 - bob, 23, 8, SAND);
    for row in 0..11 {
        for column in -4i32..=4 {
            let y = 99 + row * 5 + (column * 3 + row * 2).rem_euclid(3) - bob;
            let x = 95 + column * 6 + (row % 2) * 3;
            if (x - 95).pow(2) * 5 + (y - (122 - bob)).pow(2) * 4 < 3300 {
                let pattern = (column * 11 + row * 7).rem_euclid(9);
                let color = if pattern == 0 {
                    GOLD
                } else if pattern < 3 {
                    SAND
                } else {
                    CREAM
                };
                c.line((x - 2, y), (x, y + 1), color);
                c.line((x, y + 1), (x + 2, y), color);
                if pattern == 0 || pattern == 4 {
                    c.dot(x - 1, y - 1, LIGHT);
                }
            }
        }
    }
    for side in [-1, 1] {
        let wing = [
            (28, 86),
            (42 + stretch, 99),
            (44 + stretch, 117),
            (38, 140),
            (25, 153),
            (21, 144),
            (29, 117),
            (25, 94),
        ];
        let wing: Vec<_> = wing.iter().map(|(x, y)| (96 + side * x, y - bob)).collect();
        c.polygon(&wing, INK);
        let inner = [
            (29, 89),
            (40 + stretch, 101),
            (41 + stretch, 117),
            (35, 138),
            (26, 148),
            (24, 141),
            (31, 115),
            (28, 95),
        ];
        let inner: Vec<_> = inner
            .iter()
            .map(|(x, y)| (96 + side * x, y - bob))
            .collect();
        c.polygon(&inner, UMBER);
        for row in 0..10 {
            let y = 96 + row * 5 - bob;
            let x = 96 + side * (34 + (stretch / 2) - (row / 4));
            c.line((x - side * 3, y), (x + side * 3, y + 4), SAND);
            c.line((x + side * 3, y + 4), (x + side * 6, y + 2), SHADE);
            c.dot(x, y - 1, CREAM);
        }
        c.line(
            (96 + side * 29, 116 - bob),
            (96 + side * 25, 145 - bob),
            GOLD,
        );
        let foot = 96 + side * 12;
        c.ellipse(foot, 155, 4, 6, CREAM);
        c.line((foot - 2, 153), (foot - 1, 158), IVORY);
        c.line((foot + 2, 153), (foot + 1, 158), SAND);
        c.line((foot, 157), (foot, 163), SAND);
        for toe in -1..=1 {
            c.line((foot, 159), (foot + toe * 3, 164), GOLD);
            c.dot(foot + toe * 3, 165, INK);
        }
    }
    let head = head(gaze, blink);
    c.rotated(
        &head,
        36 + (turn * 1.2).round() as i32,
        2 - bob,
        turn * 0.065,
    );
    c.pixels
}

pub fn write_ppm(path: &Path, seconds: f64) -> io::Result<()> {
    let mut file = std::io::BufWriter::new(std::fs::File::create(path)?);
    write!(file, "P6\n{WIDTH} {HEIGHT}\n255\n")?;
    for pixel in render(seconds) {
        file.write_all(&[(pixel >> 16) as u8, (pixel >> 8) as u8, pixel as u8])?;
    }
    file.flush()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn owl_has_a_bounded_pixel_canvas_and_a_deliberate_palette() {
        let pixels = render(0.0);
        assert_eq!(pixels.len(), WIDTH * HEIGHT);
        assert!(pixels.iter().all(|pixel| *pixel <= 0xffffff));
        assert!(pixels.iter().collect::<HashSet<_>>().len() >= 12);
        assert_eq!(pixels[0], BACKGROUND);
        assert_eq!(pixels[WIDTH - 1], BACKGROUND);
    }

    #[test]
    fn the_character_moves_while_the_background_and_ledge_stay_still() {
        let first = render(0.0);
        let blinking = render(3.84);
        let looking = render(7.7);
        assert!(first != blinking, "Eyes must blink");
        assert!(first != looking, "Head and wings must move");
        let changes = first.iter().zip(&looking).filter(|(a, b)| a != b).count();
        assert!((20..WIDTH * HEIGHT / 3).contains(&changes));
        assert_eq!(&first[168 * WIDTH..], &looking[168 * WIDTH..]);
    }

    #[test]
    fn time_is_deterministic_and_wraps_without_a_jump() {
        assert_eq!(render(0.0), render(12.0));
        assert_eq!(render(3.84), render(3.84));
        assert_eq!(render(f64::NAN), render(0.0));
        assert_eq!(render(f64::INFINITY), render(0.0));
    }

    #[test]
    fn santa_hat_and_fuller_body_are_visible() {
        let pixels = render(0.0);
        assert!(pixels[..45 * WIDTH].contains(&0xb84739));
        assert!(pixels[..45 * WIDTH].contains(&LIGHT));
        let body_width = pixels[120 * WIDTH..121 * WIDTH]
            .iter()
            .filter(|pixel| **pixel != BACKGROUND)
            .count();
        assert!(body_width >= 70);
    }
}
