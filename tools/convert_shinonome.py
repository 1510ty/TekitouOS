import argparse
import struct
from dataclasses import dataclass
from pathlib import Path


MAGIC = b"TEKIFNT1"
VERSION = 1
HEIGHT = 16

HEADER = struct.Struct("<8sHHI")
RECORD = struct.Struct("<IB3x16H")


@dataclass
class Glyph:
    encoding: int | None = None

    advance_x: int = 0
    advance_y: int = 0

    width: int = 0
    height: int = 0

    x_offset: int = 0
    y_offset: int = 0

    bitmap: list[str] | None = None


def parse_bdf(path: Path):
    lines = path.read_text(
        encoding="ascii"
    ).splitlines()

    ascent = None
    font_bbox = None

    glyphs = []
    current = None
    reading_bitmap = False

    for raw in lines:
        line = raw.strip()

        if line.startswith("FONT_ASCENT "):
            ascent = int(line.split()[1])

        elif line.startswith("FONTBOUNDINGBOX "):
            font_bbox = tuple(
                map(int, line.split()[1:])
            )

        if line.startswith("STARTCHAR "):
            current = Glyph(bitmap=[])
            reading_bitmap = False
            continue

        if current is None:
            continue

        if line.startswith("ENCODING "):
            values = list(map(int, line.split()[1:]))
            current.encoding = values[0]

            # ENCODING -1 は今回は対象外
            if current.encoding < 0:
                current.encoding = None

        elif line.startswith("DWIDTH "):
            values = list(map(int, line.split()[1:]))
            current.advance_x = values[0]
            current.advance_y = values[1]

        elif line.startswith("BBX "):
            values = list(map(int, line.split()[1:]))

            (
                current.width,
                current.height,
                current.x_offset,
                current.y_offset,
            ) = values

        elif line == "BITMAP":
            reading_bitmap = True

        elif line == "ENDCHAR":
            glyphs.append(current)
            current = None
            reading_bitmap = False

        elif reading_bitmap and line:
            current.bitmap.append(line)

    if ascent is None:
        if font_bbox is None:
            raise ValueError(
                f"{path}: FONT_ASCENT / FONTBOUNDINGBOX がありません"
            )

        ascent = font_bbox[1] + font_bbox[3]

    return ascent, glyphs


def ascii_to_unicode(encoding: int):
    if 0x20 <= encoding <= 0x7E:
        return encoding

    return None


def jis_to_unicode(encoding: int):
    row = (encoding >> 8) & 0xFF
    cell = encoding & 0xFF

    if not (
        0x21 <= row <= 0x7E
        and 0x21 <= cell <= 0x7E
    ):
        return None

    try:
        euc = bytes((
            row + 0x80,
            cell + 0x80,
        ))

        decoded = euc.decode("euc_jp")

        if len(decoded) != 1:
            return None

        return ord(decoded)

    except UnicodeDecodeError:
        return None


def convert_glyph(
    glyph: Glyph,
    ascent: int,
):
    if glyph.bitmap is None:
        return None

    width = glyph.advance_x

    if width not in (8, 16):
        return None

    if glyph.advance_y != 0:
        return None

    if glyph.width <= 0 or glyph.height <= 0:
        return None

    if len(glyph.bitmap) != glyph.height:
        raise ValueError(
            f"Invalid bitmap: encoding={glyph.encoding}"
        )

    result = [0] * HEIGHT

    # BDFの座標系から16ドット領域への変換
    top = ascent - (
        glyph.y_offset + glyph.height
    )

    for row_index, row_hex in enumerate(glyph.bitmap):
        source = int(row_hex, 16)

        source_bits = len(row_hex) * 4

        if source_bits < glyph.width:
            raise ValueError("Invalid BDF bitmap row")

        # BDFのバイト境界パディングを除去
        source >>= source_bits - glyph.width

        dest_y = top + row_index

        if not 0 <= dest_y < HEIGHT:
            continue

        for col in range(glyph.width):
            dest_x = glyph.x_offset + col

            if not 0 <= dest_x < width:
                continue

            source_mask = 1 << (
                glyph.width - 1 - col
            )

            if source & source_mask:
                result[dest_y] |= 1 << (
                    15 - dest_x
                )

    return width, result


def build_font(
    ascii_path: Path,
    kanji_path: Path,
):
    result = {}

    # ASCIIフォント
    ascent, glyphs = parse_bdf(ascii_path)

    for glyph in glyphs:
        if glyph.encoding is None:
            continue

        codepoint = ascii_to_unicode(
            glyph.encoding
        )

        if codepoint is None:
            continue

        converted = convert_glyph(
            glyph,
            ascent,
        )

        if converted is not None:
            result[codepoint] = converted

    print(f"ASCII: {len(result)} glyphs")

    # 日本語フォント
    ascent, glyphs = parse_bdf(kanji_path)

    kanji_count = 0

    for glyph in glyphs:
        if glyph.encoding is None:
            continue

        codepoint = jis_to_unicode(
            glyph.encoding
        )

        if codepoint is None:
            continue

        converted = convert_glyph(
            glyph,
            ascent,
        )

        if converted is not None:
            result[codepoint] = converted
            kanji_count += 1

    print(f"Japanese: {kanji_count} glyphs")

    return result


def write_font(
    output: Path,
    glyphs: dict,
):
    output.parent.mkdir(
        parents=True,
        exist_ok=True,
    )

    sorted_glyphs = sorted(
        glyphs.items()
    )

    with output.open("wb") as f:
        f.write(
            HEADER.pack(
                MAGIC,
                VERSION,
                HEIGHT,
                len(sorted_glyphs),
            )
        )

        for codepoint, (width, bitmap) in sorted_glyphs:
            f.write(
                RECORD.pack(
                    codepoint,
                    width,
                    *bitmap,
                )
            )

    print(f"Output: {output}")
    print(f"Glyphs: {len(sorted_glyphs)}")
    print(f"Size: {output.stat().st_size} bytes")


def main():
    parser = argparse.ArgumentParser(
        description="Shinonome BDF converter for TekitouOS"
    )

    parser.add_argument(
        "--ascii",
        required=True,
        type=Path,
    )

    parser.add_argument(
        "--kanji",
        required=True,
        type=Path,
    )

    parser.add_argument(
        "--output",
        required=True,
        type=Path,
    )

    args = parser.parse_args()

    glyphs = build_font(
        args.ascii,
        args.kanji,
    )

    write_font(
        args.output,
        glyphs,
    )


if __name__ == "__main__":
    main()