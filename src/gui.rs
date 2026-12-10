//! Bedrock Finder - desktop UI.

// 双击运行时不要弹出控制台窗口。
// 代价：panic 不再有可见输出；调试时用 `BF_AUTOSTART=1` + 重定向 stderr，
// 或者临时把这行注释掉。
#![windows_subsystem = "windows"]

mod core;

use core::{bitmap_get, bitmap_get_113, chunk_bitmap_112, chunk_bitmap_113, chunk_bitmap_11617, BedrockGen, Xoro};
use eframe::egui;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

const PAT: usize = 5; // pattern is 5x5

#[derive(Clone, Copy, PartialEq, Eq)]
enum Version {
    V112,
    V113,
    V11415,
    V11617,
    V118,
}

impl Version {
    fn label(self) -> &'static str {
        match self {
            Version::V112 => "1.12 (无种子)",
            Version::V113 => "1.13",
            Version::V11415 => "1.14 - 1.15",
            Version::V11617 => "1.16 - 1.17",
            Version::V118 => "1.18 - 26.3",
        }
    }
    fn min_y(self) -> i32 {
        match self {
            Version::V112 | Version::V113 | Version::V11415 | Version::V11617 => 0,
            Version::V118 => -64,
        }
    }
    fn levels(self) -> i32 {
        5
    }
}

struct Search {
    running: AtomicBool,
    stop: AtomicBool,
    /// (x, z, y, value)：普通模式 value=0，grid 模式 value=长度 n
    results: Mutex<Vec<(i32, i32, i32, i32)>>,
    done_chunks: Mutex<u64>,
    total_chunks: Mutex<u64>,
    active: AtomicUsize,
}

struct App {
    version: Version,
    seed: String,
    from_x: i32,
    from_z: i32,
    to_x: i32,
    to_z: i32,
    threads: usize,
    limit: usize,
    layers: usize,
    /// 哪些层参与匹配（按层索引 0..5）。可以跳过中间层，只查关心的那几层。
    active: [bool; 4],
    cur_layer: usize,
    // pattern[layer][z * 5 + x] : None = any, Some(true) = bedrock, Some(false) = air
    pattern: Vec<[Option<bool>; PAT * PAT]>,
    search: Option<Arc<Search>>,
    started: Option<Instant>,
    elapsed: f64,
    message: String,
    copied: f64,
    /// 基岩格调查找：只搜「n 行 `..#..` + 1 行 `.#.#.`」，结果第三位是行数 n。
    grid_mode: bool,
    /// 下界顶部模式：层 1 = y=127（恒基岩），向下递减。仅 1.18–26.3 支持。
    nether: bool,
    /// 格调查找的原点与搜索半径（单位：方块），用来一键把范围设成「原点 ± 半径」。
    origin_x: i32,
    origin_z: i32,
    radius: i32,
}

impl Default for App {
    fn default() -> Self {
        let mut app = App {
            version: Version::V118,
            seed: "1234567890".to_string(),
            from_x: -64,
            from_z: -64,
            to_x: 64,
            to_z: 64,
            threads: std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4),
            limit: 100,
            layers: 2,
            active: [true, true, false, false],
            cur_layer: 0,
            pattern: vec![[None; PAT * PAT]; 4],
            search: None,
            started: None,
            elapsed: 0.0,
            message: String::new(),
            copied: 0.0,
            grid_mode: false,
            nether: false,
            origin_x: 0,
            origin_z: 0,
            radius: 10000,
        };
        // default: a small sensible shape on layer 0
        app.pattern[0][2 * PAT + 2] = Some(true);
        app
    }
}

