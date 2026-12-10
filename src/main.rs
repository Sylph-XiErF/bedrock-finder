//! CLI: scan a seed for a 3x3 (or NxN) bedrock pattern.
//!
//! Pattern syntax: rows separated by '/', characters:
//!   '#' = must be bedrock
//!   '.' = must be air (no bedrock)
//!   '?' = don't care
//!
//! Example: --pattern "#.#/.#./#.#"

mod core;

use core::{BedrockGen, Legacy, Xoro};
use std::time::Instant;

struct Pattern {
    rows: usize,
    cols: usize,
    cells: Vec<Option<bool>>,
}

impl Pattern {
    fn parse(s: &str) -> Result<Self, String> {
        let rows: Vec<&str> = s.split('/').filter(|r| !r.is_empty()).collect();
        if rows.is_empty() {
            return Err("empty pattern".into());
        }
        let cols = rows[0].chars().count();
        if rows.iter().any(|r| r.chars().count() != cols) {
            return Err("pattern rows must all be the same width".into());
        }
        let mut cells = Vec::with_capacity(rows.len() * cols);
        for r in &rows {
            for c in r.chars() {
                match c {
                    '#' => cells.push(Some(true)),
                    '.' | ' ' | '_' => cells.push(Some(false)),
                    '?' | '*' => cells.push(None),
                    other => return Err(format!("bad pattern char {other:?}")),
                }
            }
        }
        Ok(Pattern { rows: rows.len(), cols, cells })
    }

    /// 先查必须为基岩的格子（概率只有 20%，最容易失败），再查必须为空气的，
    /// 这样大多数位置在第一次比较就退出。
    #[inline]
    fn check<G: BedrockGen + ?Sized>(&self, gen: &G, cx: i32, y: i32, cz: i32) -> bool {
        let x0 = cx - (self.cols as i32) / 2;
        let z0 = cz - (self.rows as i32) / 2;
        for r in 0..self.rows {
            for c in 0..self.cols {
                if self.cells[r * self.cols + c] == Some(true)
                    && !gen.is_bedrock(x0 + c as i32, y, z0 + r as i32)
                {
                    return false;
                }
            }
        }
        for r in 0..self.rows {
            for c in 0..self.cols {
                if self.cells[r * self.cols + c] == Some(false)
                    && gen.is_bedrock(x0 + c as i32, y, z0 + r as i32)
                {
                    return false;
                }
            }
        }
        true
    }
}

