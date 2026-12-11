import html
import subprocess
import tomllib
from pathlib import Path


root = Path(__file__).resolve().parent.parent
version = tomllib.loads((root / "Cargo.toml").read_text())["package"]["version"]
frame = subprocess.run(
    ["cargo", "run", "--locked", "--quiet", "--", "--preview", "--width", "132", "--height", "48"],
    cwd=root,
    capture_output=True,
    text=True,
    check=True,
).stdout.splitlines()
assert len(frame) == 48 and all(len(line) == 132 for line in frame)
colors, owl_text = (root / "assets/owl-wide-cycle.txt").read_text().split("\f", 1)[0].split("\n", 1)
owl = owl_text.splitlines()
body_rows = {
    line.strip(): (len(line) - len(line.lstrip()), [(int(start), int(end)) for start, end in
        (span.split(":") for span in color.split(",") if span)])
    for line, color in zip(owl, colors.split(";")) if color
}


def colored_row(line):
    for part, (padding, spans) in body_rows.items():
        offset = line.find(part)
        if offset < 0:
            continue
        shift = offset - padding
        fragments, previous = [], 0
        for start, end in spans:
            start, end = start + shift, end + shift
            fragments.append(html.escape(line[previous:start]))
            fragments.append('<tspan fill="#d1a958">' + html.escape(line[start:end]) + '</tspan>')
            previous = end
        return "".join(fragments) + html.escape(line[previous:])
    return html.escape(line)


rows = "\n".join(
    f'<text x="24" y="{32 + index * 18}"'
    + f'>{colored_row(line)}</text>'
    for index, line in enumerate(frame)
)
svg = (
    '<svg xmlns="http://www.w3.org/2000/svg" width="1236" height="910" '
    'viewBox="0 0 1236 910" role="img" aria-labelledby="title desc">\n'
    f'<title id="title">NightOwl {html.escape(version)} terminal preview</title>\n'
    '<desc id="desc">NightOwl home: a photographed symbol owl, mouse navigation, '
    'rounded controls and actions to explore settings or open Backup and Restore. Preview mode.</desc>\n'
    '<rect width="1236" height="910" rx="12" fill="#101110"/>\n'
    '<g fill="#e1ded4" font-family="IBM Plex Mono,Cascadia Mono,Consolas,monospace" '
    'font-size="15" xml:space="preserve">\n'
    f'{rows}\n</g>\n</svg>\n'
)
(root / "assets" / "terminal-preview.svg").write_text(svg, encoding="utf-8")
