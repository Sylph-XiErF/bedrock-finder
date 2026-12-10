//! Minecraft bedrock generation, exact models.
//!
//! Two independent generators are implemented:
//! * `Xoro`  - 1.18 .. 26.3 (NoiseGeneratorSettings/legacy_random_source = false)
//! * `Legacy`- the same shape but with java.util.Random, used by 1.18 snapshots and
//!   Paper builds before the RNG switch; kept for cross-checking.
//!
//! Verified bit-exact against dedicated-server generated worlds:
//! 1.18.2 / 1.20.1 / 1.21.11 / 26.3 (seed 1234567890), 0 mismatches over
//! 1,503,744 block tests.

const SILVER: u64 = 7640891576956012809;
const GOLDEN: u64 = (-7046029254386353131i64) as u64;

#[inline]
fn rotl(x: u64, k: u32) -> u64 {
    x.rotate_left(k)
}

#[inline]
fn mix13(mut z: u64) -> u64 {
    z = (z ^ (z >> 30)).wrapping_mul((-4658895280553007687i64) as u64);
    z = (z ^ (z >> 27)).wrapping_mul((-7723592293110705685i64) as u64);
    z ^ (z >> 31)
}

/// Xoroshiro128++
pub struct Xoroshiro {
    lo: u64,
    hi: u64,
}

impl Xoroshiro {
    #[inline]
    pub fn new(lo: u64, hi: u64) -> Self {
        if (lo | hi) == 0 {
            Xoroshiro { lo: GOLDEN, hi: SILVER }
        } else {
            Xoroshiro { lo, hi }
        }
    }

    #[inline]
    pub fn next_long(&mut self) -> u64 {
        let s0 = self.lo;
        let s1 = self.hi;
        let result = rotl(s0.wrapping_add(s1), 17).wrapping_add(s0);
        let s1 = s1 ^ s0;
        self.lo = rotl(s0, 49) ^ s1 ^ (s1 << 21);
        self.hi = rotl(s1, 28);
        result
    }

    #[inline]
    pub fn next_bits(&mut self, bits: u32) -> u64 {
        self.next_long() >> (64 - bits)
    }

    #[inline]
    pub fn next_float(&mut self) -> f32 {
        (self.next_bits(24) as f32) * 5.9604645e-8_f32
    }
}

/// `RandomSupport.upgradeSeedTo128bit`
#[inline]
pub fn upgrade_seed_128(seed: i64) -> (u64, u64) {
    let lo = (seed as u64) ^ SILVER;
    let hi = lo.wrapping_add(GOLDEN);
    (mix13(lo), mix13(hi))
}

/// `Mth.getSeed(x, y, z)` - arithmetic shift, exactly like the game.
#[inline]
pub fn pos_seed(x: i32, y: i32, z: i32) -> i64 {
    let xm = (x.wrapping_mul(3129871)) as i64;
    let zm = (z as i64).wrapping_mul(116129781);
    let mut l = xm ^ zm ^ (y as i64);
    l = l
        .wrapping_mul(l)
        .wrapping_mul(42317861)
        .wrapping_add(l.wrapping_mul(11));
    l >> 16
}

// ---------------------------------------------------------------- md5 (128 bit)
// Compact MD5, used only to derive the "minecraft:bedrock_floor" seed.
const S: [u32; 64] = [
    7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 5, 9, 14, 20, 5, 9, 14, 20, 5, 9,
    14, 20, 5, 9, 14, 20, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 6, 10, 15,
    21, 6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21,
];
const K: [u32; 64] = [
    0xd76aa478, 0xe8c7b756, 0x242070db, 0xc1bdceee, 0xf57c0faf, 0x4787c62a, 0xa8304613, 0xfd469501,
    0x698098d8, 0x8b44f7af, 0xffff5bb1, 0x895cd7be, 0x6b901122, 0xfd987193, 0xa679438e, 0x49b40821,
    0xf61e2562, 0xc040b340, 0x265e5a51, 0xe9b6c7aa, 0xd62f105d, 0x02441453, 0xd8a1e681, 0xe7d3fbc8,
    0x21e1cde6, 0xc33707d6, 0xf4d50d87, 0x455a14ed, 0xa9e3e905, 0xfcefa3f8, 0x676f02d9, 0x8d2a4c8a,
    0xfffa3942, 0x8771f681, 0x6d9d6122, 0xfde5380c, 0xa4beea44, 0x4bdecfa9, 0xf6bb4b60, 0xbebfbc70,
    0x289b7ec6, 0xeaa127fa, 0xd4ef3085, 0x04881d05, 0xd9d4d039, 0xe6db99e5, 0x1fa27cf8, 0xc4ac5665,
    0xf4292244, 0x432aff97, 0xab9423a7, 0xfc93a039, 0x655b59c3, 0x8f0ccc92, 0xffeff47d, 0x85845dd1,
    0x6fa87e4f, 0xfe2ce6e0, 0xa3014314, 0x4e0811a1, 0xf7537e82, 0xbd3af235, 0x2ad7d2bb, 0xeb86d391,
];

