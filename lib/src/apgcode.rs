//! Encoding two-state patterns as apgcode (Wechsler encoding with Catagolue prefixes).

use crate::{CellState, World, rle::parse_rle};

const ALPHABET: &[u8; 32] = b"0123456789abcdefghijklmnopqrstuv";
const BASE36: &[u8; 36] = b"0123456789abcdefghijklmnopqrstuvwxyz";

/// Flush a run of empty columns between two non-empty columns.
fn push_zero_run(out: &mut String, mut zeroes: usize) {
    while zeroes >= 40 {
        out.push_str("yz");
        zeroes -= 39;
    }
    match zeroes {
        0 => {}
        1 => out.push('0'),
        2 => out.push('w'),
        3 => out.push('x'),
        _ => {
            out.push('y');
            out.push(BASE36[zeroes - 4] as char);
        }
    }
}

/// Encode one orientation of a bounding box.
///
/// `bbox` has dimensions `w` by `h`; `(length, breadth)` give the strip count and
/// strip height in this orientation, and `(ox, oy)` plus `(a, b)` and `(c, d)` are
/// the origin and basis vectors in local bounding-box coordinates.
#[allow(clippy::too_many_arguments)]
fn encode_orientation(
    bbox: &[bool],
    w: usize,
    h: usize,
    length: usize,
    breadth: usize,
    ox: i64,
    oy: i64,
    a: i64,
    b: i64,
    c: i64,
    d: i64,
) -> String {
    let mut out = String::new();
    for v in 0..breadth.div_ceil(5) {
        if v > 0 {
            out.push('z');
        }
        let mut zeroes = 0;
        for u in 0..length {
            let mut bits = 0u8;
            for k in 0..5usize {
                let row = 5 * v + k;
                if row < breadth {
                    let x = ox + a * u as i64 + b * row as i64;
                    let y = oy + c * u as i64 + d * row as i64;
                    if x >= 0
                        && x < w as i64
                        && y >= 0
                        && y < h as i64
                        && bbox[y as usize * w + x as usize]
                    {
                        bits |= 1 << k;
                    }
                }
            }
            if bits == 0 {
                zeroes += 1;
            } else {
                push_zero_run(&mut out, zeroes);
                zeroes = 0;
                out.push(ALPHABET[usize::from(bits)] as char);
            }
        }
    }
    while out.ends_with('z') {
        out.pop();
    }
    if out.is_empty() {
        out.push('0');
    }
    out
}

/// Encode the Wechsler body of a grid of `1` cells: shortest D8 orientation, ties lexicographically.
fn wechsler_body(grid: &[bool], w: usize, h: usize) -> String {
    if w == 0 || h == 0 {
        return "0".to_string();
    }
    let mut min_x = w;
    let mut min_y = h;
    let mut max_x = 0;
    let mut max_y = 0;
    for y in 0..h {
        for x in 0..w {
            if grid[y * w + x] {
                min_x = min_x.min(x);
                min_y = min_y.min(y);
                max_x = max_x.max(x);
                max_y = max_y.max(y);
            }
        }
    }
    if min_x > max_x || min_y > max_y {
        return "0".to_string();
    }

    let bw = max_x - min_x + 1;
    let bh = max_y - min_y + 1;
    let mut bbox = vec![false; bw * bh];
    for y in 0..bh {
        for x in 0..bw {
            bbox[y * bw + x] = grid[(min_y + y) * w + (min_x + x)];
        }
    }

    let x1 = bw as i64 - 1;
    let y1 = bh as i64 - 1;
    let params = [
        (bw, bh, 0, 0, 1, 0, 0, 1),
        (bw, bh, x1, 0, -1, 0, 0, 1),
        (bw, bh, 0, y1, 1, 0, 0, -1),
        (bw, bh, x1, y1, -1, 0, 0, -1),
        (bh, bw, 0, 0, 0, 1, 1, 0),
        (bh, bw, x1, 0, 0, -1, 1, 0),
        (bh, bw, 0, y1, 0, 1, -1, 0),
        (bh, bw, x1, y1, 0, -1, -1, 0),
    ];

    params
        .into_iter()
        .map(|(len, breadth, ox, oy, a, b, c, d)| {
            encode_orientation(&bbox, bw, bh, len, breadth, ox, oy, a, b, c, d)
        })
        .min_by(|a, b| (a.len(), a.as_str()).cmp(&(b.len(), b.as_str())))
        .expect("eight orientations")
}