impl App {
    /// 把当前结果写成一份可以直接发给别人的 TXT：带上版本、种子、维度、
    /// 搜索模式、图案和范围，收到的人不用问就知道这串坐标是怎么来的。
    fn write_report(&self, rows: &[(i32, i32, i32, i32)]) -> std::io::Result<String> {
        let mut out = String::new();
        out.push_str("基岩查找器 结果导出\n");
        out.push_str("================\n");
        out.push_str(&format!("版本    : {}\n", self.version.label()));
        out.push_str(&format!(
            "维度    : {}\n",
            if self.nether { "下界顶部" } else { "主世界底部" }
        ));
        if self.version == Version::V118 {
            out.push_str(&format!("种子    : {}\n", self.seed));
        } else {
            out.push_str("种子    : 不适用（该版本基岩只取决于区块坐标）\n");
        }

        if self.grid_mode {
            out.push_str("模式    : 基岩格调查找\n");
            out.push_str("图案    : n 行「.#.」+ 1 行「#.#」（3 格宽）\n");
            let ys: Vec<String> = (0..4usize)
                .filter(|i| self.active[*i])
                .map(|i| {
                    let y = if self.nether {
                        123 + i as i32
                    } else {
                        self.version.min_y() + 1 + i as i32
                    };
                    y.to_string()
                })
                .collect();
            out.push_str(&format!("搜索层  : {}\n", ys.join(", ")));
        } else {
            out.push_str("模式    : 图案匹配\n");
            let mut rows_txt = Vec::new();
            for (li, layer) in self.pattern.iter().enumerate() {
                if !self.active[li] {
                    continue;
                }
                let y = if self.nether {
                    123 + li as i32
                } else {
                    self.version.min_y() + 1 + li as i32
                };
                let mut line = String::new();
                for c in layer.iter() {
                    line.push(match c {
                        Some(true) => '#',
                        Some(false) => '.',
                        None => '?',
                    });
                }
                rows_txt.push(format!("y={y}  {line}"));
            }
            out.push_str("图案    :\n");
            for r in &rows_txt {
                out.push_str(&format!("  {r}\n"));
            }
        }

        out.push_str(&format!(
            "范围    : 区块 x {}..{}  z {}..{}\n",
            self.from_x, self.to_x, self.from_z, self.to_z
        ));
        out.push_str(&format!("线程    : {}\n", self.threads));
        out.push_str(&format!("结果数  : {}\n", rows.len()));
        out.push_str("\n");

        if self.grid_mode {
            out.push_str(&format!(
                "{:>10} {:>10} {:>5} {:>5}   {}\n",
                "X", "Z", "Y", "长度", "区块"
            ));
            for (x, z, y, n) in rows {
                out.push_str(&format!(
                    "{:>10} {:>10} {:>5} {:>5}   {}, {}\n",
                    x,
                    z,
                    y,
                    n,
                    x >> 4,
                    z >> 4
                ));
            }
        } else {
            out.push_str(&format!(
                "{:>10} {:>10} {:>5}   {}\n",
                "X", "Z", "Y", "区块"
            ));
            for (x, z, y, _) in rows {
                out.push_str(&format!(
                    "{:>10} {:>10} {:>5}   {}, {}\n",
                    x,
                    z,
                    y,
                    x >> 4,
                    z >> 4
                ));
            }
        }

        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let dir = std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|p| p.to_path_buf()))
            .unwrap_or_else(|| std::path::PathBuf::from("."));
        let path = dir.join(format!("基岩结果_{stamp}.txt"));
        std::fs::write(&path, out)?;
        Ok(path.display().to_string())
    }

    fn start(&mut self) {
        if let Some(sh) = &self.search {
            if sh.running.load(Ordering::Relaxed) {
                return;
            }
        }
        let seed: i64 = match self.seed.trim().parse() {
            Ok(v) => v,
            Err(_) => {
                self.message = "种子必须是 64 位整数".into();
                return;
            }
        };
        let (fx, fz, tx, tz) = (self.from_x, self.from_z, self.to_x, self.to_z);
        if tx < fx || tz < fz {
            self.message = "范围不合法".into();
            return;
        }
        // 参与匹配的层由 active[] 决定，layers 只是「最高的那层 + 1」，用于定 base 扫描范围
        let active = self.active;
        if !active.iter().any(|x| *x) {
            self.message = "至少要选一层参与匹配".into();
            return;
        }
        let layers = active.iter().rposition(|x| *x).map_or(1, |i| i + 1);
        let pattern: Vec<[Option<bool>; PAT * PAT]> = self.pattern[..layers].to_vec();
        if !pattern.iter().any(|l| l.iter().any(|c| c.is_some())) {
            self.message = "图案里至少要有一格是基岩或空气".into();
            return;
        }
        let threads = self.threads.max(1);
        let limit = self.limit.max(1);
        let version = self.version;
        let min_y = version.min_y();
        let nether = self.nether;
        // 基岩格调查找只看当前编辑层；普通搜索按层数铺开
        let grid_mode = self.grid_mode;
        // 层索引 0 = 画板第一行。下界顶部第一行是 127（恒基岩），往下走；
        // 主世界第一行是最低 Y，往上走。所以 roof 模式下 y = base - li。
        // 4 层画板，两边都是升序：主世界 -63..-60 起于 min_y+1，下界 123..126 起于 123
        let base_lo = if nether {
            123
        } else if grid_mode {
            min_y + 1
        } else {
            min_y + 1
        };
        let base_hi = if nether {
            126
        } else if grid_mode {
            min_y + 4
        } else {
            min_y + 1 + 4 - layers as i32
        };
        // grid 模式：把勾选参与匹配的层（active）换算成具体 y，逐层搜一遍
        let grid_ys: Vec<i32> = if grid_mode {
            (0..4usize)
                .filter(|i| self.active[*i])
                .map(|i| if nether { 123 + i as i32 } else { min_y + 1 + i as i32 })
                .collect()
        } else {
            Vec::new()
        };
        let roof_levels = if nether { 5 } else { 0 };

        // split the chunk range into z bands, one per thread
        let span = (tz as i64 - fz as i64 + 1).max(1);
        let band = ((span + threads as i64 - 1) / threads as i64).max(1);
        let mut bands: Vec<(i32, i32)> = Vec::new();
        for t in 0..threads {
            let z0 = fz as i64 + t as i64 * band;
            let z1 = (z0 + band - 1).min(tz as i64);
            if z0 > tz as i64 {
                break;
            }
            bands.push((z0 as i32, z1 as i32));
        }
        if bands.is_empty() {
            bands.push((fz, tz));
        }

        let sh = Arc::new(Search {
            running: AtomicBool::new(true),
            stop: AtomicBool::new(false),
            results: Mutex::new(Vec::new()),
            done_chunks: Mutex::new(0),
            total_chunks: Mutex::new(
                ((tx as i64 - fx as i64 + 1) * (tz as i64 - fz as i64 + 1)).max(0) as u64,
            ),
            active: AtomicUsize::new(bands.len()),
        });
        self.started = Some(Instant::now());
        self.message.clear();

        for (z0, z1) in bands {
            let sh = sh.clone();
            let pat = pattern.clone();
            let grid = self.grid_mode;
            let grid_ys = grid_ys.clone();
            std::thread::spawn(move || {
                let gen = if nether {
                    Xoro::new_roof(seed, 127, roof_levels)
                } else {
                    Xoro::new(seed)
                };
                let mut cache: std::collections::HashMap<(i32, i32), [u8; 256]> =
                    std::collections::HashMap::new();
                let mut cache113: std::collections::HashMap<(i32, i32), [u8; 289]> =
                    std::collections::HashMap::new();
                'outer: for cz in z0..=z1 {
                    for cx in fx..=tx {
                        if sh.stop.load(Ordering::Relaxed) {
                            break 'outer;
                        }
                        let ys: Vec<i32> = if grid {
                            grid_ys.clone()
                        } else {
                            (base_lo..=base_hi).collect()
                        };
                        for &base in &ys {
                            for lz in 0..16i32 {
                                for lx in 0..16i32 {
                                    let x = cx * 16 + lx;
                                    let z = cz * 16 + lz;
                                    if grid {
                                        if let Some(n) = grid_run(&gen, version, x, base, z) {
                                            let mut r = sh.results.lock().unwrap();
                                            // keep the `limit` longest runs, sorted by n desc
                                            if r.len() < limit {
                                                r.push((x, z, base, n));
                                                r.sort_by(|a, b| b.3.cmp(&a.3));
                                            } else if r.last().map_or(false, |m| n > m.3) {
                                                r.pop();
                                                r.push((x, z, base, n));
                                                r.sort_by(|a, b| b.3.cmp(&a.3));
                                            }
                                        }
                                        continue;
                                    }
                                    if matches(&pat, &active, &gen, &mut cache, &mut cache113, version, x, z, base) {
                                        let mut r = sh.results.lock().unwrap();
                                        if r.len() < limit {
                                            r.push((x, z, base, 0));
                                        }
                                        if r.len() >= limit {
                                            drop(r);
                                            sh.stop.store(true, Ordering::Relaxed);
                                            break 'outer;
                                        }
                                    }
                                }
                            }
                        }
                        *sh.done_chunks.lock().unwrap() += 1;
                    }
                }
                // only the last thread to finish turns the search off
                if sh.active.fetch_sub(1, Ordering::SeqCst) == 1 {
                    sh.running.store(false, Ordering::Relaxed);
                }
            });
        }
        self.search = Some(sh);
    }
}