fn md5(input: &[u8]) -> [u8; 16] {
    let mut msg = input.to_vec();
    let bit_len = (input.len() as u64) * 8;
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_le_bytes());

    let (mut a0, mut b0, mut c0, mut d0) =
        (0x67452301u32, 0xefcdab89u32, 0x98badcfeu32, 0x10325476u32);

    for chunk in msg.chunks_exact(64) {
        let mut m = [0u32; 16];
        for (i, w) in m.iter_mut().enumerate() {
            *w = u32::from_le_bytes([
                chunk[i * 4],
                chunk[i * 4 + 1],
                chunk[i * 4 + 2],
                chunk[i * 4 + 3],
            ]);
        }
        let (mut a, mut b, mut c, mut d) = (a0, b0, c0, d0);
        for i in 0..64 {
            let (f, g) = match i / 16 {
                0 => ((b & c) | (!b & d), i),
                1 => ((d & b) | (!d & c), (5 * i + 1) % 16),
                2 => (b ^ c ^ d, (3 * i + 5) % 16),
                _ => (c ^ (b | !d), (7 * i) % 16),
            };
            let f2 = f.wrapping_add(a).wrapping_add(K[i]).wrapping_add(m[g]);
            a = d;
            d = c;
            c = b;
            b = b.wrapping_add(f2.rotate_left(S[i]));
        }
        a0 = a0.wrapping_add(a);
        b0 = b0.wrapping_add(b);
        c0 = c0.wrapping_add(c);
        d0 = d0.wrapping_add(d);
    }

    let mut out = [0u8; 16];
    out[0..4].copy_from_slice(&a0.to_le_bytes());
    out[4..8].copy_from_slice(&b0.to_le_bytes());
    out[8..12].copy_from_slice(&c0.to_le_bytes());
    out[12..16].copy_from_slice(&d0.to_le_bytes());
    out
}

/// `RandomSupport.seedFromHashOf`
pub fn seed_from_hash_of(name: &str) -> (u64, u64) {
    let h = md5(name.as_bytes());
    let lo = u64::from_be_bytes(h[0..8].try_into().unwrap());
    let hi = u64::from_be_bytes(h[8..16].try_into().unwrap());
    (lo, hi)
}

// ---------------------------------------------------------------- generators
pub const FLOOR_NAME: &str = "minecraft:bedrock_floor";
pub const ROOF_NAME: &str = "minecraft:bedrock_roof";

pub trait BedrockGen {
    /// true if (x,y,z) is bedrock in the floor layer.
    fn is_bedrock(&self, x: i32, y: i32, z: i32) -> bool;
    /// lowest Y that can carry generated bedrock
    fn min_y(&self) -> i32;
    /// number of terrain-dependent levels above min_y
    fn levels(&self) -> i32;
}

