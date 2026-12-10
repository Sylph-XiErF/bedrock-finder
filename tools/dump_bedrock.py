"""Dump bedrock layer from an Anvil region directory.

Supports modern (1.13+) chunk NBT layout: root -> sections[{Y, block_states{palette,data}}]
and 1.12 layout: root -> Level -> Sections[{Y, Palette, BlockStates}].

Usage:
  python dump_bedrock.py <world_dir/region> <out.json> [ymin] [ymax]
"""
import json
import os
import sys
import zlib
import gzip
import io

import nbtlib


def read_file_nbt(data):
    return nbtlib.File.parse(io.BytesIO(data))


def iter_region(path):
    with open(path, "rb") as f:
        header = f.read(4096)
        if len(header) < 4096:
            return
        for i in range(1024):
            off = int.from_bytes(header[i * 4:i * 4 + 3], "big")
            cnt = header[i * 4 + 3]
            if off == 0 or cnt == 0:
                continue
            f.seek(off * 4096)
            ln = int.from_bytes(f.read(4), "big")
            comp = f.read(1)[0]
            payload = f.read(ln - 1)
            if comp == 1:
                raw = gzip.decompress(payload)
            elif comp == 2:
                raw = zlib.decompress(payload)
            elif comp == 3:
                raw = payload
            else:
                continue
            try:
                nbt = read_file_nbt(raw)
            except Exception as e:
                print("parse fail", path, i, e, file=sys.stderr)
                continue
            yield nbt


def unpack_bits(longs, bits, count):
    out = []
    per = 64 // bits
    mask = (1 << bits) - 1
    for v in longs:
        for k in range(per):
            if len(out) >= count:
                return out
            out.append((int(v) >> (k * bits)) & mask)
    return out


def name_of(entry):
    try:
        return str(entry["Name"])
    except TypeError:
        return str(entry)


def palette_of(states):
    """Return list of block names from a 1.13+ block_states or 1.12 Palette."""
    pal = states["palette"]
    return [name_of(e) for e in pal]


def section_blocks(sec, ymin, ymax):
    """Yield (x, y, z, name) for a section, only y in [ymin, ymax]."""
    if "block_states" in sec:
        sy = int(sec["Y"])
        base = sy * 16
        if base + 15 < ymin or base > ymax:
            return None
        st = sec["block_states"]
        names = palette_of(st)
        if len(names) == 1:
            data = None
        else:
            data = st.get("data")
        return (base, names, data)
    return None


def dump_region_dir(region_dir, out, ymin, ymax):
    res = {"region_dir": region_dir, "ymin": ymin, "ymax": ymax, "chunks": []}
    for fn in sorted(os.listdir(region_dir)):
        if not fn.endswith(".mca"):
            continue
        for nbt in iter_region(os.path.join(region_dir, fn)):
            root = nbt
            layout = "modern"
            if "Level" in root:
                layout = "legacy"
                level = root["Level"]
                sections = level["Sections"]
                cx = int(level["xPos"])
                cz = int(level["zPos"])
            else:
                sections = root["sections"]
                cx = int(root["xPos"])
                cz = int(root["zPos"])
            cols = {}
            for sec in sections:
                if "block_states" not in sec and "Blocks" not in sec and "Palette" not in sec:
                    continue
                sy = int(sec["Y"])
                base = sy * 16
                if base + 15 < ymin or base > ymax:
                    continue
                if "block_states" in sec:
                    st = sec["block_states"]
                    names = [name_of(e) for e in st["palette"]]
                    if len(names) == 1:
                        idxs = None
                    else:
                        raw = st["data"]
                        if len(names) <= 16:
                            bits = 4
                        else:
                            bits = max(4, (len(names) - 1).bit_length())
                        idxs = unpack_bits(raw, bits, 4096)
                elif "Blocks" in sec and "Palette" not in sec:
                    # 1.12 numeric block ids: bedrock == 7
                    names = None
                    idxs = [b & 0xFF for b in sec["Blocks"]]
                    bidx = {7}
                else:  # 1.13-1.17 palette
                    names = [name_of(e) for e in sec["Palette"]] if "Palette" in sec else None
                    idxs = None
                    if names and len(names) > 1:
                        bits = max(4, (len(names) - 1).bit_length())
                        idxs = unpack_bits(sec["BlockStates"], bits, 4096)
                if names is not None:
                    bedrock_idx = [k for k, n in enumerate(names) if n == "minecraft:bedrock"]
                else:
                    bedrock_idx = [7]
                if not bedrock_idx:
                    continue
                bidx = set(bedrock_idx)
                for i in range(4096):
                    x = i & 15
                    z = (i >> 4) & 15
                    yl = i >> 8
                    y = base + yl
                    if y < ymin or y > ymax:
                        continue
                    if idxs is None:
                        isb = True
                    else:
                        isb = idxs[i] in bidx
                    if isb:
                        cols.setdefault((x, z), []).append(y)
            if cols:
                res["chunks"].append({
                    "cx": cx, "cz": cz, "layout": layout,
                    "cols": [{"x": x, "z": z, "ys": sorted(ys)} for (x, z), ys in sorted(cols.items())],
                })
    with open(out, "w", encoding="utf-8") as f:
        json.dump(res, f, separators=(",", ":"))
    print("chunks with bedrock:", len(res["chunks"]))


if __name__ == "__main__":
    region_dir = sys.argv[1]
    out = sys.argv[2]
    ymin = int(sys.argv[3]) if len(sys.argv) > 3 else -64
    ymax = int(sys.argv[4]) if len(sys.argv) > 4 else -59
    dump_region_dir(region_dir, out, ymin, ymax)