fn single_apgcode(grid: &[bool], w: usize, h: usize, ones: usize) -> String {
    format!("xs{ones}_{}", wechsler_body(grid, w, h))
}

impl World {
    fn alive_grid(&self, t: i32) -> (Vec<bool>, usize) {
        let (w, h) = (self.config.width as usize, self.config.height as usize);
        let mut grid = vec![false; w * h];
        let mut ones = 0;
        for y in 0..h {
            for x in 0..w {
                if self.get_cell_state((x as i32, y as i32, t)) == Some(CellState::Alive) {
                    grid[y * w + x] = true;
                    ones += 1;
                }
            }
        }
        (grid, ones)
    }

    /// Output a single generation of the world in apgcode format (`xs<pop>_<body>`).
    ///
    /// Alive cells are encoded as 1 and dead or unknown cells as 0. The body is
    /// normalized over rotations, reflections, and position, so orientation and
    /// box position are not preserved. Here `xs` is a single-frame container
    /// prefix and does not assert that the pattern is a still life.
    ///
    /// Returns `None` for rules with more than two states.
    pub fn apgcode(&self, t: i32) -> Option<String> {
        if self.rule.num_states() > 2 {
            return None;
        }
        let w = self.config.width as usize;
        let h = self.config.height as usize;
        let t = t.rem_euclid(self.config.period as i32);
        let (grid, ones) = self.alive_grid(t);
        Some(single_apgcode(&grid, w, h, ones))
    }

    /// Output a complete assignment in apgcode format (`xs`, `xp`, or `xq` prefix).
    ///
    /// Computes the fundamental period `p0` and chooses the best Wechsler body
    /// across the `p0` generations. Only `Alive` cells count as 1 (and in the `xs`
    /// population); dead cells and background padding are 0.
    ///
    /// Returns `None` for rules with more than two states, or when any cell in
    /// the world box is still unknown.
    pub fn cycle_apgcode(&self) -> Option<String> {
        if self.rule.num_states() > 2 {
            return None;
        }
        let (w, h, p) = (
            self.config.width as i32,
            self.config.height as i32,
            self.config.period as i32,
        );
        let (dx, dy) = (self.config.dx, self.config.dy);
        for t in 0..p {
            for x in 0..w {
                for y in 0..h {
                    self.get_cell_state((x, y, t))?;
                }
            }
        }

        let mut p0 = p;
        for d in 2..=p {
            if p % d == 0 && dx % d == 0 && dy % d == 0 {
                let sub = p / d;
                let (sx, sy) = (dx / d, dy / d);
                let invariant = (0..w).all(|x| {
                    (0..h).all(|y| {
                        self.get_cell_state((x, y, 0)) == self.get_cell_state((x - sx, y - sy, sub))
                    })
                });
                if invariant && sub < p0 {
                    p0 = sub;
                }
            }
        }

        let mut first_ones = 0;
        let mut bodies = Vec::with_capacity(p0 as usize);
        for t in 0..p0 {
            let (grid, ones) = self.alive_grid(t);
            if t == 0 {
                first_ones = ones;
            }
            bodies.push(wechsler_body(&grid, w as usize, h as usize));
        }
        let best = bodies
            .into_iter()
            .min_by(|a, b| (a.len(), a.as_str()).cmp(&(b.len(), b.as_str())))
            .expect("period is nonzero");

        if p0 == 1 && dx == 0 && dy == 0 {
            Some(format!("xs{first_ones}_{best}"))
        } else if dx == 0 && dy == 0 {
            Some(format!("xp{p0}_{best}"))
        } else {
            Some(format!("xq{p0}_{best}"))
        }
    }
}

