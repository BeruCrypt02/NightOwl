from pathlib import Path

from PIL import Image, ImageDraw, ImageEnhance, ImageOps


root = Path(__file__).resolve().parents[1]
source = Image.open(root / "assets" / "owl-source.jpg").convert("RGB").resize((1200, 601), Image.Resampling.LANCZOS)
mask = Image.new("L", source.size)
ImageDraw.Draw(mask).polygon(
    [(110, 175), (140, 147), (250, 130), (380, 145), (485, 177),
     (520, 202), (540, 270), (570, 315), (625, 315), (675, 201),
     (740, 173), (860, 128), (1010, 110), (1100, 122), (1140, 150),
     (1110, 178), (1115, 193), (1080, 220), (1030, 235), (980, 253),
     (900, 271), (800, 268), (755, 254), (720, 281), (690, 344),
     (670, 381), (804, 392), (755, 420), (720, 443), (670, 452),
     (685, 511), (672, 529), (645, 514), (630, 475), (618, 481),
     (612, 522), (600, 525), (589, 514), (596, 477), (550, 470),
     (495, 464), (533, 441), (528, 394), (531, 354), (517, 320),
     (500, 281), (479, 270), (430, 285), (350, 293), (250, 279),
     (200, 260), (165, 233), (137, 214)],
    fill=255,
)
crop = (70, 70, 1170, 550)
ramp = " .,:;irsXA253hMHGS#9B&@"


def frame(width, phase):
    base = Image.composite(source, Image.new("RGB", source.size), mask)
    image = Image.new("RGB", base.size)
    original = base.load()
    moved = image.load()
    amplitude = (0, 34, 0, -34)[phase]
    for y in range(base.height):
        for x in range(base.width):
            distance = abs(x - 605) / 510
            offset = round(amplitude * min(1, distance) ** 1.5) if y < 335 and (x < 540 or x > 675) else 0
            new_y = y + offset
            if 0 <= new_y < base.height:
                moved[x, new_y] = original[x, y]
    image = image.crop(crop)
    height = round(width * image.height / image.width * 0.47)
    image = image.resize((width, height), Image.Resampling.LANCZOS).convert("L")
    image = ImageEnhance.Contrast(ImageOps.autocontrast(image)).enhance(1.2)
    rows = []
    for y in range(height):
        row = "".join(ramp[min(len(ramp) - 1, round((image.getpixel((x, y)) / 255) ** 0.8 * (len(ramp) - 1)))] for x in range(width))
        rows.append(row)
    center = round((605 - crop[0]) / (crop[2] - crop[0]) * width)
    feet = "/|\\ /|\\" if width < 60 else "/|\\   /|\\"
    rows[-1] = feet.center(width)
    if width >= 60:
        legs = " |     | "
        rows[-2] = " " * (center - len(legs) // 2) + legs
        rows[-2] = rows[-2].ljust(width)
    return "\n".join(rows) + "\n"


for width, label in ((80, "wide"), (44, "small")):
    outputs = []
    for state in range(4):
        text = frame(width, state)
        assert text.isascii()
        assert all(len(line) == width for line in text.splitlines())
        (root / "assets" / f"owl-{label}-{state}.txt").write_text(text, encoding="ascii")
        outputs.append(text)
    assert len(set(outputs)) >= 3
    assert len({text.splitlines()[-1] for text in outputs}) == 1
    assert outputs[0].splitlines()[-1].count("/|\\") == 2

print("Generated flapping ASCII owl frames from the credited CC0 photograph")