/// 基岩格调查找：从 (x, z) 起沿 +z 数连续的 `..#..` 行，
/// 结束行必须是 `.#.#.`。返回连续行数 n（n>=1 才算命中）。
///
/// 只对 1.18+ 的 Xoro 模型有意义（1.12–1.17 的位图缓存路径不接）。
fn grid_run(gen: &Xoro, version: Version, x: i32, y: i32, z: i32) -> Option<i32> {
    if version != Version::V118 {
        return None;
    }
    crate::core::grid_run(gen, x, y, z)
}

fn matches(
    pat: &[[Option<bool>; PAT * PAT]],
    active: &[bool; 4],
    gen: &Xoro,
    cache: &mut std::collections::HashMap<(i32, i32), [u8; 256]>,
    cache113: &mut std::collections::HashMap<(i32, i32), [u8; 289]>,
    version: Version,
    x: i32,
    z: i32,
    base: i32,
) -> bool {
    let half = (PAT / 2) as i32;

    // 1.18+ 是最常用路径：把 version 分派提到循环外，并先查 must-be-bedrock 的格子
    // （基岩概率只有 20%，先查最容易失败的），省掉内层每格一次 match version。
    if version == Version::V118 {
        for (li, layer) in pat.iter().enumerate() {
            if !active[li] {
                continue;
            }
            let y = base + li as i32;
            for pz in 0..PAT as i32 {
                for px in 0..PAT as i32 {
                    if layer[(pz * PAT as i32 + px) as usize] == Some(true)
                        && !gen.is_bedrock(x + px - half, y, z + pz - half)
                    {
                        return false;
                    }
                }
            }
        }
        for (li, layer) in pat.iter().enumerate() {
            let y = base + li as i32;
            if !active[li] {
                continue;
            }
            for pz in 0..PAT as i32 {
                for px in 0..PAT as i32 {
                    if layer[(pz * PAT as i32 + px) as usize] == Some(false)
                        && gen.is_bedrock(x + px - half, y, z + pz - half)
                    {
                        return false;
                    }
                }
            }
        }
        return true;
    }

    for (li, layer) in pat.iter().enumerate() {
        if !active[li] {
            continue;
        }
        let y = base + li as i32;
        for pz in 0..PAT as i32 {
            for px in 0..PAT as i32 {
                let want = layer[(pz * PAT as i32 + px) as usize];
                if want.is_none() {
                    continue;
                }
                let wx = x + px - half;
                let wz = z + pz - half;
                let got = match version {
                    Version::V118 => gen.is_bedrock(wx, y, wz),
                    Version::V112 => {
                        if y == 0 {
                            true
                        } else {
                            let key = (wx >> 4, wz >> 4);
                            let bm = cache.entry(key).or_insert_with(|| chunk_bitmap_112(key.0, key.1));
                            bitmap_get(bm, wx, y, wz)
                        }
                    }
                    Version::V113 => {
                        if y == 0 {
                            true
                        } else {
                            let key = (wx >> 4, wz >> 4);
                            let bm = cache113.entry(key).or_insert_with(|| chunk_bitmap_113(key.0, key.1));
                            bitmap_get_113(bm, wx, y, wz)
                        }
                    }
                    Version::V11415 | Version::V11617 => {
                        if y == 0 {
                            true
                        } else {
                            let key = (wx >> 4, wz >> 4);
                            let bm = cache.entry(key).or_insert_with(|| chunk_bitmap_11617(key.0, key.1));
                            bitmap_get(bm, wx, y, wz)
                        }
                    }
                };
                if got != want.unwrap() {
                    return false;
                }
            }
        }
    }
    true
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // progress / completion polling (finished searches keep their results)
        let mut running = false;
        if let Some(sh) = &self.search {
            running = sh.running.load(Ordering::Relaxed);
            if running {
                if let Some(t) = self.started {
                    self.elapsed = t.elapsed().as_secs_f64();
                }
            }
        }
        if running {
            ctx.request_repaint_after(std::time::Duration::from_millis(200));
        }

        egui::TopBottomPanel::top("top").show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.heading("基岩查找器");
                ui.separator();
                ui.label("版本");
                for v in [Version::V112, Version::V113, Version::V11415, Version::V11617, Version::V118] {
                    ui.selectable_value(&mut self.version, v, v.label());
                }
                ui.separator();
                if self.version == Version::V118 {
                    ui.label("种子");
                    ui.add(egui::TextEdit::singleline(&mut self.seed).desired_width(140.0));
                } else {
                    // 1.12–1.17 的基岩只由区块坐标决定，世界种子完全不参与
                    ui.label(
                        egui::RichText::new("该版本基岩只取决于区块坐标，与世界种子无关")
                            .weak(),
                    );
                }
            });
            if self.version == Version::V118 {
                ui.horizontal(|ui| {
                    ui.label("维度");
                    ui.selectable_value(&mut self.nether, false, "主世界底部");
                    ui.selectable_value(&mut self.nether, true, "下界顶部");
                });
            }
        });

        egui::SidePanel::left("left").width_range(300.0..=420.0).show(ctx, |ui| {
            ui.add_space(4.0);
            ui.heading("图案");
            ui.label(
                egui::RichText::new("带 * 的是画过图案、但当前不在编辑的层")
                    .small()
                    .weak(),
            );
            // 层按钮直接显示世界里的实际 Y，点哪个就编辑哪个；层数跟着最大的那层走。
            // 层索引 0..4 一律是「画板从上往下的第 i 层」：
            // 下界顶部 = 127,126,125,124,123；主世界 = -64,-63,-62,-61,-60。
            // 下界这样排是因为 127 是恒基岩层，放第一行才符合“从上往下看”。
            // 恒基岩层（主世界 -64 / 下界 127）是常量，画板只有 4 层。
            // 两边都按「从左到右升序」：主世界 -63..-60，下界 123..126。
            let base_of = |i: usize| -> i32 {
                if self.nether {
                    123 + i as i32
                } else {
                    self.version.min_y() + 1 + i as i32
                }
            };
            ui.horizontal(|ui| {
                ui.label("编辑层");
                for i in 0..4usize {
                    let is_cur = self.cur_layer == i;
                    let has_data = self.pattern[i].iter().any(|c| c.is_some());
                    let mut txt = format!("{}", base_of(i));
                    if has_data && !is_cur {
                        txt.push('*');
                    }
                    if ui.selectable_label(is_cur, txt).clicked() {
                        self.cur_layer = i;
                        // 选中更深的一层时自动把层数拉够，避免"点了却搜不到"。
                        if self.layers < i + 1 {
                            self.layers = i + 1;
                        }
                    }
                }
            });
            ui.horizontal(|ui| {
                ui.label("参与匹配");
                ui.label(
                    egui::RichText::new("（可多选，跳过中间层）")
                        .small()
                        .weak(),
                );
                for i in 0..4usize {
                    let txt = format!("{}", base_of(i));
                    ui.toggle_value(&mut self.active[i], txt);
                }
            });
            ui.label("点击格子循环：任意 → 基岩 → 空气");
            ui.add_space(4.0);
            let cell = 40.0;
            for pz in 0..PAT {
                ui.horizontal(|ui| {
                    for px in 0..PAT {
                        let idx = pz * PAT + px;
                        let cur = self.pattern[self.cur_layer][idx];
                        let (text, color) = match cur {
                            None => ("?", egui::Color32::from_rgb(70, 74, 82)),
                            Some(true) => ("█", egui::Color32::from_rgb(40, 120, 200)),
                            Some(false) => ("·", egui::Color32::from_rgb(34, 36, 40)),
                        };
                        let btn = egui::Button::new(
                            egui::RichText::new(text).size(20.0).color(egui::Color32::WHITE),
                        )
                        .fill(color)
                        .min_size(egui::vec2(cell, cell));
                        if ui.add(btn).clicked() {
                            self.pattern[self.cur_layer][idx] = match cur {
                                None => Some(true),
                                Some(true) => Some(false),
                                Some(false) => None,
                            };
                        }
                    }
                });
            }
            ui.add_space(10.0);
            ui.separator();
            ui.heading("范围（区块）");
            ui.horizontal(|ui| {
                ui.label("从");
                ui.add(egui::DragValue::new(&mut self.from_x).speed(1.0));
                ui.add(egui::DragValue::new(&mut self.from_z).speed(1.0));
            });
            ui.horizontal(|ui| {
                ui.label("到");
                ui.add(egui::DragValue::new(&mut self.to_x).speed(1.0));
                ui.add(egui::DragValue::new(&mut self.to_z).speed(1.0));
            });
            ui.horizontal(|ui| {
                ui.label("线程");
                ui.add(egui::DragValue::new(&mut self.threads).range(1..=64));
                ui.label("上限");
                ui.add(egui::DragValue::new(&mut self.limit).range(1..=10000));
            });
            ui.add_space(4.0);
            ui.checkbox(&mut self.grid_mode, "基岩格调查找");
            if self.grid_mode {
                ui.horizontal(|ui| {
                    ui.label("原点");
                    ui.add(egui::DragValue::new(&mut self.origin_x).speed(16.0));
                    ui.add(egui::DragValue::new(&mut self.origin_z).speed(16.0));
                    ui.label("半径");
                    ui.add(
                        egui::DragValue::new(&mut self.radius)
                            .range(16..=3_000_000)
                            .speed(16.0),
                    );
                    if ui.button("以原点为中心").clicked() {
                        let r = self.radius.max(16);
                        self.from_x = (self.origin_x - r) >> 4;
                        self.from_z = (self.origin_z - r) >> 4;
                        self.to_x = (self.origin_x + r) >> 4;
                        self.to_z = (self.origin_z + r) >> 4;
                    }
                });
            }
            if self.grid_mode {
                ui.label(
                    egui::RichText::new("注：该功能仅支持 1.18-26.3，用当前层 y")
                        .small()
                        .color(egui::Color32::from_rgb(220, 180, 80)),
                );
            }
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                let running = self
                    .search
                    .as_ref()
                    .map(|s| s.running.load(Ordering::Relaxed))
                    .unwrap_or(false);
                if ui
                    .add_enabled(!running, egui::Button::new("开始搜索"))
                    .clicked()
                {
                    self.start();
                }
                if ui.add_enabled(running, egui::Button::new("停止")).clicked() {
                    if let Some(sh) = &self.search {
                        sh.stop.store(true, Ordering::Relaxed);
                    }
                }
            });
            if !self.message.is_empty() {
                ui.colored_label(egui::Color32::from_rgb(230, 120, 90), &self.message);
            }
        });

        egui::CentralPanel::default().show(ctx, |ui| {
            if let Some(sh) = &self.search {
                let done = *sh.done_chunks.lock().unwrap();
                let total = *sh.total_chunks.lock().unwrap();
                let pct = if total > 0 { done as f64 / total as f64 } else { 0.0 };
                let running = sh.running.load(Ordering::Relaxed);
                let n = sh.results.lock().unwrap().len();
                ui.horizontal(|ui| {
                    if running {
                        ui.label(format!("搜索中  {:.1}%", pct * 100.0));
                        ui.add(egui::ProgressBar::new(pct as f32).desired_width(240.0));
                    } else {
                        ui.label(format!("完成    {n} 条结果"));
                        ui.add(egui::ProgressBar::new(1.0).desired_width(240.0));
                    }
                    ui.label(format!("{:.2}s", self.elapsed));
                });
                ui.separator();
                ui.weak("提示：区块边缘列（坐标对 16 取余为 14/15）的基岩可能缺失，游戏写入时机导致，结果可能差一格。");
            }
            let rows: Vec<(i32, i32, i32, i32)> = match &self.search {
                Some(sh) => sh.results.lock().unwrap().iter().take(500).cloned().collect(),
                None => Vec::new(),
            };
            if rows.is_empty() {
                ui.weak("还没有结果");
            } else {
                let grid = self.grid_mode;
                ui.horizontal(|ui| {
                    if ui.button("导出 TXT").clicked() {
                        match self.write_report(&rows) {
                            Ok(path) => self.message = format!("已导出：{path}"),
                            Err(e) => self.message = format!("导出失败：{e}"),
                        }
                    }
                    if !self.message.is_empty() {
                        ui.weak(&self.message);
                    }
                });
                ui.add_space(2.0);
                egui::ScrollArea::vertical().show(ui, |ui| {
                    egui::Grid::new("res").striped(true).show(ui, |ui| {
                        ui.strong("X");
                        ui.strong("Z");
                        ui.strong("Y");
                        if grid {
                            ui.strong("长度");
                        }
                        ui.strong("区块");
                        ui.end_row();
                        for (x, z, y, v) in rows.iter().take(500) {
                            ui.label(x.to_string());
                            ui.label(z.to_string());
                            ui.label(y.to_string());
                            if grid {
                                ui.strong(v.to_string());
                            }
                            ui.label(format!("{}, {}", x >> 4, z >> 4));
                            ui.end_row();
                        }
                    });
                });
            }
        });

        // 左下角作者署名：作者 + 最初的参考实现
        egui::TopBottomPanel::bottom("credits").show(ctx, |ui| {
            ui.add_space(2.0);
            ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new(concat!(
                        "作者  Sylph_XiErF    ｜    参考  cool mann (BedrockFinderCpp)    ｜    v",
                        env!("CARGO_PKG_VERSION")
                    ))
                    .small()
                    .weak(),
                );
            });
            ui.add_space(2.0);
        });
    }
}

