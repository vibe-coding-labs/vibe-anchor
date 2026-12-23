#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""把 `tmux capture-pane -p -J` 的纯文本屏幕渲染成 PNG 截图（vibe-anchor anchor 的产物）。

依赖 Pillow 与一个 CJK 字体（默认自动探测 Noto Sans CJK 等）；
Pillow 缺失或没有字体时退回纯 Python PNG 编码（只画卡片底色，不含文字）。
用法：
  tmux capture-pane -p -J -t <session> | python3 render_png.py --out a.png --dir ... --launcher ... --session ... --cols 160 --rows 40
环境变量：
  VIBE_ANCHOR_PNG_STYLE=paper|dark   （默认 paper）
  VA_PNG_FONT=/path/to/font.ttf      （默认自动探测）
"""
import argparse
import os
import struct
import sys
import unicodedata
import zlib

THEMES = {
    "paper": {
        "bg": (250, 249, 246),
        "fg": (38, 42, 48),
        "card": (255, 255, 255),
        "border": (222, 220, 215),
        "muted": (122, 120, 114),
        "bar": (240, 238, 232),
        "bar_fg": (70, 68, 64),
    },
    "dark": {
        "bg": (24, 26, 32),
        "fg": (226, 228, 234),
        "card": (30, 33, 41),
        "border": (52, 56, 68),
        "muted": (140, 146, 160),
        "bar": (36, 40, 50),
        "bar_fg": (190, 194, 204),
    },
}


def auto_font():
    cands = [
        os.environ.get("VA_PNG_FONT", ""),
        "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
        "/usr/share/fonts/truetype/noto/NotoSansCJK-Regular.ttc",
        "/usr/share/fonts/opentype/noto/NotoSansMonoCJK-Regular.ttc",
        "/usr/share/fonts/truetype/noto/NotoSansMono-Regular.ttf",
        "/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf",
        "/usr/share/fonts/truetype/liberation/LiberationMono-Regular.ttf",
    ]
    for p in cands:
        if p and os.path.isfile(p):
            return p
    return None


def sanitize(line):
    """去掉终端控制字符与字体里没有的 Nerd 图标/PUA 字符，避免画出方块。"""
    line = line.replace("\r", "").replace("\t", "  ")
    out = []
    for ch in line:
        cp = ord(ch)
        if cp < 0x20 or cp == 0x7F:
            continue
        if 0xE000 <= cp <= 0xF8FF or 0xF0000 <= cp <= 0x10FFFF:
            continue
        if ch in "⏵⏵▶▸⏵":
            out.append(">")
            continue
        if ch == "❯":
            out.append(">")
            continue
        if ch in "✻✳✶✢∗":
            out.append("*")
            continue
        out.append(ch)
    return "".join(out).rstrip()


def render_with_pillow(screen_text, cols, rows, meta, out_path, theme):
    try:
        from PIL import Image, ImageDraw, ImageFont
    except Exception:
        return False
    font_path = auto_font()
    if not font_path:
        return False
    font_size = 13
    try:
        font = ImageFont.truetype(font_path, font_size)
    except Exception:
        return False
    try:
        cw = max(7, int(round(font.getlength("M"))))
    except Exception:
        cw = 8
    lh = int(font_size * 1.55)

    lines = [sanitize(l) for l in screen_text.split("\n")]
    if len(lines) >= rows:
        lines = lines[:rows]
    while len(lines) < rows:
        lines.append("")

    pad = 16
    header_h = 44
    bar_h = 26
    W = max(cols * cw + pad * 2, 640)
    H = max(header_h + rows * lh + bar_h + pad * 2, 300)
    img = Image.new("RGB", (W, H), theme["bg"])
    d = ImageDraw.Draw(img)

    title = os.path.basename(meta["dir"].rstrip("/")) or meta["dir"]
    d.text((pad, 8), title, fill=theme["fg"], font=font)
    sub = f'{meta["launcher"] or "claude"}  ·  {meta["session"]}  ·  {meta["time"]}'
    d.text((pad, 26), sub, fill=theme["muted"], font=font)

    y0 = header_h + pad
    d.rounded_rectangle(
        [pad - 6, y0 - 6, W - pad + 6, y0 + rows * lh + 6],
        radius=8,
        fill=theme["card"],
        outline=theme["border"],
    )
    for r, line in enumerate(lines):
        if not line.strip():
            continue
        color = theme["fg"]
        stripped = line.strip()
        # 淡化分隔线/提示行
        if stripped and all(c in "─━═-— _|" for c in stripped):
            color = theme["border"]
        elif stripped.startswith((">", "·", "⎿")):
            color = theme["fg"]
        d.text((pad, y0 + r * lh), line, fill=color, font=font)

    d.rectangle([0, H - bar_h - pad, W, H], fill=theme["bar"])
    d.text((pad, H - bar_h - pad + 6), meta["dir"], fill=theme["bar_fg"], font=font)
    img.save(out_path, "PNG")
    return True


def render_raw_png(screen_text, cols, rows, meta, out_path, theme):
    """无 Pillow/字体时的兜底：合法 PNG（纯色卡片），不含文字。"""
    w = max(cols * 8, 640)
    h = max(rows * 16 + 90, 300)
    rows_rgb = []
    for y in range(h):
        if y < 4:
            row = theme["bar"]
        elif y < 60:
            row = theme["bg"]
        elif y > h - 40:
            row = theme["bar"]
        else:
            row = theme["card"]
        rows_rgb.append(bytes(row) * w)

    def chunk(tag, data):
        c = struct.pack(">I", len(data)) + tag + data
        return c + struct.pack(">I", zlib.crc32(tag + data) & 0xFFFFFFFF)

    raw = b"".join(b"\x00" + r for r in rows_rgb)
    png = b"\x89PNG\r\n\x1a\n"
    png += chunk(b"IHDR", struct.pack(">IIBBBBB", w, h, 8, 2, 0, 0, 0))
    png += chunk(b"IDAT", zlib.compress(raw, 6))
    png += chunk(b"IEND", b"")
    with open(out_path, "wb") as f:
        f.write(png)
    return True


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--out", required=True)
    ap.add_argument("--dir", default="")
    ap.add_argument("--launcher", default="")
    ap.add_argument("--session", default="")
    ap.add_argument("--cols", type=int, default=80)
    ap.add_argument("--rows", type=int, default=24)
    ap.add_argument("--time", default="")
    a = ap.parse_args()
    screen_text = sys.stdin.buffer.read().decode("utf-8", errors="replace")
    style = os.environ.get("VIBE_ANCHOR_PNG_STYLE", "paper")
    theme = THEMES.get(style, THEMES["paper"])
    meta = {"dir": a.dir, "launcher": a.launcher, "session": a.session, "time": a.time}
    ok = render_with_pillow(screen_text, a.cols, a.rows, meta, a.out, theme)
    if not ok:
        render_raw_png(screen_text, a.cols, a.rows, meta, a.out, theme)
    print(a.out)


if __name__ == "__main__":
    main()