/// Encode the first RLE block in apgcode format (`xs<pop>_<body>`).
///
/// Only two-state RLE is supported: returns `None` on malformed RLE or if any
/// dying state is present. Omitted and unknown cells are encoded as dead.
pub fn apgcode_from_rle(input: &str) -> Option<String> {
    let block = parse_rle(input).ok()?.into_iter().next()?;
    let (w, h) = (block.size.0 as usize, block.size.1 as usize);
    let mut grid = vec![false; w * h];
    let mut ones = 0;
    for (x, y, state) in block.cells {
        if x < 0 || y < 0 || x >= w as i32 || y >= h as i32 {
            continue;
        }
        match state {
            CellState::Dead => {}
            CellState::Alive => {
                let index = y as usize * w + x as usize;
                if !grid[index] {
                    grid[index] = true;
                    ones += 1;
                }
            }
            CellState::Dying(_) => return None,
        }
    }
    Some(single_apgcode(&grid, w, h, ones))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Config, KnownCell};
    use std::collections::{BTreeSet, HashSet};

    /// Independent Wechsler body decoder used only for tests.
    fn decode_body(body: &str) -> Vec<(i32, i32)> {
        let bytes = body.as_bytes();
        let mut cells = Vec::new();
        let (mut cx, mut cy) = (0i32, 0i32);
        let mut i = 0;
        while i < bytes.len() {
            match bytes[i] {
                b'z' => {
                    cx = 0;
                    cy += 5;
                    i += 1;
                }
                b'w' => {
                    cx += 2;
                    i += 1;
                }
                b'x' => {
                    cx += 3;
                    i += 1;
                }
                b'y' => {
                    let pos = BASE36
                        .iter()
                        .position(|&c| c == bytes[i + 1])
                        .expect("valid base36 digit");
                    cx += pos as i32 + 4;
                    i += 2;
                }
                b => {
                    let bits = ALPHABET.iter().position(|&c| c == b).expect("column char");
                    for k in 0..5i32 {
                        if (bits & (1 << k)) != 0 {
                            cells.push((cx, cy + k));
                        }
                    }
                    cx += 1;
                    i += 1;
                }
            }
        }
        cells
    }

    fn normalize(cells: &[(i32, i32)]) -> BTreeSet<(i32, i32)> {
        if cells.is_empty() {
            return BTreeSet::new();
        }
        let min_x = cells.iter().map(|c| c.0).min().unwrap();
        let min_y = cells.iter().map(|c| c.1).min().unwrap();
        cells.iter().map(|&(x, y)| (x - min_x, y - min_y)).collect()
    }

    fn d8_normalized(cells: &[(i32, i32)]) -> HashSet<BTreeSet<(i32, i32)>> {
        let mut set = HashSet::new();
        for (swap, sx, sy) in [
            (false, 1, 1),
            (false, -1, 1),
            (false, 1, -1),
            (false, -1, -1),
            (true, 1, 1),
            (true, -1, 1),
            (true, 1, -1),
            (true, -1, -1),
        ] {
            let transformed: Vec<_> = cells
                .iter()
                .map(|&(x, y)| {
                    if swap {
                        (sx * y, sy * x)
                    } else {
                        (sx * x, sy * y)
                    }
                })
                .collect();
            set.insert(normalize(&transformed));
        }
        set
    }

    fn grid_from_cells(cells: &[(i32, i32)], w: usize, h: usize) -> Vec<bool> {
        let mut grid = vec![false; w * h];
        for &(x, y) in cells {
            if x >= 0 && y >= 0 && (x as usize) < w && (y as usize) < h {
                grid[y as usize * w + x as usize] = true;
            }
        }
        grid
    }

    #[test]
    fn known_bodies_and_single_prefixes() {
        // Block, beehive, and loaf are still lifes, so the single-generation
        // encoding equals their official Catagolue codes.
        assert_eq!(
            apgcode_from_rle("x = 2, y = 2, rule = B3/S23\n2o$2o!"),
            Some("xs4_33".to_string())
        );
        assert_eq!(
            apgcode_from_rle("b2o$o2bo$b2o!"),
            Some("xs6_696".to_string())
        );
        assert_eq!(
            apgcode_from_rle("b2o$o2bo$bobo$2bo!"),
            Some("xs7_2596".to_string())
        );
        assert_eq!(apgcode_from_rle("3o!"), Some("xs3_7".to_string()));
        assert_eq!(apgcode_from_rle("bob$2bo$3o!"), Some("xs5_153".to_string()));
        assert_eq!(apgcode_from_rle("b!"), Some("xs0_0".to_string()));
        assert_eq!(apgcode_from_rle("5o!"), Some("xs5_v".to_string()));
    }

    #[test]
    fn zero_runs_and_strip_separators() {
        // Construct single-strip patterns by testing encode_orientation directly
        // so trailing-zero trimming and D8 orientation choice do not hide codes.
        for count in [1usize, 2, 3, 4, 35, 36, 39, 40, 41, 78, 79, 80] {
            let w = count + 2;
            let mut bbox = vec![false; w];
            bbox[0] = true;
            bbox[count + 1] = true;
            let body = encode_orientation(&bbox, w, 1, w, 1, 0, 0, 1, 0, 0, 1);
            assert_eq!(decode_body(&body), vec![(0, 0), ((count + 1) as i32, 0)]);
        }

        // Specific canonical bodies containing `z` and long zero runs.
        assert_eq!(
            wechsler_body(&grid_from_cells(&[(0, 0), (0, 5)], 2, 7), 2, 7),
            "1z1"
        );
    }

    #[test]
    fn random_grids_roundtrip_and_d8_invariant() {
        let mut state = 0x1234_5678_9abc_def0u64;
        let mut next_rand = move || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state
        };

        for case in 0..400 {
            let w = (next_rand() % 90 + 1) as usize;
            let h = (next_rand() % 30 + 1) as usize;
            let density = if case % 5 == 0 { 0.0 } else { 0.2 };
            let mut grid = vec![false; w * h];
            let mut alive = Vec::new();
            for y in 0..h {
                for x in 0..w {
                    if (next_rand() as f64 / u64::MAX as f64) < density {
                        grid[y * w + x] = true;
                        alive.push((x as i32, y as i32));
                    }
                }
            }

            let encoded = wechsler_body(&grid, w, h);
            let decoded = decode_body(&encoded);
            assert!(
                d8_normalized(&decoded).contains(&normalize(&alive)),
                "roundtrip failed for {w}x{h}: {encoded}"
            );
            let dw = decoded.iter().map(|c| c.0 + 1).max().unwrap_or(0) as usize;
            let dh = decoded.iter().map(|c| c.1 + 1).max().unwrap_or(0) as usize;
            assert_eq!(
                wechsler_body(&grid_from_cells(&decoded, dw, dh), dw, dh),
                encoded,
                "encoding is not canonical"
            );

            // Explicit D8 symmetry of the input must preserve the encoding.
            for swap in [false, true] {
                for (sx, sy) in [(1, 1), (-1, 1), (1, -1), (-1, -1)] {
                    let moved: Vec<_> = alive
                        .iter()
                        .map(|&(x, y)| {
                            if swap {
                                (sy * x + 100, sx * y + 100)
                            } else {
                                (sx * x + 100, sy * y + 100)
                            }
                        })
                        .collect();
                    let canvas = w + h + 300;
                    let moved_grid = grid_from_cells(&moved, canvas, canvas);
                    assert_eq!(wechsler_body(&moved_grid, canvas, canvas), encoded);
                }
            }
        }
    }

    #[test]
    fn apgcode_from_rle_rejects_dying_states_and_bad_input() {
        assert_eq!(apgcode_from_rle("A$B!"), None);
        assert_eq!(apgcode_from_rle("!"), Some("xs0_0".to_string()));
        assert_eq!(apgcode_from_rle(""), None);
    }

    fn life_step(cells: &[(i32, i32)]) -> Vec<(i32, i32)> {
        let set: HashSet<(i32, i32)> = cells.iter().copied().collect();
        let mut next = BTreeSet::new();
        for &(x, y) in cells {
            for dy in -1..=1 {
                for dx in -1..=1 {
                    let nx = x + dx;
                    let ny = y + dy;
                    let n = (-1..=1)
                        .flat_map(|oy| (-1..=1).map(move |ox| (nx + ox, ny + oy)))
                        .filter(|&(px, py)| (px, py) != (nx, ny) && set.contains(&(px, py)))
                        .count();
                    if n == 3 || (n == 2 && set.contains(&(nx, ny))) {
                        next.insert((nx, ny));
                    }
                }
            }
        }
        next.into_iter().collect()
    }

    fn pin_generation(config: &mut Config, alive: &[(i32, i32)], w: u32, h: u32, t: u32) {
        for y in 0..h as i32 {
            for x in 0..w as i32 {
                let state = if alive.contains(&(x, y)) {
                    CellState::Alive
                } else {
                    CellState::Dead
                };
                config
                    .known_cells
                    .push(KnownCell::new(x as u32, y as u32, t, state));
            }
        }
    }

    #[test]
    fn world_glider_cycle_matches_catagolue_code() {
        let mut phase: Vec<(i32, i32)> = vec![(1, 0), (2, 1), (0, 2), (1, 2), (2, 2)];
        let mut config = Config::new("B3/S23", 6, 6, 4).with_translations(1, 1);
        for t in 0..4u32 {
            pin_generation(&mut config, &phase, 6, 6, t);
            phase = life_step(&phase);
        }
        let world = World::new(config).unwrap();
        assert_eq!(world.apgcode(0).as_deref(), Some("xs5_153"));
        assert_eq!(world.apgcode(4), world.apgcode(0));
        assert_eq!(world.apgcode(-1), world.apgcode(3));
        assert_eq!(world.cycle_apgcode().as_deref(), Some("xq4_153"));
    }

    #[test]
    fn world_cycle_apgcode_uses_fundamental_period_and_known_cells() {
        // Blinker (period 2) inside a period-4 search world with dx = dy = 0.
        let mut config = Config::new("B3/S23", 4, 4, 4);
        pin_generation(&mut config, &[(0, 1), (1, 1), (2, 1)], 4, 4, 0);
        pin_generation(&mut config, &[(1, 0), (1, 1), (1, 2)], 4, 4, 1);
        pin_generation(&mut config, &[(0, 1), (1, 1), (2, 1)], 4, 4, 2);
        pin_generation(&mut config, &[(1, 0), (1, 1), (1, 2)], 4, 4, 3);
        let world = World::new(config).unwrap();
        assert_eq!(world.cycle_apgcode().as_deref(), Some("xp2_7"));

        // Partial assignments: cycle encoding returns None, single generation works.
        let mut partial_cfg = Config::new("B3/S23", 3, 3, 1);
        partial_cfg
            .known_cells
            .push(KnownCell::new(0, 0, 0, CellState::Alive));
        let partial = World::new(partial_cfg).unwrap();
        assert_eq!(partial.apgcode(0).as_deref(), Some("xs1_1"));
        assert_eq!(partial.cycle_apgcode(), None);

        // Generations rules are not supported.
        let gen_cfg = Config::new("3457/357/5", 3, 3, 1).with_known_cell(KnownCell::new(
            0,
            0,
            0,
            CellState::Alive,
        ));
        let gen_world = World::new(gen_cfg).unwrap();
        assert_eq!(gen_world.apgcode(0), None);
        assert_eq!(gen_world.cycle_apgcode(), None);
    }
}