fn usage() -> ! {
    eprintln!(
        "bedrock-finder {}  (exact worldgen RNG, 1.12 - 26.3)

USAGE:
  bedrock-finder --seed <i64> --from <cx> <cz> --to <cx> <cz> --pattern <P> [options]

OPTIONS:
  --pattern P      rows joined by '/', '#'=bedrock '.'=air '?'=any   (default \"###/###/###\")
  --y <a>..<b>     absolute y range to test (default: generated bedrock levels)
  --limit N        stop after N matches (default 50)
  --threads N      worker threads (default: cpu count)
  --gen xoro|legacy  RNG model (xoro = 1.18-26.3, legacy = 1.12-1.17; default xoro)
  --grid           bedrock grid-run search: n rows of '..#..' + 1 row '.#.#.',
                   prints x, z, n sorted by n desc (x,z = run start)
  --quiet          only print coordinates
  --selftest       verify the generator against a known fingerprint and exit
",
        env!("CARGO_PKG_VERSION")
    );
    std::process::exit(2)
}

fn arg_num<T: std::str::FromStr>(args: &[String], i: &mut usize, name: &str) -> T {
    *i += 1;
    match args.get(*i).and_then(|s| s.parse().ok()) {
        Some(v) => v,
        None => {
            eprintln!("bad value for {name}");
            std::process::exit(2)
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--help" || a == "-h") {
        usage();
    }
    let mut seed: Option<i64> = None;
    let mut from = (i32::MIN, i32::MIN);
    let mut to = (i32::MAX, i32::MAX);
    let mut have_from = false;
    let mut have_to = false;
    let mut pattern = "###/###/###".to_string();
    let mut y_min: Option<i32> = None;
    let mut y_max: Option<i32> = None;
    let mut limit = 50usize;
    let mut threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4);
    let mut rng_kind = "xoro".to_string();
    let mut quiet = false;
    let mut selftest = false;
    let mut grid_mode = false;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--seed" => seed = Some(arg_num(&args, &mut i, "seed")),
            "--from" => {
                from.0 = arg_num(&args, &mut i, "from cx");
                from.1 = arg_num(&args, &mut i, "from cz");
                have_from = true;
            }
            "--to" => {
                to.0 = arg_num(&args, &mut i, "to cx");
                to.1 = arg_num(&args, &mut i, "to cz");
                have_to = true;
            }
            "--pattern" => {
                i += 1;
                pattern = args.get(i).cloned().unwrap_or_else(|| usage());
            }
            "--grid" => {
                grid_mode = true;
            }
            "--y" => {
                i += 1;
                let s = args.get(i).cloned().unwrap_or_else(|| usage());
                let parts: Vec<&str> = s.split("..").collect();
                if parts.len() != 2 {
                    eprintln!("--y expects a..b");
                    std::process::exit(2);
                }
                y_min = parts[0].parse().ok();
                y_max = parts[1].parse().ok();
            }
            "--limit" => limit = arg_num(&args, &mut i, "limit"),
            "--threads" => threads = arg_num::<usize>(&args, &mut i, "threads").max(1),
            "--gen" => {
                i += 1;
                rng_kind = args.get(i).cloned().unwrap_or_else(|| usage());
            }
            "--quiet" => quiet = true,
            "--selftest" => selftest = true,
            other => {
                eprintln!("unknown argument {other}");
                usage();
            }
        }
        i += 1;
    }

    if selftest {
        selftest_run();
        return;
    }

    let seed = match seed {
        Some(s) => s,
        None => {
            eprintln!("--seed is required");
            usage();
        }
    };
    if !have_from || !have_to {
        eprintln!("--from/--to are required");
        usage();
    }
    let pat = std::sync::Arc::new(match Pattern::parse(&pattern) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("bad pattern: {e}");
            std::process::exit(2);
        }
    });
    let gen: Box<dyn BedrockGen + Sync> = match rng_kind.as_str() {
        "legacy" => Box::new(Legacy::new(seed, -64, 5)),
        _ => Box::new(Xoro::new(seed)),
    };
    let y0 = y_min.unwrap_or(gen.min_y());
    let y1 = y_max.unwrap_or(gen.min_y() + gen.levels() - 1);

    if !quiet {
        println!(
            "seed {seed}  chunks x {}..{} z {}..{}  y {}..{}  pattern {}x{}  gen {}",
            from.0, to.0, from.1, to.1, y0, y1, pat.cols, pat.rows, rng_kind
        );
    }

    let t0 = Instant::now();
    let total = (to.0 as i64 - from.0 as i64 + 1).max(0) as u64
        * (to.1 as i64 - from.1 as i64 + 1).max(0) as u64;

    // split the chunk range into bands, one per thread
    let span = (to.1 as i64 - from.1 as i64 + 1).max(1);
    let band = ((span + threads as i64 - 1) / threads.max(1) as i64).max(1);
    let mut handles = Vec::new();
    let found = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    for t in 0..threads {
        let z_start = from.1 as i64 + (t as i64) * band;
        let z_end = (z_start + band - 1).min(to.1 as i64);
        if z_start > to.1 as i64 {
            break;
        }
        let z_start = z_start as i32;
        let z_end = z_end as i32;
        let local = match rng_kind.as_str() {
            "legacy" => Box::new(Legacy::new(seed, -64, 5)) as Box<dyn BedrockGen + Send>,
            _ => Box::new(Xoro::new(seed)) as Box<dyn BedrockGen + Send>,
        };
        let pat_ref = pat.clone();
        let found = found.clone();
        let stop = stop.clone();
        let fx = from.0;
        let tx = to.0;
        let lim = limit;
        let grid = grid_mode;
        handles.push(std::thread::spawn(move || {
            let g = local;
            let mut hits = 0usize;
            for cz in z_start..=z_end {
                for cx in fx..=tx {
                    if stop.load(std::sync::atomic::Ordering::Relaxed) {
                        return;
                    }
                    for y in y0..=y1 {
                        for lz in 0..16i32 {
                            for lx in 0..16i32 {
                                let x = cx * 16 + lx;
                                let z = cz * 16 + lz;
                                if grid {
                                    if let Some(n) = core::grid_run(g.as_ref(), x, y, z) {
                                        // grid 模式：(x, y, z_start, n, cx)
                                        let mut v = found.lock().unwrap();
                                        if v.len() < lim {
                                            v.push((x, y, z, n, cx));
                                            v.sort_by(|a, b| b.3.cmp(&a.3));
                                        } else if v.last().map_or(false, |m| n > m.3) {
                                            v.pop();
                                            v.push((x, y, z, n, cx));
                                            v.sort_by(|a, b| b.3.cmp(&a.3));
                                        }
                                        hits += 1;
                                    }
                                    continue;
                                }
                                if pat_ref.check(g.as_ref(), x, y, z) {
                                    let mut v = found.lock().unwrap();
                                    if v.len() < lim {
                                        v.push((x, y, z, cx, cz));
                                    }
                                    hits += 1;
                                    if v.len() >= lim {
                                        stop.store(true, std::sync::atomic::Ordering::Relaxed);
                                        return;
                                    }
                                }
                            }
                        }
                    }
                }
            }
            let _ = hits;
        }));
    }
    for h in handles {
        let _ = h.join();
    }
    let hits = found.lock().unwrap().clone();
    let dt = t0.elapsed().as_secs_f64();

    if quiet {
        for (x, y, z, a, _) in &hits {
            println!("{x} {y} {z} {a}");
        }
    } else if grid_mode {
        for (x, y, z, n, _) in &hits {
            println!(
                "x {x:>8}  y {y:>4}  z {z:>8}   n = {n:>2}  (chunk {}, {})",
                x / 16,
                z / 16
            );
        }
        println!(
            "\n{} grid run(s) in {:.2}s  ({} chunks, {:.0} chunks/s)",
            hits.len(),
            dt,
            total,
            total as f64 / dt.max(1e-9)
        );
    } else {
        for (x, y, z, cx, cz) in &hits {
            println!("x {x:>8}  y {y:>4}  z {z:>8}   (chunk {cx}, {cz})");
        }
        println!(
            "\n{} match(es) in {:.2}s  ({} chunks, {:.0} chunks/s)",
            hits.len(),
            dt,
            total,
            total as f64 / dt.max(1e-9)
        );
    }
}