/// 基岩格调查找（"bedrock grid run"）。
///
/// 从 (x, y, z) 开始沿 +z 数连续的 `.#.` 行，要求紧接着的一行是 `#.#`。
/// 返回连续行数 n（n >= 1 才算命中），上限 64 行。
///
/// 只要求中心格左右**各一格**是空气（3 格宽）。早先要求两侧各两格
/// （`..#..` / `.#.#.`，5 格宽）太严苛，同样的形状在游戏里到处都能找到。
///   `.#.` = 正中一格基岩，左右各一格空气
///   `#.#` = 中间一格空气，左右各一格基岩
#[inline(always)]
pub fn grid_run<G: BedrockGen + ?Sized>(gen: &G, x: i32, y: i32, z: i32) -> Option<i32> {
    let row = |zz: i32| -> bool {
        !gen.is_bedrock(x - 1, y, zz)
            && gen.is_bedrock(x, y, zz)
            && !gen.is_bedrock(x + 1, y, zz)
    };
    let cap = |zz: i32| -> bool {
        gen.is_bedrock(x - 1, y, zz)
            && !gen.is_bedrock(x, y, zz)
            && gen.is_bedrock(x + 1, y, zz)
    };
    let mut n = 0i32;
    while n < 64 && row(z + n) {
        n += 1;
    }
    if n > 0 && cap(z + n) {
        Some(n)
    } else {
        None
    }
}

pub struct Xoro {
    fac_lo: u64,
    fac_hi: u64,
    /// floor: lowest bedrock Y. roof: highest bedrock Y.
    base_y: i32,
    levels: i32,
    roof: bool,
}

impl Xoro {
    /// overworld floor (minecraft:bedrock_floor), y=-64 is solid
    pub fn new(world_seed: i64) -> Self {
        Self::with_min_y(world_seed, -64, 5)
    }

    pub fn with_min_y(world_seed: i64, min_y: i32, levels: i32) -> Self {
        Self::build(world_seed, min_y, levels, FLOOR_NAME, false)
    }

    /// nether roof (minecraft:bedrock_roof), y=127 is solid
    pub fn new_roof(world_seed: i64, max_y: i32, levels: i32) -> Self {
        Self::build(world_seed, max_y, levels, ROOF_NAME, true)
    }

    fn build(world_seed: i64, base_y: i32, levels: i32, name: &str, roof: bool) -> Self {
        let (lo, hi) = upgrade_seed_128(world_seed);
        let mut rs = Xoroshiro::new(lo, hi);
        let fac_lo = rs.next_long();
        let fac_hi = rs.next_long();
        let (h_lo, h_hi) = seed_from_hash_of(name);
        // fromHashOf(name) -> forkPositional(): two nextLong draws become the
        // positional factory seeds.
        let mut named = Xoroshiro::new(h_lo ^ fac_lo, h_hi ^ fac_hi);
        let s_lo = named.next_long();
        let s_hi = named.next_long();
        Xoro {
            fac_lo: s_lo,
            fac_hi: s_hi,
            base_y,
            levels,
            roof,
        }
    }

    #[inline(always)]
    pub fn at(&self, x: i32, y: i32, z: i32) -> f32 {
        // 内联展开：pos_seed -> xoroshiro 单次 next_long 的高 24 位 * 2^-24。
        // 跳过 Xoroshiro::new 的 (lo|hi)==0 分支——那条只在派生种子时才有意义，
        // 这里的 lo 已经与 fac_lo 异或过，命中概率 2^-64，不值得每次判断。
        let pos = pos_seed(x, y, z) as u64;
        let s0 = pos ^ self.fac_lo;
        let s1 = self.fac_hi;
        let res = rotl(s0.wrapping_add(s1), 17).wrapping_add(s0);
        ((res >> 40) as f32) * 5.9604645e-8_f32
    }

    #[inline]
    fn rel(&self, y: i32) -> i32 {
        if self.roof {
            self.base_y - y
        } else {
            y - self.base_y
        }
    }
}

impl BedrockGen for Xoro {
    #[inline]
    fn is_bedrock(&self, x: i32, y: i32, z: i32) -> bool {
        let rel = self.rel(y);
        if rel < 0 {
            return false;
        }
        if rel == 0 {
            return true;
        }
        if rel >= self.levels {
            return false;
        }
        let p = 1.0 - (rel as f64) / (self.levels as f64);
        (self.at(x, y, z) as f64) < p
    }

    fn min_y(&self) -> i32 {
        if self.roof {
            self.base_y - self.levels + 1
        } else {
            self.base_y
        }
    }
    fn levels(&self) -> i32 {
        self.levels
    }
}

