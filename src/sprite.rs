// Keep the hood anchored to the original grid. The trailing cloth uses the lower margin.
pub const PIXELS: usize = 32 * 36;
pub fn height(width: i32) -> i32 {
    width / 32 * 36
}

use crate::behavior::{Gesture, Pose, State};

pub fn draw(pose: Pose, sparks: bool, beat: f32) -> [u32; PIXELS] {
    let Pose {
        gesture,
        state,
        frame,
        irritation,
        glance,
        flutter,
        blink,
        settle,
        lift,
        drape,
    } = pose;
    let dancing = state == State::Dancing;
    let dragging = state == State::Dragging;
    let seated = settle >= 2;
    let sleeping = settle >= 4 && !dragging && !dancing;
    let mut p = [0; PIXELS];
    let phase = frame as f32 * std::f32::consts::TAU / 24.0;
    // One short arc per gesture, sampled at the configured animation rate.
    let mut rock = 0;
    let mut hood = 0;
    let mut yawn = 0;
    let mut smooth = 0;
    let mut content = false;
    if let Some((kind, t)) = gesture {
        let arc = (t * std::f32::consts::PI).sin();
        match kind {
            Gesture::Pet => {
                content = true;
                rock = (1.35 * (t * std::f32::consts::TAU).sin()).round() as i32;
            }
            Gesture::Shake => {
                rock = (arc * (t * 18.).sin()).round() as i32;
            }
            Gesture::Hood => hood = (arc * 8.).round() as i32,
            Gesture::Cloak => smooth = (arc * 5.).round() as i32,
            Gesture::Yawn => yawn = (arc * 3.).round() as i32,
        }
    }
    let sway = if dancing {
        (phase.sin() * (1. + 0.45 * beat)).round() as i32
    } else {
        rock
    };
    let lift = if dancing {
        (lift + (beat * (phase * 2.).sin()).round() as i32).clamp(-2, 2)
    } else {
        lift
    };
    let ink = 0xff100b1d;
    let dark = 0xff231733;
    let plum = 0xff492073;
    let purple = 0xff8e46df;
    let light = 0xffd9a2ff;
    let mut dot = |x: i32, y: i32, c| {
        debug_assert!((0..32).contains(&x) && (0..36).contains(&(y + lift)));
        p[((y + lift) * 32 + x) as usize] = c;
    };
    // Crescent blade and staff
    for y in 3..=27 {
        let x = 28 - y / 6;
        dot(x, y, ink);
        dot(x - 1, y, 0xff69407c);
        dot(x - 2, y, ink);
    }
    for (i, row) in [
        "  ####",
        "  #+++##",
        "  #**++#",
        "  ##**++#",
        "   ##**+#",
        "     #*+#",
        "      #+#",
        "      #+#",
        "      ##",
        "      #",
    ]
    .iter()
    .enumerate()
    {
        for (j, c) in row.bytes().enumerate() {
            let color = match c {
                b'#' => ink,
                b'+' => 0xffebe1ff,
                b'*' => purple,
                _ => continue,
            };
            dot(23 + j as i32, 2 + i as i32, color);
        }
    }
    dot(26, 6, light);
    dot(26, 7, purple);
    // Drape runs from -4 (suspended by the hood) to +4 (turning to music).
    // The fabric lags behind the shoulders, with one continuous lower edge.
    let pulled = (-drape).max(0);
    let spin = drape.max(0);
    let rest = settle.min(3);
    let wrap = (settle - 3).max(0);
    let wind = if flutter && !sleeping {
        (phase - 0.85).sin()
    } else {
        0.
    };
    let trail = (wind
        * (1.5 + spin as f32 * 0.55 + pulled as f32 * 0.24 + if dancing { beat * 0.5 } else { 0. }))
    .round() as i32;
    let edge_wave = if flutter && !sleeping {
        phase.cos().round() as i32
    } else {
        0
    };
    let shoulder = sway;
    let trim = 0xffb675ff;
    let lining = 0xff613398;
    let mut above = u32::MAX;
    for y in 17i32..=32 {
        let mut row = 0u32;
        let fall = (y - 20).max(0);
        let center = 13 + shoulder * (8 - fall).max(0) / 8 - (trail * fall / 9).clamp(-3, 2);
        let mut width = 6 + ((y - 17) * 16 + spin * fall * 3) / 48;
        // Gather fabric at the shoulders while keeping a broad, flared hem.
        width += rest * (y - 20).clamp(0, 4) / 8;
        width -= (y - 25).max(0) * (rest - wrap) / 4;
        width -= pulled * (4 - (y - 21).abs()).max(0) / 12;
        width += smooth * (y - 22).clamp(0, 6) / 15;
        let width = width.clamp(2, 11);
        for d in -width..=width {
            let side = d.abs();
            let wave = if flutter && !sleeping {
                ((d + edge_wave * 2 + 12).rem_euclid(7) - 3).abs() / 2
            } else {
                0
            };
            let mut hem = 29 - wave;
            hem -= side * (rest - wrap) / 9;
            hem -= (side - 7).max(0) * wrap / 5;
            hem += d * trail / 14;
            // A single sweeping curve keeps the hem continuous when lifted.
            if pulled > 0 {
                let curve = 1 - (d + trail).abs() / 5;
                hem += (curve + wave) * pulled / 4;
            }
            let end = hem.min(32);
            // Keep the trailing edge attached when a fold slides sideways.
            let bit = 1u32 << (center + d);
            if y > end || (y >= 27 && above & bit == 0) {
                continue;
            }
            let fold = (d + trail * fall / 16).abs();
            let color = if side == width || y == end {
                ink
            } else if y == end - 1 {
                if side < 3 {
                    plum
                } else {
                    lining
                }
            } else if side == width - 1 {
                if d < 0 && y < 25 {
                    trim
                } else {
                    purple
                }
            } else if fold == 2 + fall / 3 {
                plum
            } else if fold == 3 + fall / 3 {
                ink
            } else if d < 0 && side > width - 4 {
                plum
            } else {
                dark
            };
            row |= bit;
            dot(center + d, y, color);
        }
        above = row;
    }
    // Droop the hood towards the staff as the familiar nods off.
    let mut head = |x: i32, y: i32, c| {
        let tilt = if sleeping {
            (x - 13) / 8 + (settle - 5).max(0)
        } else {
            0
        };
        let nod = if dancing {
            (beat * (phase * 2.).cos()).round() as i32
        } else {
            0
        };
        dot(
            x + sway + i32::from(sleeping && settle >= 5),
            y + tilt + nod + (x - 13) * rock / 9 + i32::from(hood >= 7 && x < 12)
                - i32::from(yawn == 3),
            c,
        );
    };
    // Ears
    for i in 0..9 {
        for j in 0..=i {
            for x in [4 + j, 22 - j] {
                head(
                    x,
                    3 + i,
                    if j == 0 || i == j {
                        ink
                    } else if j == 1 {
                        purple
                    } else {
                        plum
                    },
                );
            }
        }
    }
    for (row, w) in [3, 6, 8, 9, 10, 10, 11, 11, 11, 11, 10, 9, 8, 6, 4]
        .into_iter()
        .enumerate()
    {
        let y = 6 + row as i32;
        for x in 13 - w..=13 + w {
            let d = (x - 13i32).abs();
            head(
                x,
                y,
                if d == w || row == 0 {
                    ink
                } else if d == w - 1 || row == 1 {
                    purple
                } else if x < 9 || y < 10 {
                    plum
                } else {
                    dark
                },
            );
        }
    }
    for (row, w) in [2, 5, 7, 8, 8, 8, 7, 5].into_iter().enumerate() {
        for x in 13 - w..=13 + w {
            head(x, 11 + row as i32, 0xff080610);
        }
    }
    // Light on the hood and the inner folds of the ears.
    for (x, y) in [(5, 5), (21, 5), (8, 8), (9, 8), (10, 7), (11, 7), (6, 10)] {
        head(x, y, light);
    }
    if dragging {
        for i in 0..4 {
            for x in 12 - i..=14 + i {
                head(
                    x,
                    3 + i,
                    if x == 12 - i || x == 14 + i {
                        ink
                    } else {
                        plum
                    },
                );
            }
        }
    }
    if (dragging || irritation >= 3) && !sleeping {
        for i in 0..4 {
            for x in [8 + i, 18 - i] {
                head(x, 14 + i / 2, light);
                head(x, 15 + i / 2, purple);
            }
        }
        if dragging || irritation >= 5 {
            head(12, 18, light);
            head(
                13,
                if matches!(gesture, Some((Gesture::Shake, _))) {
                    19
                } else {
                    17
                },
                light,
            );
            head(14, 18, light);
        } else {
            head(10, 16, light);
            head(17, 16, light);
        }
    } else if content || yawn > 0 {
        for x in [9, 16] {
            for i in -1..=2 {
                let edge = i32::from(i == -1 || i == 2);
                head(x + i, 14 + edge, light);
            }
        }
        if yawn > 0 {
            for i in 0..yawn {
                head(12, 16 + i, lining);
                head(14, 16 + i, lining);
            }
            head(13, 16, lining);
            head(13, 16 + yawn, light);
        } else {
            head(12, 16, purple);
            head(13, 17, light);
            head(14, 16, purple);
        }
    } else if sleeping || blink {
        for x in [9, 16] {
            for i in -1..=2 {
                let dy = if sleeping && (0..=1).contains(&i) {
                    1
                } else {
                    0
                };
                head(x + i, 15 + dy, light);
            }
        }
    } else {
        for x in [9 + glance, 16 + glance] {
            for j in 0..3 {
                for k in 0..2 {
                    head(x + k, 14 + j, if j == 0 { 0xfffcf4ff } else { 0xffcc74ff });
                }
            }
        }

        head(8 + glance, 14, light);
        head(18 + glance, 14, light);
        head(9 + glance, 16, purple);
        head(17 + glance, 16, purple);
    }
    if dancing {
        // Padded headband and mirrored ear cups.
        for i in 0i32..=11 {
            let y = 3 + (i * i) / 18;
            for x in [13 - i, 13 + i] {
                head(x, y, ink);
                head(x, y + 1, light);
                head(x, y + 2, plum);
            }
        }
        for (j, row) in [
            " ### ", "#+++#", "#***#", "#*+*#", "#*+*#", "#***#", "#...#", " ### ",
        ]
        .iter()
        .enumerate()
        {
            for (i, c) in row.bytes().enumerate() {
                let color = match c {
                    b'#' => ink,
                    b'+' => 0xfffbdeff,
                    b'*' => 0xffbc60ff,
                    b'.' => plum,
                    _ => continue,
                };
                for x in [1 + i as i32, 25 - i as i32] {
                    head(x, 10 + j as i32, color);
                }
            }
        }
        for (x, y) in [(12, 17), (13, 18), (14, 17)] {
            head(x, y, light);
        }
    }
    // An open collar in flight, folded sleeves at rest. The two front
    // panels overlap higher and higher as the familiar falls asleep.
    let pin = 13 + shoulder;
    for d in 1..=4 {
        for x in [pin - d, pin + d] {
            dot(x, 21 - d / 2, plum);
            dot(x, 22 - d / 2, purple);
        }
    }
    if rest > 0 && wrap == 0 {
        for side in [-1, 1] {
            for i in 0..=rest * 2 {
                let x = 13 + side * (7 - i);
                let y = 21 + (3 - (i - 3).abs()) / 2 - wrap;
                dot(x, y, ink);
                dot(x, y + 1, plum);
                dot(x, y + 2, if i < 4 { lining } else { purple });
            }
        }
    }
    if wrap > 0 {
        // The collar rises to the cheeks. Two lapels meet at the clasp,
        // leaving the front below it clear for long, vertical folds.
        for side in [-1, 1] {
            for i in 0..=7 {
                let x = 13 + side * i;
                let y = 22 - i * wrap / 5;
                dot(x, y - 1, ink);
                dot(x, y, if i > 4 { trim } else { purple });
                dot(x, y + 1, plum);
                if i > 2 {
                    dot(x, y + 2, dark);
                }
            }
        }
        for i in 1..=5 {
            let x = 13 - i / 2;
            dot(x, 22 + i, ink);
            dot(x + 1, 22 + i, if i <= 2 { lining } else { plum });
        }
    }
    let pin_y = 20 + wrap.min(2);
    for (dx, dy) in [(-1, 0), (0, -1), (1, 0), (0, 1)] {
        dot(pin + dx, pin_y + dy, light);
    }
    dot(pin, pin_y, purple);
    // A free sleeve reaches up to the hood, covers a yawn or brushes the lapel.
    if hood + smooth + yawn > 0 {
        let (hx, hy) = if hood > 0 {
            (7 - hood / 3, 21 - hood * 5 / 4)
        } else if yawn > 0 {
            (7 + yawn, 21 - yawn)
        } else {
            (8 + smooth, 21 + smooth)
        };
        let len = (hy - 21).abs().max((hx - 6).abs()).max(1);
        for j in 0..=len {
            let x = 6 + (hx - 6) * j / len;
            let y = 21 + (hy - 21) * j / len;
            dot(x - 1, y, ink);
            dot(x, y, plum);
            dot(x + 1, y, lining);
        }
        dot(hx, hy, light);
        dot(hx + 1, hy, light);
        dot(hx, hy + 1, purple);
    }
    // The hand slides down the staff when resting.
    let grip = 18 + rest / 2 + wrap / 2;
    let hand = 28 - grip / 6 - 2;
    for (dx, dy, c) in [
        (0, 0, light),
        (1, 0, light),
        (0, 1, light),
        (1, 1, purple),
        (-1, 1, plum),
        (-2, 1, purple),
        (-1, 2, ink),
        (0, 2, ink),
    ] {
        dot(hand + dx, grip + dy, c);
    }
    if sleeping {
        for (x, y) in [
            (0, 1),
            (1, 1),
            (2, 1),
            (3, 1),
            (2, 2),
            (1, 3),
            (0, 4),
            (1, 4),
            (2, 4),
            (3, 4),
        ] {
            dot(x, y, light);
        }
    } else if dancing && sparks {
        let y = 18 - (frame % 12) as i32 / 3;
        for (dx, dy) in [
            (0, 0),
            (1, 0),
            (0, -1),
            (1, -1),
            (1, -2),
            (1, -3),
            (1, -4),
            (2, -4),
            (3, -3),
        ] {
            dot(27 + dx, y + dy, light);
        }
    } else if sparks && !dragging && !seated {
        for (x, y) in [(1, 20), (29, 15), (29, 24)] {
            let t = phase + x as f32;
            let y = y + (t.cos() * 2.).round() as i32;
            dot(x, y, light);
            if t.sin() > 0. {
                for (dx, dy) in [(1, 0), (-1, 0), (0, -1), (0, 1)] {
                    dot(x + dx, y + dy, purple);
                }
            }
        }
    }
    p
}

