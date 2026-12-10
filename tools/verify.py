"""
Verify the exact bedrock model of `tools/bedrock_core.py` against a world that a
real dedicated server generated.

  python verify.py <dump.json> <world_seed> [xoro|legacy]

Produces / consumes the JSON written by `dump_bedrock.py`:

  python dump_bedrock.py <world>/region <out.json> <ymin> <ymax>
"""
import json
import sys

from bedrock_core import BedrockLegacy, BedrockXoro


def check(dump, gen, label):
    total = bad = 0
    bad_ex = []
    for ch in dump["chunks"]:
        cx, cz = ch["cx"], ch["cz"]
        have = {(c["x"], c["z"]): set(c["ys"]) for c in ch["cols"]}
        for lx in range(16):
            for lz in range(16):
                x = cx * 16 + lx
                z = cz * 16 + lz
                ys = have.get((lx, lz), set())
                for y in range(dump["ymin"], dump["ymax"] + 1):
                    total += 1
                    exp = gen.is_bedrock(x, y, z)
                    got = y in ys
                    if exp != got:
                        bad += 1
                        if len(bad_ex) < 5:
                            bad_ex.append((x, y, z, "got" if got else "air", "exp" if exp else "air"))
    pct = 100.0 * bad / max(total, 1)
    print(f"{label}: {bad}/{total} mismatches ({pct:.3f}%)")
    for e in bad_ex:
        print("   ", e)
    return bad


def main():
    dump = json.load(open(sys.argv[1]))
    seed = int(sys.argv[2])
    kind = sys.argv[3] if len(sys.argv) > 3 else "xoro"
    if kind == "legacy":
        gen = BedrockLegacy(seed)
    else:
        gen = BedrockXoro(seed)
    check(dump, gen, f"{kind} seed {seed} on {sys.argv[1]}")


if __name__ == "__main__":
    main()
