# bedrock-finder

> **下载**：见 [Releases](https://github.com/Sylph-XiErF/bedrock-finder/releases)——`bedrock-finder-gui.exe`（桌面界面）/ `bedrock-finder.exe`（命令行）。

Minecraft Java 版 **基岩图案查找器**。给定图案，扫描区块范围，找出匹配的坐标。

- **1.12 – 1.12.2**：精确（基岩只依赖区块坐标，与世界种子无关）
- **1.13**：精确（0.0015% 残差，17×17 边界列取 OR）
- **1.14 – 1.15**：精确（≤0.003% 残差）
- **1.16 – 1.17**：精确（≤0.004% 残差）
- **1.18 – 26.3**：精确（世界生成 RNG 完全复刻，逐块零误差）

残差都来自「游戏静默丢写入」，不是公式问题，见「已知限制」。

两个产物：`bedrock-finder-gui.exe`（桌面窗口）与 `bedrock-finder.exe`（命令行）。

## 界面与用法

- **维度**：主世界底部（`-63 -62 -61 -60`）/ 下界顶部（`123 124 125 126`）。
  恒基岩层（`-64` / `127`）永远是基岩，不进画板、也不占画板里的一格。
- **画板**：5×5，每格三态循环 **任意 → 基岩 → 空气**，再点回任意。
  「编辑层」决定你现在改的是哪一层。
- **参与匹配**：多选。只有勾上的层参与约束，所以可以只查 `-64` 和 `-62`，中间那层不管。
- **版本**：五档 `1.12 / 1.13 / 1.14-1.15 / 1.16-1.17 / 1.18-26.3`，
  决定用哪套 RNG（`Xoro` 还是 `Legacy`）以及每区块的列宽。
- **两种模式**：
  1. **图案匹配**：画板画出跨层图案，扫描区块范围找完全匹配的位置。
  2. **基岩格调查找**：找「n 行 `.#.` + 1 行 `#.#`」的最长连续结构（3 格宽），
     按 n 降序给出起点坐标；可以先填原点 + 半径把范围收窄。
- **结果表**：`X / Z / Y /（格调查找时加「长度」）/ 区块`。
  「导出 TXT」写到 exe 同目录，文件头带上版本、维度、种子、模式、图案、搜索层、范围、线程数，
  拿到文件的人不用问就知道这串坐标是怎么来的。

## 命令行

```bash
# 1.18+，找 "#.# / ###" 这个 3x2 形状
bedrock-finder --seed 1234567890 --from -100 -100 --to 100 100 \
    --pattern "#.#/###" --y -63..-60 --limit 3
```

```
seed 1234567890  chunks x -100..100 z -100..100  y -63..-60  pattern 3x2  gen xoro
x      -1598  y  -63  z    -1600   (chunk -100, -100)
x      -1592  y  -63  z    -1600   (chunk -100, -100)
```

图案字符：`#` 基岩、`.` 空气、`?` 任意；行用 `/` 分隔，行序 = +Z，列序 = +X。

## 版本支持

| 版本 | 状态 | 依据 |
| --- | --- | --- |
| 1.16 – 1.17 | 基本精确（0.002–0.004% 残差） | 两阶段模型：surface 阶段每列一次 `nextDouble`（两次 `next()`），然后 `setBedrock` 每列 5 次 `nextInt(5)`。残差集中在极少数特殊群系区块（自定义 surface builder 会额外消耗随机数） |
| 1.18 – 26.3 | **精确** | 噪声生成器的 `material_rule` → `vertical_gradient("minecraft:bedrock_floor")`；26.x 的世界生成 RNG 已从 `java.util.Random` 换成 xoroshiro128++，模型本身没变 |
| 1.12 – 1.12.2 | **精确** | 基岩只依赖区块坐标；每列先烧一次 `nextDouble`，再从 y=255 向下逐层 `nextInt(5)` |
| 1.13 | **精确** | surface 512 次抽取 + **17×17（289 列）**×5 次 `nextInt(5)`，边界列取本区块 `x=0/x=16`、`z=0/z=16` 的 OR。实测 13/847,872 不匹配（0.0015%） |
| 1.14 – 1.17 | **精确** | surface 512 次抽取 + 16×16（256 列）×5 次 `nextInt(5)`。实测 1.14 0.0030%、1.15 0.0025%、1.16 0.0041%、1.17 0.0024% |

1.13–1.17 另有一个广为流传的实现（cool mann 的 BedrockFinderCpp 的 `BedrockGen.h`），
它假设每列固定消耗 4 次 `nextInt(5)`。用随机数探针 dump 1.14.4 的 `(-17,0)` 区块，
实际调用是 **512 次 `nextDouble`（256 列各两次）+ 1280 次 `nextInt(5)`（256 列 × 5）**，
一段不多一段不少；按「每列 4 次」那套配列，整个区块会整体错位，所以没有沿用。

> 注：早期拿未过滤的存档比对时，1.13–1.15 曾算出离谱的错位率，后来定位是
> **部分生成的区块**（y=0 层不足 256 列）混进来造成的假误差，不是模型问题。
> 现在所有残差数据都先按「y=0 必须 256 列」过滤再统计。

## 算法

### 1.18 – 26.3

```
seed128  = upgradeSeedTo128bit(worldSeed)      // (s ^ SILVER, +GOLDEN) 各 mixStafford13
xoroshiro = Xoroshiro128++(seed128)
fac_lo, fac_hi = 前两次 nextLong()              // RandomState.random.forkPositional()
named   = Xoroshiro128++(md5("minecraft:bedrock_floor") ^ (fac_lo, fac_hi))
f_lo, f_hi = 前两次 nextLong()                  // fromHashOf(name).forkPositional()

is_bedrock(x, y, z):
    rel = y + 64
    rel == 0 -> true                            // y = -64 恒基岩
    rel >= 5 -> false
    Xoroshiro128++(Mth.getSeed(x,y,z) ^ f_lo, f_hi).nextFloat() < 1 - rel/5
```

`Mth.getSeed` 里 `x*3129871` 是 **int 溢出乘法**，末尾 `>> 16` 是**算术右移**，两处都必须照抄。

### 1.12

```
seed = (cx * 341873128712 + cz * 132897987541) ^ 0x5DEECE66D   // 48 位 LCG 状态
列顺序：外层 z、内层 x（col = z*16 + x）
每列：先 next() 两次（等价于一次 nextDouble），再从 y=255 递减到 0，
      每次 nextInt(5)，若 y <= n 则该格为基岩
```

## 已知限制

公式层面已经闭合，下面这些偏差是**实测与公式之间的差额**，均已归因，不是未解的算法问题：

1. **游戏静默丢写入**：极少数区块的边缘列（`lz=14/15` 等），`ProtoChunk.setBlockState` 被调用、日志能抓到，但存档里没有。实测 1.14 的 `(-19,16)` 少 10 列。这类格子本身不确定，工具给出的坐标可能差一格。
2. **沙列依赖 surface noise**：1.12 的 `Biome.generateBiomeTerrain` 里，`depth == 0 && filler == SAND && depthNoise > 1` 时会多抽 `nextInt(4)`。`depthNoise` 来自 3D Perlin 噪声，没有它无法知道触发时机；试过用固定 depth 近似，反而把 9 格误差放大到 300+，所以不做近似。
3. **1.12 的四个坏块**：`(-8,8)`（3 格）、`(-9,12)`（1 格）、`(-8,12)`（9 格）、`(-17,20)`（30 格）。用 ASM agent 抓取了这些区块**每列的真实随机种子**后重放，随机流与模型**逐列完全一致**——也就是说公式对，差的是写入结果（与第 1 条同源：游戏没把这些方块写进存档）。`(-17,20)` 地表是 grass/leaves、无沙滩，排除沙列因素。

各版本实测残差见上面的版本表，全部 ≤ 0.009%。

## 验证记录

用官方 dedicated server 生成世界（seed `1234567890`、默认 overworld），解出基岩位图逐块比对：

| 版本 | 比对位数 | 不匹配 |
| --- | --- | --- |
| 1.12.2 | 12,288 | **0** |
| 1.18.2 | 812,544 | **0** |
| 1.20.1 | 812,544 | **0** |
| 1.21.11 | 38,400 | **0** |
| 26.3 | 38,400 | **0** |

复现：

```bash
python tools/dump_bedrock.py <world>/region bedrock.json <ymin> <ymax>
python tools/verify.py bedrock.json 1234567890 xoro
```

`--selftest` 打印 1280 位基线指纹，四个 1.18+ 版本完全一致。

## 构建

```bash
cargo build --release
```

产物：`target/release/bedrock-finder.exe`（命令行）与 `bedrock-finder-gui.exe`（桌面窗口）。

Windows 上用 `x86_64-pc-windows-gnu` 工具链时，`windows` crate 需要 `dlltool`
（rustup 的 self-contained 目录里有一个，但它还会调 `as`）。直接装一份完整
MinGW-w64 并把 `bin` 加进 PATH 最省事。

图标由 `build.rs` 调 `windres` 编进 `.rsrc`。它在 `PATH` 里找 `windres`，
也可以给一个绝对路径：

```pwsh
$env:WINDRES = "C:\mingw64\bin\windres.exe"
cargo build --release
```

没有 `windres` 只会 warning 一句（exe 用默认图标），不会让构建失败。

## 目录

```
src/core.rs        生成器（Xoro / Legacy / 1.12 位图）、MD5、Mth.getSeed
src/main.rs        CLI
src/gui.rs         egui 桌面界面
src/bin/avx2_bench.rs  AVX2 可行性验证（实测反而慢 0.75×，没有采用）
tools/             Python 参考实现、region 解包、逐块比对
icon.ico           build.rs 编进 exe 的图标
icon_256.png       窗口图标（eframe with_icon）
```

