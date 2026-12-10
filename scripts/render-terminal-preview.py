import html
import subprocess
from pathlib import Path


root = Path(__file__).resolve().parent.parent
frame = subprocess.run(
    ["cargo", "run", "--locked", "--quiet", "--", "--preview", "--width", "132", "--height", "48"],
    cwd=root,
    capture_output=True,
    text=True,
    check=True,
).stdout.splitlines()
assert len(frame) == 48 and all(len(line) == 132 for line in frame)
rows = "\n".join(
    f'<text x="24" y="{32 + index * 18}">{html.escape(line)}</text>'
    for index, line in enumerate(frame)
)
svg = (
    '<svg xmlns="http://www.w3.org/2000/svg" width="1236" height="910" '
    'viewBox="0 0 1236 910" role="img" aria-labelledby="title desc">\n'
    '<title id="title">NightOwl 0.1.1 terminal preview</title>\n'
    '<desc id="desc">Actual deterministic preview: an ASCII barn owl above '
    'Windows preferences, exact-value details and keyboard controls. Demo mode.</desc>\n'
    '<rect width="1236" height="910" rx="12" fill="#101110"/>\n'
    '<g fill="#e1ded4" font-family="Consolas,DejaVu Sans Mono,monospace" '
    'font-size="15" xml:space="preserve">\n'
    f'{rows}\n</g>\n</svg>\n'
)
(root / "assets" / "terminal-preview.svg").write_text(svg, encoding="utf-8")