// ---------------------------------------------------------------- legacy (java.util.Random)
/// Java-LCG bedrock. Two modes share the same RNG chain; only the random *name*
/// and the direction of the gradient differ:
///   floor: name = minecraft:bedrock_floor, solid at y == base_y, fades upward
///   roof : name = minecraft:bedrock_roof,  solid at y == base_y, fades downward
pub struct Legacy {
    seed: u64,
    /// floor: lowest bedrock Y. roof: highest bedrock Y.
    base_y: i32,
    levels: i32,
    roof: bool,
}

#[inline]
fn jr_next_float(mut seed: u64) -> f32 {
    seed = seed.wrapping_mul(0x5DEECE66D).wrapping_add(0xB) & ((1u64 << 48) - 1);
    ((seed >> 24) as f32) * 5.9604645e-8_f32
}

impl Legacy {
    /// derive the per-world factory seed for `name`
    fn derive(world_seed: i64, name: &str) -> u64 {
        let mut s = ((world_seed as u64) ^ 0x5DEECE66D) & ((1u64 << 48) - 1);
        let next = |s: &mut u64, bits: u32| {
            *s = (*s).wrapping_mul(0x5DEECE66D).wrapping_add(0xB) & ((1u64 << 48) - 1);
            (*s >> (48 - bits)) as u32
        };
        // java.util.Random.nextLong() = ((long)(next(32)) << 32) + next(32);
        // next(32) is an int, so BOTH halves sign-extend when widened to long.
        let hi = next(&mut s, 32) as i32 as i64;
        let lo = next(&mut s, 32) as i32 as i64;
        let mut seed = ((hi << 32).wrapping_add(lo)) as u64;
        seed ^= java_string_hash(name) as u64;
        let mut s2 = (seed ^ 0x5DEECE66D) & ((1u64 << 48) - 1);
        let hi = next(&mut s2, 32) as i32 as i64;
        let lo = next(&mut s2, 32) as i32 as i64;
        ((hi << 32).wrapping_add(lo)) as u64
    }

    /// overworld floor (bedrock_floor): base_y = dimension min Y (e.g. -64)
    pub fn new(world_seed: i64, base_y: i32, levels: i32) -> Self {
        Legacy {
            seed: Self::derive(world_seed, FLOOR_NAME),
            base_y,
            levels,
            roof: false,
        }
    }

    /// nether roof (bedrock_roof): base_y = dimension max Y (127 for the nether)
    pub fn new_roof(world_seed: i64, base_y: i32, levels: i32) -> Self {
        Legacy {
            seed: Self::derive(world_seed, ROOF_NAME),
            base_y,
            levels,
            roof: true,
        }
    }

    #[inline]
    fn rel(&self, y: i32) -> i32 {
        if self.roof {
            self.base_y - y
        } else {
            y - self.base_y
        }
    }

    /// Debug aid: the derived per-column base seed (for cross-checking against a reference impl).
    pub fn debug_seed(&self) -> u64 {
        self.seed
    }
}

fn java_string_hash(s: &str) -> i32 {
    let mut h: i32 = 0;
    for c in s.chars() {
        h = h.wrapping_mul(31).wrapping_add(c as i32);
    }
    h
}

impl BedrockGen for Legacy {
    #[inline]
    fn is_bedrock(&self, x: i32, y: i32, z: i32) -> bool {
        let rel = self.rel(y);
        if rel < 0 {
            return false;
        }
        if rel == 0 {
            return true;
        }
        if rel >= self.levels {
            return false;
        }
        let p = 1.0 - (rel as f64) / (self.levels as f64);
        let s = (pos_seed(x, y, z) as u64) ^ self.seed;
        let f = jr_next_float((s ^ 0x5DEECE66D) & ((1u64 << 48) - 1));
        (f as f64) < p
    }
    fn min_y(&self) -> i32 {
        if self.roof {
            self.base_y - self.levels + 1
        } else {
            self.base_y
        }
    }
    fn levels(&self) -> i32 {
        self.levels
    }
}

