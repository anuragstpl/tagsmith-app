# Tagsmith's icon: NFC waves on a mint tile, on deep teal-black.
import cairosvg

BG = "#0e1417"

def art(scale=1.0, mono=False):
    s = scale
    X = lambda v: 512 + (v - 512) * s
    W = lambda v: v * s
    mint = "#ffffff" if mono else "#3ee6b0"
    ink = "#0e1417"
    parts = []
    if mono:
        wave = f'stroke="#ffffff" stroke-width="{W(64)}" stroke-linecap="round" fill="none"'
    else:
        parts.append(f'<rect x="{X(212)}" y="{X(212)}" width="{W(600)}" height="{W(600)}" rx="{W(150)}" fill="{mint}"/>')
        wave = f'stroke="{ink}" stroke-width="{W(64)}" stroke-linecap="round" fill="none"'
    for x0, top, reach in [(372, 442, 48), (462, 372, 96), (552, 302, 144)]:
        bot = 1024 - top
        parts.append(f'<path d="M{X(x0)} {X(top)} C{X(x0 + reach)} {X(top + (512 - top) * 0.45)} {X(x0 + reach)} {X(bot - (bot - 512) * 0.45)} {X(x0)} {X(bot)}" {wave}/>')
    return "".join(parts)

def svg(body, bg=None):
    b = f'<rect width="1024" height="1024" fill="{bg}"/>' if bg else ""
    return f'<svg xmlns="http://www.w3.org/2000/svg" width="1024" height="1024" viewBox="0 0 1024 1024">{b}{body}</svg>'

files = {
    "icon.svg": svg(art(1.0), BG),
    "icon-fg.svg": svg(art(0.72)),
    "icon-bg.svg": svg("", BG),
    "icon-mono.svg": svg(art(0.72, mono=True)),
}
for name, content in files.items():
    open(name, "w").write(content)
    cairosvg.svg2png(bytestring=content.encode(), write_to=name.replace(".svg", ".png"), output_width=1024, output_height=1024)
cairosvg.svg2png(bytestring=files["icon.svg"].encode(), write_to="play-icon-512.png", output_width=512, output_height=512)
print("ok")
