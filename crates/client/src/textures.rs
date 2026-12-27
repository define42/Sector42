//! Pixel art for the station. Paint at native resolution so the nearest-sampled
//! textures stay crisp at short distances. All coordinates start at top left.

type Rgb = [i32; 3];
const SIDE: i32 = 128;
const LAYERS: i32 = 10;
const ORANGE: Rgb = [221, 78, 28];
const INK: Rgb = [33, 37, 44];
const PAINT: Rgb = [253, 242, 213];

pub fn generate() -> Vec<u8> {
    let mut rgba = Vec::with_capacity((LAYERS * SIDE * SIDE * 4) as usize);
    for layer in 0..LAYERS {
        for y in 0..SIDE {
            for x in 0..SIDE {
                // Distance from either edge for mirrored details.
                let u = x.min(SIDE - 1 - x);
                let v = y.min(SIDE - 1 - y);
                let color = match layer {
                    0 => [255; 3],
                    1 => wall(x, y, u, v),
                    2 | 7 => floor(layer == 7, x, y, u, v),
                    3 => grille(y, u, v),
                    4 => hazard(x, y, u, v),
                    5 => cargo(x, y, u, v),
                    6 => sign(x, y, u, v),
                    8 => console(x, y, u, v),
                    _ => shutter(x, y),
                };
                let wear = if layer == 0 { 0 } else { patina(x, y) };
                rgba.extend(color.map(|c| (c + wear).clamp(0, 255) as u8));
                rgba.push(255);
            }
        }
    }
    rgba
}

fn shade(color: Rgb, offset: i32) -> Rgb {
    color.map(|c| c + offset)
}

fn noise(x: i32, y: i32) -> i32 {
    let a = (x as u32).wrapping_mul(843_173) ^ (y as u32).wrapping_mul(168_251);
    ((a ^ (a >> 11)).wrapping_mul(0x9e37_79b9) >> 24) as i32
}

// Several scales of grain plus occasional short, diagonal scratches.
fn patina(x: i32, y: i32) -> i32 {
    let scratch = match noise((x + 2 * y) / 8, (2 * x - y) / 2) {
        0 => -41,
        1 => 37,
        _ => 0,
    };
    noise(x, y) / 16 + noise(x / 3, y / 3) / 22 + noise(x / 12, y / 8) / 28 - 17 + scratch
}

fn bolt(x: i32, y: i32) -> Option<Rgb> {
    let d = x * x + y * y;
    match d {
        0..=4 if y == 0 => Some([33; 3]),
        0..=5 => Some([153 - y * 42; 3]),
        6..=10 => Some([49; 3]),
        11..=14 => Some([93 + 25 * y; 3]),
        _ => None,
    }
}

// One recessed seam, with a bright lip on its upper and left edges.
fn seam(x: i32, y: i32, u: i32, v: i32) -> Option<Rgb> {
    let lit = (u <= v && x < 64) || (u > v && y < 64);
    match u.min(v) {
        0 => Some([38; 3]),
        1 => Some([88; 3]),
        2 => Some([if lit { 246 } else { 124 }; 3]),
        3 => Some([if lit { 224 } else { 158 }; 3]),
        _ => None,
    }
}

fn wall(x: i32, y: i32, u: i32, v: i32) -> Rgb {
    if let Some(c) = seam(x, y, u, v).or_else(|| bolt(u - 9, v - 9)) {
        return c;
    }
    // Clipped panel corners with a shallow pull handle.
    if u > 46 && (13..=19).contains(&y) {
        return [match y {
            13 | 14 => 92,
            15..=17 => 53,
            _ => 225,
        }; 3];
    }
    let lip = match (u - 12).min(v - 12).min(u + v - 37) {
        ..=-1 => -17,
        0 => -93,
        1 => -34,
        2 => 23,
        _ => 0,
    };
    [214 - y / 9 + lip; 3]
}

fn floor(marked: bool, x: i32, y: i32, u: i32, v: i32) -> Rgb {
    if let Some(c) = seam(x, y, u, v).or_else(|| bolt(u - 9, v - 9)) {
        return c;
    }
    if (17..=37).contains(&u) && (7..=13).contains(&v) {
        return [match u % 5 {
            2 | 3 => 55,
            4 => 102,
            0 => 218,
            _ => 172,
        }; 3];
    }
    let mut level = if u + v < 26 { 146 } else { 186 };
    // Two forward chevrons painted over the diamond tread.
    let arrow = y - (63 - u) * 2 / 3;
    if marked && u >= 16 && ((18..=38).contains(&arrow) || (57..=77).contains(&arrow)) {
        level = 255;
    } else if marked && u >= 16 && v >= 18 {
        level -= 45;
    }
    let grip = if u >= 16 && v >= 18 && (x + y) % 8 < 3 {
        match (x + 128 - y) % 8 {
            0 => 17,
            1 | 2 => -20,
            _ => 0,
        }
    } else {
        0
    };
    [level + grip; 3]
}

fn grille(y: i32, u: i32, v: i32) -> Rgb {
    if let Some(c) = bolt(u - 6, v - 6) {
        return c;
    }
    if u.min(v) <= 1 {
        return INK;
    }
    if u.min(v) <= 9 || u >= 60 {
        return shade([81, 87, 97], if u.min(v) == 2 || u == 60 { 37 } else { 0 });
    }
    let edge = (u - 10).min(v - 10).min(59 - u);
    let slat = match (y - 10) % 9 {
        0..=3 => -32,
        4 => 70,
        5..=7 => 91 - ((y - 10) % 9) * 8,
        _ => 0,
    };
    shade([43, 48, 57], slat - (4 - edge).max(0) * 10)
}

