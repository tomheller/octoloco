#!/usr/bin/env python3
"""
Octoloco logo, tray icon and badge generator.

Writes every SVG under design/logo/ (text is outlined, so the SVGs need no fonts)
and renders PNGs with `rsvg-convert`.

    pip install fonttools
    OCTOLOCO_FONT_DIR=/usr/share/fonts/opentype/inter python3 design/logo/generate.py

Concept: eight rounded segments ("octo") form an open ring around a check
(inbox zero). In the tray the centre swaps: check = zero, dot = needs you,
"!" = error; the ring itself animates while syncing.
"""
import math
import os
import shutil
import subprocess
from pathlib import Path

from fontTools.pens.svgPathPen import SVGPathPen
from fontTools.pens.transformPen import TransformPen
from fontTools.ttLib import TTFont

HERE = Path(__file__).resolve().parent
FONT_DIR = Path(os.environ.get("OCTOLOCO_FONT_DIR", "/usr/share/fonts/opentype/inter"))

INDIGO = "#4F46E5"
INDIGO_TOP = "#5B54EE"
INDIGO_BOTTOM = "#4239CF"
INK = "#1A1C1F"
PAPER = "#F3F4F6"
ALERT = "#C2362B"
BADGE_TEXT = "#FFFFFF"


# ---------------------------------------------------------------- helpers

def f(x):
    return f"{x:.2f}".rstrip("0").rstrip(".")


def ring_segments(cx, cy, r, n=8, gap_deg=None, stroke=None, visible_gap=None):
    """Arc paths for n segments centred on 12 o'clock + k*360/n.
    visible_gap is the clear space between round caps, in user units."""
    slot = 2 * math.pi * r / n
    dash = slot - visible_gap - stroke  # arc length between cap centres
    half = (dash / r) / 2  # radians
    out = []
    for k in range(n):
        a = -math.pi / 2 + k * 2 * math.pi / n
        a0, a1 = a - half, a + half
        x0, y0 = cx + r * math.cos(a0), cy + r * math.sin(a0)
        x1, y1 = cx + r * math.cos(a1), cy + r * math.sin(a1)
        out.append(f"M{f(x0)} {f(y0)}A{f(r)} {f(r)} 0 0 1 {f(x1)} {f(y1)}")
    return out


_fonts = {}


def text_path(text, weight, size, x, y, tracking=0.0, anchor="start"):
    """Outline text with Inter; returns (path d, advance width). y is the baseline."""
    name = {"semibold": "Inter-SemiBold.otf", "bold": "Inter-Bold.otf"}[weight]
    if name not in _fonts:
        _fonts[name] = TTFont(FONT_DIR / name)
    font = _fonts[name]
    gs = font.getGlyphSet()
    cmap = font.getBestCmap()
    upm = font["head"].unitsPerEm
    s = size / upm
    names = [cmap[ord(c)] for c in text]
    adv = [gs[n].width * s for n in names]
    width = sum(adv) + tracking * size * (len(text) - 1)
    if anchor == "middle":
        x -= width / 2
    elif anchor == "end":
        x -= width
    pen = SVGPathPen(gs)
    cursor = x
    for n, a in zip(names, adv):
        gs[n].draw(TransformPen(pen, (s, 0, 0, -s, cursor, y)))
        cursor += a + tracking * size
    return pen.getCommands(), width


def svg(w, h, body, view=None):
    view = view or f"0 0 {f(w)} {f(h)}"
    return (f'<svg xmlns="http://www.w3.org/2000/svg" width="{f(w)}" height="{f(h)}" '
            f'viewBox="{view}">\n{body}\n</svg>\n')


def write(rel, content):
    p = HERE / rel
    p.parent.mkdir(parents=True, exist_ok=True)
    p.write_text(content)
    return p


def png(svg_path, size, out_rel):
    out = HERE / out_rel
    out.parent.mkdir(parents=True, exist_ok=True)
    subprocess.run(["rsvg-convert", "-w", str(size), "-h", str(size), "-o", str(out), str(svg_path)], check=True)


def png_wh(svg_path, w, h, out_rel):
    out = HERE / out_rel
    out.parent.mkdir(parents=True, exist_ok=True)
    subprocess.run(["rsvg-convert", "-w", str(w), "-h", str(h), "-o", str(out), str(svg_path)], check=True)


# ---------------------------------------------------------------- the mark (1024 grid)

def mark_strokes(color, cx=512, cy=512, scale=1.0):
    r, sw = 228 * scale, 60 * scale
    segs = ring_segments(cx, cy, r, stroke=sw, visible_gap=34 * scale)
    d_ring = "".join(segs)
    pts = [(402, 516), (478, 592), (628, 438)]
    pts = [(cx + (px - 512) * scale, cy + (py - 512) * scale) for px, py in pts]
    d_check = f"M{f(pts[0][0])} {f(pts[0][1])}L{f(pts[1][0])} {f(pts[1][1])}L{f(pts[2][0])} {f(pts[2][1])}"
    return (f'<g fill="none" stroke="{color}" stroke-width="{f(sw)}" stroke-linecap="round" stroke-linejoin="round">'
            f'<path d="{d_ring}"/><path d="{d_check}"/></g>')