// A small, hand-pixelled portrait. The same circle supplies the Wayland hit mask.
pub fn icon(pixels: &mut [u8], side: i32, unread: bool, runs: &mut Vec<(i32, i32, i32)>) {
    const FACE: [&[u8; 20]; 18] = [
        b"                    ",
        b"                    ",
        b"    L          L    ",
        b"    LP        PL    ",
        b"    LPV LLLL VPL    ",
        b"    LPVPPPPPPVPL    ",
        b"    PPVVVVVVVVPP    ",
        b"   LPVVVVVVVVVVPL   ",
        b"   PVVVPPPPPPVVVP   ",
        b"  LPVVPKKKKKKPVVPL  ",
        b"  PVVPKKKKKKKKPVVP  ",
        b"  PVPKWWKKKKWWKPVP  ",
        b"  PVPKKLLKKLLKKPVP  ",
        b"  VVPKKPPKKPPKKPVV  ",
        b"   VVP KKKKKK PVV   ",
        b"    VPVVKKKKVVPV    ",
        b"      PPVLLVPP      ",
        b"        PP          ",
    ];
    for y in 0..side {
        let mut cut = side;
        for x in 0..side {
            let r = (2 * x + 1 - side).pow(2) + (2 * y + 1 - side).pow(2);
            let c = if r > side * side {
                0
            } else {
                cut = cut.min(x);
                let dot = (8 * x - 6 * side + 4).pow(2) + (8 * y - 6 * side + 4).pow(2);
                if unread && dot <= (side * 7 / 6).pow(2) {
                    if dot * 3 <= 2 * side * side {
                        0xffffbb45
                    } else {
                        0xff24132e
                    }
                } else if r > (side - 3).pow(2) {
                    0xffcc9bff
                } else {
                    match FACE[((2 * y + 1) * 10 / side).min(17) as usize]
                        [((2 * x + 1) * 10 / side) as usize]
                    {
                        b'L' => 0xffdfbaff,
                        b'P' => 0xff9446f5,
                        b'V' => 0xff482478,
                        b'K' => 0xff090611,
                        b'W' => 0xffffffff,
                        _ => 0xff201333,
                    }
                }
            };
            let i = ((y * side + x) * 4) as usize;
            pixels[i..i + 4].copy_from_slice(&u32::to_ne_bytes(c));
        }
        if cut < side {
            runs.push((cut, y, side - 2 * cut));
        }
    }
}

#[test]
fn icon_input_matches_alpha() {
    for n in crate::config::ICON_SIZES {
        let mut px = vec![0; (4 * n * n) as usize];
        let mut runs = Vec::new();
        icon(&mut px, n, false, &mut runs);
        let plain = px.clone();
        let mask = runs.clone();
        runs.clear();
        icon(&mut px, n, true, &mut runs);
        assert_ne!(plain, px);
        assert_eq!(runs, mask);
        assert_eq!(px[3], 0);
        for (i, pixel) in px.chunks_exact(4).enumerate() {
            let (x, y) = (i as i32 % n, i as i32 / n);
            assert_eq!(
                pixel[3] != 0,
                runs.iter()
                    .any(|&(a, b, w)| b == y && (a..a + w).contains(&x))
            );
        }
    }
}
