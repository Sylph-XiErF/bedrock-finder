"""Bedrock prediction cores for legacy (1.18-1.21) and xoroshiro (26.x) worldgen RNG."""
import hashlib

M64 = (1 << 64) - 1
M48 = (1 << 48) - 1
MULT = 0x5DEECE66D
ADD = 0xB
GOLDEN = -7046029254386353131
SILVER = 7640891576956012809


def s64(v):
    v &= M64
    return v - (1 << 64) if v >> 63 else v


def i32(v):
    v &= 0xFFFFFFFF
    return v - (1 << 32) if v >> 31 else v


def rotl(x, k):
    x &= M64
    return ((x << k) | (x >> (64 - k))) & M64


def mix13(z):
    z = s64(z)
    z = s64(s64(z ^ (z >> 30 & M64)) * s64(-4658895280553007687))
    # careful: java >>> is unsigned shift; do with masked values
    return z


def mix_stafford13(z):
    z &= M64
    z = ((z ^ (z >> 30)) * (-4658895280553007687 & M64)) & M64
    z = ((z ^ (z >> 27)) * (-7723592293110705685 & M64)) & M64
    return (z ^ (z >> 31)) & M64


class Xoroshiro:
    def __init__(self, lo, hi):
        self.lo = lo & M64
        self.hi = hi & M64
        if (self.lo | self.hi) == 0:
            self.lo = GOLDEN & M64
            self.hi = SILVER & M64

    def next_long(self):
        s0, s1 = self.lo, self.hi
        res = (rotl((s0 + s1) & M64, 17) + s0) & M64
        s1 ^= s0
        self.lo = rotl(s0, 49) ^ s1 ^ ((s1 << 21) & M64)
        self.lo &= M64
        self.hi = rotl(s1, 28)
        return res

    def next_bits(self, bits):
        return self.next_long() >> (64 - bits)

    def next_float(self):
        import struct
        return struct.unpack("f", struct.pack("f", float(self.next_bits(24)) * 5.9604645e-8))[0]

    def next_double(self):
        import struct
        f = struct.unpack("f", struct.pack("f", 1.110223e-16))[0]
        return float(self.next_bits(53)) * f


def upgrade_seed_128(seed):
    lo = (seed ^ SILVER) & M64
    hi = (lo + GOLDEN) & M64
    return mix_stafford13(lo), mix_stafford13(hi)


def seed_from_hash(name):
    d = hashlib.md5(name.encode("utf-8")).digest()
    lo = int.from_bytes(d[0:8], "big", signed=True)
    hi = int.from_bytes(d[8:16], "big", signed=True)
    return lo, hi


class JavaRandom:
    def __init__(self, seed):
        self.seed = (seed ^ MULT) & M48

    def next(self, bits):
        self.seed = (self.seed * MULT + ADD) & M48
        return self.seed >> (48 - bits)

    def next_long(self):
        hi = self.next(32)
        lo = self.next(32)
        return s64((hi << 32) + lo)

    def next_float(self):
        return self.next(24) / float(1 << 24)


def hashcode(x, y, z):
    l = (i32(x * 3129871) ^ s64(z * 116129781) ^ y) & M64
    l = (l * l * 42317861 + l * 11) & M64
    # java: l >> 16 is an ARITHMETIC shift on the signed long
    return s64(s64(l) >> 16)


NAME = "minecraft:bedrock_floor"


class BedrockLegacy:
    def __init__(self, world_seed, min_y=-64, levels=5):
        seed = JavaRandom(world_seed).next_long()
        seed = s64(seed ^ java_string_hash(NAME))
        self.seed = JavaRandom(seed).next_long()
        self.min_y = min_y
        self.levels = levels

    def is_bedrock(self, x, y, z):
        rel = y - self.min_y
        if rel <= 0:
            return True
        if rel >= self.levels:
            return False
        r = JavaRandom(s64(hashcode(x, y, z) ^ self.seed))
        return r.next_float() < (1.0 - rel / self.levels)


class BedrockXoro:
    def __init__(self, world_seed, min_y=-64, levels=5):
        lo, hi = upgrade_seed_128(world_seed)
        rs = Xoroshiro(lo, hi)
        fac_lo, fac_hi = rs.next_long(), rs.next_long()
        h_lo, h_hi = seed_from_hash(NAME)
        named = Xoroshiro((h_lo ^ fac_lo) & M64, (h_hi ^ fac_hi) & M64)
        self.fac_lo = named.next_long()
        self.fac_hi = named.next_long()
        self.min_y = min_y
        self.levels = levels

    def is_bedrock(self, x, y, z):
        rel = y - self.min_y
        if rel <= 0:
            return True
        if rel >= self.levels:
            return False
        pos = hashcode(x, y, z)
        r = Xoroshiro((pos ^ self.fac_lo) & M64, self.fac_hi)
        return r.next_float() < (1.0 - rel / self.levels)


def java_string_hash(s):
    h = 0
    for ch in s:
        h = (31 * h + ord(ch)) & 0xFFFFFFFF
    return h - (1 << 32) if h >> 31 else h