def app_icon():
    # macOS-style grid: 824 tile inside 1024, transparent margin.
    body = f'''<defs><linearGradient id="g" x1="0" y1="0" x2="0" y2="1">
<stop offset="0" stop-color="{INDIGO_TOP}"/><stop offset="1" stop-color="{INDIGO_BOTTOM}"/></linearGradient></defs>
<rect x="100" y="100" width="824" height="824" rx="184" fill="url(#g)"/>
<rect x="100.5" y="100.5" width="823" height="823" rx="183.5" fill="none" stroke="#FFFFFF" stroke-opacity=".10"/>
{mark_strokes("#FFFFFF", scale=0.92)}'''
    p = write("app-icon.svg", svg(1024, 1024, body))
    for s in (1024, 512, 256, 128, 64, 32):
        png(p, s, f"png/app-icon-{s}.png")

    # Full-bleed variant (Windows tiles, social, store listings).
    body_fb = f'''<defs><linearGradient id="g" x1="0" y1="0" x2="0" y2="1">
<stop offset="0" stop-color="{INDIGO_TOP}"/><stop offset="1" stop-color="{INDIGO_BOTTOM}"/></linearGradient></defs>
<rect width="1024" height="1024" rx="224" fill="url(#g)"/>
{mark_strokes("#FFFFFF", scale=1.1)}'''
    p = write("app-icon-fullbleed.svg", svg(1024, 1024, body_fb))
    png(p, 512, "png/app-icon-fullbleed-512.png")


def marks():
    # currentColor version for inline use in the Svelte UI.
    write("mark.svg", svg(1024, 1024, mark_strokes("currentColor"), view="0 0 1024 1024")
          .replace('width="1024" height="1024" ', 'width="24" height="24" '))
    write("mark-indigo.svg", svg(1024, 1024, mark_strokes(INDIGO)))
    write("mark-ink.svg", svg(1024, 1024, mark_strokes(INK)))
    write("mark-white.svg", svg(1024, 1024, mark_strokes("#FFFFFF")))


def lockups():
    # Tile mark + lowercase wordmark. Height 128, mark 128.
    for theme, text_color in (("light", INK), ("dark", "#E8EAED")):
        word, w = text_path("octoloco", "semibold", 84, 160, 88, tracking=-0.02)
        total = 160 + w + 4
        tile = f'''<defs><linearGradient id="g" x1="0" y1="0" x2="0" y2="1">
<stop offset="0" stop-color="{INDIGO_TOP}"/><stop offset="1" stop-color="{INDIGO_BOTTOM}"/></linearGradient></defs>
<rect x="0" y="0" width="128" height="128" rx="30" fill="url(#g)"/>
<g transform="translate(0 0) scale({f(128/1024)})">{mark_strokes("#FFFFFF", scale=1.12)}</g>
<path fill="{text_color}" d="{word}"/>'''
        p = write(f"logo-{theme}.svg", svg(total, 128, tile))
        png_wh(p, int(total * 2), 256, f"png/logo-{theme}@2x.png")


# ---------------------------------------------------------------- tray (32 grid)

T_CX, T_CY, T_R, T_SW, T_GAP = 16, 16, 11, 3.2, 2.2


def tray_ring(color, alphas=None):
    segs = ring_segments(T_CX, T_CY, T_R, stroke=T_SW, visible_gap=T_GAP)
    alphas = alphas or [1] * 8
    return "".join(
        f'<path d="{d}" fill="none" stroke="{color}" stroke-opacity="{a}" stroke-width="{T_SW}" stroke-linecap="round"/>'
        for d, a in zip(segs, alphas))


def tray_center(state, color):
    if state == "zero":
        return (f'<path d="M11.4 16.4L14.7 19.7L20.8 13.3" fill="none" stroke="{color}" stroke-width="{T_SW}" '
                f'stroke-linecap="round" stroke-linejoin="round"/>')
    if state == "needs":
        return f'<circle cx="16" cy="16" r="4.4" fill="{color}"/>'
    if state == "error":
        return (f'<path d="M16 11v5.6" stroke="{color}" stroke-width="{T_SW}" stroke-linecap="round"/>'
                f'<circle cx="16" cy="21" r="1.9" fill="{color}"/>')
    if state == "offline":
        return f'<path d="M12.5 16h7" stroke="{color}" stroke-width="{T_SW}" stroke-linecap="round" stroke-opacity=".55"/>'
    if state == "sync":
        return ""
    raise ValueError(state)


def badge_shape(label):
    """Returns (shape svg, cutout svg) for a count badge in the top-right of the 32 grid."""
    if label == "":
        shape = '<circle cx="26" cy="6" r="5"/>'
        cut = '<circle cx="26" cy="6" r="7"/>'
    elif len(label) == 1:
        shape = '<circle cx="25.2" cy="6.8" r="6.8"/>'
        cut = '<circle cx="25.2" cy="6.8" r="8.8"/>'
    else:
        shape = '<rect x="13.5" y="0" width="18.5" height="13.6" rx="6.8"/>'
        cut = '<rect x="11.5" y="-2" width="22.5" height="17.6" rx="8.8"/>'
    return shape, cut


