"""Read a protocol 777 chunk-with-light payload for the block-entity-free pilot."""

import io
import struct

import numpy as np

from live263_check import read_exact, require


HEIGHTS = {1: "WORLD_SURFACE", 4: "MOTION_BLOCKING", 5: "MOTION_BLOCKING_NO_LEAVES"}
LAYERS = ("SkyLight", "BlockLight")


class Wire(io.BytesIO):
    name = "client.46.bin"

    def take(self, count):
        return read_exact(self, count)

    def varint(self):
        """All fields used here are nonnegative Java ints."""
        value = 0
        for shift in range(0, 35, 7):
            byte = self.take(1)[0]
            value |= (byte & 127) << shift
            if byte < 128:
                require(value <= 0x7fff_ffff, "Out-of-range VarInt")
                return value
        raise ValueError("Unterminated VarInt")

    def longs(self, count):
        return np.frombuffer(self.take(8 * count), dtype=">u8")

    def light_mask(self):
        size = self.varint()
        require(size <= 4, "Oversized light mask")
        mask = int.from_bytes(self.take(size), "little")
        require(mask < 1 << 26, "Light outside Overworld")
        return mask


def padded(words, bits, count):
    """Values are packed from the low end, without spanning long boundaries."""
    per_word = 64 // bits
    require(len(words) == (count + per_word - 1) // per_word, "Unexpected packed array size")
    words = np.asarray(words).astype(np.uint64, copy=False)
    shifts = np.arange(per_word, dtype=np.uint64) * bits
    raw = (words[:, None] >> shifts) & ((1 << bits) - 1)
    return raw.ravel()[:count].astype(np.int32)


def heights(words):
    values = padded(words, 9, 256) - 64
    require(values.max() <= 320, "Height outside Overworld")
    return values


def palette(wire, count, local_limit, registry_size):
    bits = wire.take(1)[0]
    if bits == 0:
        state = wire.varint()
        require(state < registry_size, "Unknown singleton ID")
        return np.full(count, state, dtype=np.int32)
    require(bits <= 16, "Unsupported palette width")
    table = None
    if bits <= local_limit:
        size = wire.varint()
        require(0 < size <= 1 << bits, "Invalid local palette size")
        table = np.array([wire.varint() for _ in range(size)], dtype=np.int32)
        require(table.max() < registry_size, "Unknown local ID")
    per_word = 64 // bits
    ids = padded(wire.longs((count + per_word - 1) // per_word), bits, count)
    require(ids.max() < (registry_size if table is None else len(table)), "Invalid palette index")
    return ids if table is None else table[ids]


def lights(wire):
    sky, block, dark_sky, dark_block = [wire.light_mask() for _ in range(4)]
    layers = {}
    for kind, present, empty in zip(LAYERS, (sky, block), (dark_sky, dark_block)):
        require(not present & empty, "Contradictory light masks")
        require(wire.varint() == present.bit_count(), "Mismatched light array count")
        sections = {}
        for i in range(26):
            if present & (1 << i):
                require(wire.varint() == 2048, "Bad packed light length")
                sections[i - 5] = wire.take(2048)
            if empty & (1 << i):
                sections[i - 5] = bytes(2048)
        layers[kind] = sections
    return layers


def packet(payload, position, block_count, biome_count):
    wire = Wire(payload)
    require(struct.unpack(">ii", wire.take(8)) == position, "Unexpected packet coordinates")
    require(wire.varint() == len(HEIGHTS), "Missing heightmaps")
    maps = {}
    for _ in HEIGHTS:
        name = HEIGHTS.get(wire.varint())
        require(name is not None and name not in maps, "Unknown or duplicate heightmap")
        require(wire.varint() == 37, "Bad heightmap length")
        maps[name] = heights(wire.longs(37))
    length = wire.varint()
    require(length <= len(payload), "Oversized section data")
    body = Wire(wire.take(length))
    blocks, biomes = [], []
    for _ in range(24):
        nonempty, fluids = struct.unpack(">HH", body.take(4))
        require(max(nonempty, fluids) <= 4096, "Invalid section counts")
        blocks.append(palette(body, 4096, 8, block_count))
        biomes.append(palette(body, 64, 3, biome_count))
    require(not body.read(1), "Trailing section data")
    require(wire.varint() == 0, "Unexpected block entity in the pilot")
    layers = lights(wire)
    require(not wire.read(1), "Trailing packet bytes")
    return dict(blocks=np.concatenate(blocks), biomes=np.concatenate(biomes),
                heights=maps, light=layers)
