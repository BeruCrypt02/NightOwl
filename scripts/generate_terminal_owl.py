from pathlib import Path
import math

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


def flight_cycle(width, height):
    left_mask = Image.new("L", source.size)
    right_mask = Image.new("L", source.size)
    ImageDraw.Draw(left_mask).polygon(
        [(0, 0), (570, 0), (570, 315), (550, 354), (0, 354)], fill=255
    )
    ImageDraw.Draw(right_mask).polygon(
        [(625, 0), (1200, 0), (1200, 385), (670, 385), (625, 315)], fill=255
    )
    owl_image = source.convert("RGBA")
    owl_image.putalpha(mask)
    left = Image.new("RGBA", source.size)
    right = Image.new("RGBA", source.size)
    left.paste(owl_image, mask=left_mask)
    right.paste(owl_image, mask=right_mask)
    body = owl_image.copy()
    body.paste((0, 0, 0, 0), mask=left_mask)
    body.paste((0, 0, 0, 0), mask=right_mask)
    ImageDraw.Draw(body).rectangle((0, 480, 1200, 601), fill=(0, 0, 0, 0))
    records = []
    for tick in range(64):
        beat = (tick % 32) / 32
        stroke = -math.cos(math.pi * beat / 0.4) if beat < 0.4 else math.cos(math.pi * (beat - 0.4) / 0.6)
        angle = -10 + 32 * (stroke + 1) / 2
        sway = round(3 * math.sin(tick * math.tau / 64))
        bob = round(2 * math.sin(tick * math.tau / 32 + 0.6))
        moved_body = body.transform(body.size, Image.Transform.AFFINE, (1, 0, -sway, 0, 1, -bob), Image.Resampling.BICUBIC)
        pose = Image.new("RGBA", source.size)
        pose.alpha_composite(left.rotate(angle, Image.Resampling.BICUBIC, center=(550, 330)))
        pose.alpha_composite(right.rotate(-angle, Image.Resampling.BICUBIC, center=(665, 330)))
        pose.alpha_composite(moved_body)
        bounds = (20, 0, 1180, 550)
        luminance = pose.convert("RGB").crop(bounds).resize((width, height), Image.Resampling.LANCZOS).convert("L")
        luminance = luminance.point(lambda value: max(0, min(255, round((value - 128) * 1.15 + 128))))
        silhouette = pose.getchannel("A").crop(bounds).resize((width, height), Image.Resampling.LANCZOS)
        body_mask = moved_body.getchannel("A").crop(bounds).resize((width, height), Image.Resampling.LANCZOS)
        rows, colors = [], []
        for y in range(height):
            row, owned = [], []
            for x in range(width):
                visible = silhouette.getpixel((x, y)) >= 100 and y < height - 2
                level = min(len(ramp) - 1, max(1, round((luminance.getpixel((x, y)) / 255) ** 0.8 * (len(ramp) - 1))))
                row.append(ramp[level] if visible else " ")
                owned.append(visible and body_mask.getpixel((x, y)) >= 100)
            rows.append(row)
            colors.append(owned)
        eye_y = round(392 / 550 * height)
        for eye_x in [round((567 - 20) / 1160 * width), round((622 - 20) / 1160 * width)]:
            rows[eye_y][eye_x] = "-" if tick in (10, 48) else "o"
            colors[eye_y][eye_x] = True
        bend = round((math.sin(tick * math.tau / 64) + 1) / 2)
        hips = [width // 2 - (3 if width >= 60 else 2), width // 2 + (3 if width >= 60 else 2)]
        for index, hip in enumerate(hips):
            offset = (-bend if index == 0 else bend) if width >= 60 else 0
            rows[-2][hip] = "/" if offset < 0 else "\\" if offset > 0 else "|"
            rows[-1][hip + offset - 1:hip + offset + 2] = list("/|\\")
        spans = []
        for row in colors:
            runs, start = [], None
            for x, owned in enumerate(row + [False]):
                if owned and start is None:
                    start = x
                elif not owned and start is not None:
                    runs.append(f"{start}:{x}")
                    start = None
            spans.append(",".join(runs))
        records.append(";".join(spans) + "\n" + "\n".join("".join(row) for row in rows))
    assert len(records) == 64
    return "\f".join(records)


for width, height, label in [(80, 18, "wide"), (44, 11, "small")]:
    (root / "assets" / f"owl-{label}-cycle.txt").write_text(flight_cycle(width, height), encoding="ascii")
print("Generated cached flight cycles with whole-wing rotation and per-cell body colors")