def badge_text(label):
    if label == "":
        return ""
    if len(label) == 1:
        d, _ = text_path(label, "bold", 10.5, 25.2, 10.6, tracking=-0.02, anchor="middle")
    else:
        d, _ = text_path(label, "bold", 9.5, 22.75, 10.2, tracking=-0.04, anchor="middle")
    return d


def tray_glyph(state, color, alphas=None, badge=None, badge_color=INDIGO):
    inner = tray_ring(color, alphas) + tray_center(state, color)
    if state == "offline":
        inner = f'<g opacity=".5">{tray_ring(color)}</g>' + tray_center(state, color)
    if badge is None:
        return inner
    inner = tray_ring(color)
    shape, cut = badge_shape(badge)
    return (f'<defs><mask id="m"><rect width="32" height="32" fill="#fff"/>'
            f'<g fill="#000">{cut}</g></mask></defs>'
            f'<g mask="url(#m)">{inner}</g>'
            f'<g fill="{badge_color}">{shape}</g>'
            f'<path fill="{BADGE_TEXT}" d="{badge_text(badge)}"/>')


def tray():
    states = ("zero", "needs", "error", "offline")
    sync_frames = []
    for k in range(8):
        sync_frames.append([1 if (i - k) % 8 in (0, 1, 2) else 0.3 for i in range(8)])

    # 1) macOS template images: black + alpha only; macOS tints them. Count goes in the tray title text.
    for s in states:
        p = write(f"tray/macos/tray-{s}Template.svg", svg(32, 32, tray_glyph(s, "#000000")))
        png(p, 16, f"tray/macos/tray-{s}Template.png")
        png(p, 32, f"tray/macos/tray-{s}Template@2x.png")
    for k, a in enumerate(sync_frames):
        p = write(f"tray/macos/tray-sync-{k}Template.svg", svg(32, 32, tray_glyph("sync", "#000000", alphas=a)))
        png(p, 16, f"tray/macos/tray-sync-{k}Template.png")
        png(p, 32, f"tray/macos/tray-sync-{k}Template@2x.png")

    # 2) Windows / Linux: full-colour, one set for dark panels, one for light panels, with badges.
    for panel, color in (("dark-panel", PAPER), ("light-panel", INK)):
        for s in states:
            p = write(f"tray/{panel}/tray-{s}.svg", svg(32, 32, tray_glyph(s, color)))
            for size in (16, 22, 32):
                png(p, size, f"tray/{panel}/png/tray-{s}-{size}.png")
        for k, a in enumerate(sync_frames):
            p = write(f"tray/{panel}/tray-sync-{k}.svg", svg(32, 32, tray_glyph("sync", color, alphas=a)))
            for size in (16, 32):
                png(p, size, f"tray/{panel}/png/tray-sync-{k}-{size}.png")
        # Count badges: legible from 22px up. At 16px use the dot badge instead.
        for label in [str(i) for i in range(1, 10)] + ["9+"]:
            name = label.replace("+", "plus")
            p = write(f"tray/{panel}/tray-needs-{name}.svg", svg(32, 32, tray_glyph("needs", color, badge=label)))
            for size in (22, 32):
                png(p, size, f"tray/{panel}/png/tray-needs-{name}-{size}.png")
        p = write(f"tray/{panel}/tray-needs-dot.svg", svg(32, 32, tray_glyph("needs", color, badge="")))
        for size in (16, 22, 32):
            png(p, size, f"tray/{panel}/png/tray-needs-dot-{size}.png")
        p = write(f"tray/{panel}/tray-error-badge.svg", svg(32, 32, tray_glyph("needs", color, badge="!", badge_color=ALERT)))
        for size in (22, 32):
            png(p, size, f"tray/{panel}/png/tray-error-badge-{size}.png")


# ---------------------------------------------------------------- Windows taskbar overlay (16 grid)

def overlays():
    for label in [str(i) for i in range(1, 10)] + ["9+", "!"]:
        name = {"9+": "9plus", "!": "error"}.get(label, label)
        fill = ALERT if label == "!" else INDIGO
        size = 9.5 if len(label) == 1 else 7.5
        d, _ = text_path(label, "bold", size, 8, 8 + size * 0.36, tracking=-0.03, anchor="middle")
        body = (f'<circle cx="8" cy="8" r="7.5" fill="{fill}"/>'
                f'<circle cx="8" cy="8" r="7.5" fill="none" stroke="#FFFFFF" stroke-opacity=".9" stroke-width="1"/>'
                f'<path fill="#FFFFFF" d="{d}"/>')
        p = write(f"overlay/overlay-{name}.svg", svg(16, 16, body))
        png(p, 16, f"overlay/overlay-{name}-16.png")
        png(p, 32, f"overlay/overlay-{name}-32.png")


def main():
    if not shutil.which("rsvg-convert"):
        raise SystemExit("rsvg-convert not found (librsvg2-bin)")
    app_icon()
    marks()
    lockups()
    tray()
    overlays()
    print("done:", HERE)


if __name__ == "__main__":
    main()