fn selftest_run() {
    // Fingerprint captured from dedicated-server worlds (seed 1234567890):
    // 26.3 / 1.21.11 / 1.20.1 / 1.18.2 agree on this 16x16x5 slab.
    let g = Xoro::new(1234567890);
    let mut bits = String::with_capacity(1280);
    for x in -32..-16 {
        for z in -32..-16 {
            for y in -64..-59 {
                bits.push(if g.is_bedrock(x, y, z) { '1' } else { '0' });
            }
        }
    }
    println!("{bits}");
    let l = Legacy::new(1234567890, -64, 5);
    let mut c2 = 0u32;
    for x in -32..-16 {
        for z in -32..-16 {
            for y in -64..-59 {
                if l.is_bedrock(x, y, z) {
                    c2 += 1;
                }
            }
        }
    }
    eprintln!("legacy 16x16x5 bedrock count = {c2}");

    // nether roof fingerprint (Legacy::new_roof, base_y = 127).
    // Reference (Python, seed 1234567890): seed=-6066317337119815422, count=799.
    let r = Legacy::new_roof(1234567890, 127, 5);
    let mut bits_roof = String::new();
    let mut c3 = 0u32;
    for x in -16..0 {
        for z in -16..0 {
            for y in (123..=127).rev() {
                if r.is_bedrock(x, y, z) {
                    bits_roof.push('1');
                    c3 += 1;
                } else {
                    bits_roof.push('0');
                }
            }
        }
    }
    eprintln!(
        "roof seed = {}, roof 16x16x5 count = {c3}",
        r.debug_seed() as i64
    );
    if std::env::var("BF_ROOF_BITS").is_ok() {
        println!("{bits_roof}");
    }

    // xoroshiro roof fingerprint (Xoro::new_roof, base_y = 127).
    // Reference (Python, seed 1234567890): count=742.
    let xr = Xoro::new_roof(1234567890, 127, 5);
    let mut c4 = 0u32;
    for x in -16..0 {
        for z in -16..0 {
            for y in (123..=127).rev() {
                if xr.is_bedrock(x, y, z) {
                    c4 += 1;
                }
            }
        }
    }
    eprintln!("xoro roof 16x16x5 count = {c4} (expect 742)");

    // 1.12 fingerprint: y = 1..4 over the same x/z slab
    let mut bits112 = String::new();
    let mut cache: std::collections::HashMap<(i32, i32), [u8; 256]> =
        std::collections::HashMap::new();
    for x in -32..-16 {
        for z in -32..-16 {
            for y in 1..=4 {
                let key = (x >> 4, z >> 4);
                let bm = cache
                    .entry(key)
                    .or_insert_with(|| core::chunk_bitmap_112(key.0, key.1));
                bits112.push(if core::bitmap_get(bm, x, y, z) { '1' } else { '0' });
            }
        }
    }
    eprintln!("{bits112}");

    // 1.16 - 1.17 fingerprint: same slab, y = 1..4
    let mut bits116 = String::new();
    let mut cache2: std::collections::HashMap<(i32, i32), [u8; 256]> =
        std::collections::HashMap::new();
    for x in -32..-16 {
        for z in -32..-16 {
            for y in 1..=4 {
                let key = (x >> 4, z >> 4);
                let bm = cache2
                    .entry(key)
                    .or_insert_with(|| core::chunk_bitmap_11617(key.0, key.1));
                bits116.push(if core::bitmap_get(bm, x, y, z) { '1' } else { '0' });
            }
        }
    }
    eprintln!("{bits116}");

    // 1.13 fingerprint: 17x17 bitmap with border OR
    let mut bits113 = String::new();
    let mut cache3: std::collections::HashMap<(i32, i32), [u8; 289]> =
        std::collections::HashMap::new();
    for x in -32..-16 {
        for z in -32..-16 {
            for y in 1..=4 {
                let key = (x >> 4, z >> 4);
                let bm = cache3
                    .entry(key)
                    .or_insert_with(|| core::chunk_bitmap_113(key.0, key.1));
                bits113.push(if core::bitmap_get_113(bm, x, y, z) { '1' } else { '0' });
            }
        }
    }
    eprintln!("{bits113}");
}