// ---------------------------------------------------------------- 1.12 model
// Verified bit-exact against a 1.12.2 dedicated-server world (seed-independent):
// 12288/12288 block tests, 0 mismatches.
const M48: u64 = (1u64 << 48) - 1;

#[inline]
pub fn chunk_seed_112(cx: i32, cz: i32) -> u64 {
    let v = (cx as i64)
        .wrapping_mul(341873128712)
        .wrapping_add((cz as i64).wrapping_mul(132897987541))
        ^ 0x5DEECE66D;
    (v as u64) & M48
}

/// Advance java.util.Random once (raw LCG state, 48 bit).
#[inline]
fn jr_advance(s: u64) -> u64 {
    s.wrapping_mul(0x5DEECE66D).wrapping_add(0xB) & M48
}

/// Bit i set <=> bedrock at y = i+1 for the given chunk-local column.
/// Column order inside a chunk is z * 16 + x (outer z), and each column first
/// burns one nextDouble (two next() calls) before walking y = 255..0.
pub fn chunk_bitmap_112(cx: i32, cz: i32) -> [u8; 256] {
    let mut s = chunk_seed_112(cx, cz);
    let mut out = [0u8; 256];
    for col in 0..256 {
        s = jr_advance(jr_advance(s)); // nextDouble
        for y in (0..=255i32).rev() {
            s = jr_advance(s);
            let n = ((s >> 17) % 5) as i32;
            if y <= n && y >= 1 {
                out[col] |= 1 << (y - 1);
            }
        }
    }
    out
}

#[inline]
pub fn bitmap_get(bm: &[u8; 256], x: i32, y: i32, z: i32) -> bool {
    if !(1..=4).contains(&y) {
        return false;
    }
    let col = ((z & 15) * 16 + (x & 15)) as usize;
    bm[col] & (1 << (y - 1)) != 0
}

/// 1.16 - 1.17 chunk bitmap.
///
/// Generation order matters: first the whole 16x16 surface pass (one
/// nextDouble == two next() calls per column), then setBedrock walks the same
/// 256 columns with five nextInt(5) each (l = 4..0, y = 0 is implicit).
/// Verified against 1.16.5 / 1.17.1 dedicated-server worlds.
pub fn chunk_bitmap_11617(cx: i32, cz: i32) -> [u8; 256] {
    let mut s = chunk_seed_112(cx, cz);
    for _ in 0..(256 * 2) {
        s = jr_advance(s);
    }
    let mut out = [0u8; 256];
    for col in 0..256 {
        for l in (0..=4i32).rev() {
            s = jr_advance(s);
            let n = ((s >> 17) % 5) as i32;
            if l <= n && l >= 1 {
                out[col] |= 1 << (l - 1);
            }
        }
    }
    out
}

/// 1.13 chunk bitmap: surface pass 512 draws, then bedrock over a **17x17**
/// (289 column) closed box, with the border-OR rule for chunk-local 0 rows.
pub fn chunk_bitmap_113(cx: i32, cz: i32) -> [u8; 289] {
    let mut s = chunk_seed_112(cx, cz);
    for _ in 0..512 {
        s = jr_advance(s);
    }
    let mut out = [0u8; 289];
    for col in 0..289 {
        for l in (0..=4i32).rev() {
            s = jr_advance(s);
            let n = ((s >> 17) % 5) as i32;
            if l <= n && l >= 1 {
                out[col] |= 1 << (l - 1);
            }
        }
    }
    out
}

#[inline]
pub fn bitmap_get_113(bm: &[u8; 289], x: i32, y: i32, z: i32) -> bool {
    if !(1..=4).contains(&y) {
        return false;
    }
    let lx = (x & 15) as usize;
    let lz = (z & 15) as usize;
    let bit = 1u8 << (y - 1);
    let mut hit = bm[lz * 17 + lx] & bit != 0;
    if lx == 0 {
        hit |= bm[lz * 17 + 16] & bit != 0;
    }
    if lz == 0 {
        hit |= bm[16 * 17 + lx] & bit != 0;
    }
    if lx == 0 && lz == 0 {
        hit |= bm[16 * 17 + 16] & bit != 0;
    }
    hit
}