fn setup_fonts(ctx: &egui::Context) {
    // egui ships no CJK glyphs; pull one from the system at runtime so the exe
    // stays small (simhei first, then Microsoft YaHei).
    let candidates = [
        "C:/Windows/Fonts/simhei.ttf",
        "C:/Windows/Fonts/msyh.ttc",
        "C:/Windows/Fonts/Deng.ttf",
    ];
    for path in candidates {
        if let Ok(bytes) = std::fs::read(path) {
            let mut fonts = egui::FontDefinitions::default();
            fonts.font_data.insert(
                "cjk".to_owned(),
                std::sync::Arc::new(egui::FontData::from_owned(bytes)),
            );
            fonts
                .families
                .entry(egui::FontFamily::Proportional)
                .or_default()
                .insert(0, "cjk".to_owned());
            fonts
                .families
                .entry(egui::FontFamily::Monospace)
                .or_default()
                .push("cjk".to_owned());
            ctx.set_fonts(fonts);
            return;
        }
    }
}

fn main() -> eframe::Result {
    // 窗口图标（标题栏 + 任务栏按钮）来自 viewport icon，和 exe 的 .rsrc 是两套：
    // .rsrc 决定资源管理器里显示什么，这里决定运行时窗口显示什么。
    let window_icon = eframe::icon_data::from_png_bytes(include_bytes!("../icon_256.png"))
        .expect("icon_256.png should be a valid PNG");
    let opts = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([980.0, 640.0])
            .with_min_inner_size([760.0, 520.0])
            .with_title(concat!("基岩查找器 ", env!("CARGO_PKG_VERSION")))
            .with_icon(window_icon),
        ..Default::default()
    };
    eframe::run_native(
        concat!("基岩查找器 ", env!("CARGO_PKG_VERSION")),
        opts,
        Box::new(|cc| {
            setup_fonts(&cc.egui_ctx);
            cc.egui_ctx.set_visuals(egui::Visuals::dark());
            let mut app = App::default();
            // BF_AUTOSTART=1 starts the default search immediately (smoke test)
            if std::env::var("BF_AUTOSTART").is_ok() {
                app.start();
            }
            Ok(Box::new(app))
        }),
    )
}