fn hazard(x: i32, y: i32, u: i32, v: i32) -> Rgb {
    if let Some(c) = bolt(u - 9, v - 10) {
        return c;
    }
    if v < 4 {
        return INK;
    }
    let paint = if (x + y / 4) % 32 < 16 {
        [255, 171, 27]
    } else {
        INK
    };
    if noise(x / 2, y / 2) < 3 || (v < 9 && noise(x, y) < 74) {
        [120, 110, 97]
    } else {
        shade(paint, if v == 4 { 40 } else { 0 })
    }
}

fn cargo(x: i32, y: i32, u: i32, v: i32) -> Rgb {
    // Paper consignment label and barcode.
    if (43..84).contains(&x) && (87..108).contains(&y) {
        if (47..80).contains(&x)
            && ((y < 99 && y > 89 && noise(x, 9) < 120) || (y == 103 && x % 4 != 0))
        {
            return INK;
        }
        return PAINT;
    }
    if let Some(c) = bolt(u - 10, v - 10) {
        return c;
    }
    let edge = u.min(v);
    if edge < 3 {
        return INK;
    }
    if u.max(v) < 28 && u + v < 41 {
        return shade([63, 67, 75], if edge == 3 || u + v == 40 { 58 } else { 0 });
    }
    let brace = (u - v).abs();
    if edge <= 14 || brace <= 11 {
        let bevel = match (14 - edge).max(11 - brace) {
            0 => -69,
            1 => 68,
            2 => 31,
            _ => 0,
        };
        return shade(ORANGE, bevel + 22);
    }
    let depth = (edge - 14).min(brace - 11).min(6);
    shade(ORANGE, -112 + depth * 12 - (x % 8 == 1) as i32 * 12)
}

fn sign(x: i32, y: i32, u: i32, v: i32) -> Rgb {
    if let Some(c) = bolt(u - 7, v - 7) {
        return c;
    }
    if u.min(v) < 2 {
        return INK;
    }
    if (6..=10).contains(&y) && (15..=47).contains(&x) && x % 9 < 6 {
        return INK;
    }
    if (116..=120).contains(&y) && (74..=112).contains(&x) && noise(x, 2) < 143 {
        return INK;
    }
    if v == 9 && u >= 16 {
        return shade(ORANGE, -57);
    }
    // Stencil bridges interrupt the crossbar and the two stems.
    let four = (10..=59).contains(&x)
        && (24..=103).contains(&y)
        && ((39..=54).contains(&x)
            || ((68..=83).contains(&y) && !(34..=38).contains(&x))
            || (y <= 70 && (206..=270).contains(&(4 * x + 3 * y)) && x < 36));
    let a = x - 67;
    let b = y - 24;
    let two = (0..=49).contains(&a)
        && (0..=79).contains(&b)
        && ((b < 16 && a + b >= 9 && a - b <= 40)
            || (a >= 34 && (9..=39).contains(&b) && !(18..21).contains(&b))
            || ((32..48).contains(&b) && a + b >= 41 && a + b <= 87)
            || (a < 16 && b >= 41 && !(58..61).contains(&b))
            || b >= 64);
    if (four || two) && noise(x, y) > 1 {
        return PAINT;
    }
    let chipped = noise(x / 3, y / 2) < 8 && (u.min(v) < 11 || noise(x, y) < 76);
    if chipped {
        [108, 92, 76]
    } else {
        shade(ORANGE, 9 - y / 6)
    }
}

fn console(x: i32, y: i32, u: i32, v: i32) -> Rgb {
    if let Some(c) = bolt(u - 6, v - 6) {
        return c;
    }
    if u.min(v) < 2 {
        return [14; 3];
    }
    if (12..=84).contains(&x) && (14..=65).contains(&y) {
        let signal = (x % 24 - 12).abs();
        if (y - 32 - signal).abs() < 2
            || (y < 24 && x < 49 && x % 6 < 4 && y > 19)
            || (y > 55 && y < 59 && x % 5 < 4 && x < 76)
        {
            return [87, 255, 234];
        }
        return shade(
            [10, 71, 79],
            if x % 10 == 0 || y % 10 == 0 { 22 } else { 0 } - (y % 2) * 8,
        );
    }
    if (8..=88).contains(&x) && (10..=69).contains(&y) {
        return [12; 3];
    }
    if (94..=115).contains(&x) && (17..=67).contains(&y) && y % 14 < 10 {
        return if y < 40 {
            [249, 106, 38]
        } else {
            [57, 249, 199]
        };
    }
    if (75..=116).contains(&y) && (13..=80).contains(&x) {
        let row = y - 75;
        if (x - 20 - (row / 14) * 22).abs() <= 5 && row % 14 < 11 {
            return if row % 14 == 5 { [11; 3] } else { [172; 3] };
        }
        if (4..8).contains(&(row % 14)) {
            return [14; 3];
        }
        if row % 14 == 1 && x % 6 == 0 {
            return [166; 3];
        }
    }
    if (91..=114).contains(&x) && (78..=111).contains(&y) {
        return if y < 94 { [251, 118, 36] } else { INK };
    }
    shade([63, 70, 81], if u.min(v) == 2 { 53 } else { 0 })
}

fn shutter(x: i32, y: i32) -> Rgb {
    let value = match y % 16 {
        0..=1 => 39,
        2 => 86,
        3 => 222,
        4..=12 => 187 - y % 16 * 3,
        13 => 134,
        _ => 96,
    };
    [value + noise(x / 3, 0) / 14 - 9; 3]
}

#[test]
fn opaque_rgba_layers_with_white_first() {
    let pixels = generate();
    assert_eq!(pixels.len(), 10 * 128 * 128 * 4);
    assert!(pixels[..128 * 128 * 4].iter().all(|&b| b == 255));
    assert!(pixels.iter().skip(3).step_by(4).all(|&a| a == 255));
}
