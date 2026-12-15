"""Vẽ icon RCommander: nền xanh bo góc, 2 khung file trên/dưới + khung xem trước bên phải."""
import io
import math
import sys

import cairocffi as cairo
from PIL import Image

OUT = sys.argv[1]


def rrect(cr, x, y, w, h, r):
    r = min(r, w / 2, h / 2)
    cr.new_sub_path()
    cr.arc(x + w - r, y + r, r, -math.pi / 2, 0)
    cr.arc(x + w - r, y + h - r, r, 0, math.pi / 2)
    cr.arc(x + r, y + h - r, r, math.pi / 2, math.pi)
    cr.arc(x + r, y + r, r, math.pi, 3 * math.pi / 2)
    cr.close_path()


def draw(size):
    s = size
    surf = cairo.ImageSurface(cairo.FORMAT_ARGB32, s, s)
    cr = cairo.Context(surf)
    k = s / 256.0
    small = s <= 24

    # nền: hình vuông bo góc, chuyển màu xanh
    m = 8 * k if not small else 0.5
    g = cairo.LinearGradient(0, 0, 0, s)
    g.add_color_stop_rgb(0, 0.18, 0.47, 0.95)
    g.add_color_stop_rgb(1, 0.07, 0.27, 0.70)
    rrect(cr, m, m, s - 2 * m, s - 2 * m, 44 * k if not small else s * 0.18)
    cr.set_source(g)
    cr.fill()

    pad = 34 * k if not small else s * 0.14
    gap = 14 * k if not small else max(1.0, s * 0.07)
    inner_w = s - 2 * pad
    inner_h = s - 2 * pad
    left_w = inner_w * 0.56
    panel_h = (inner_h - gap) / 2
    rad = 10 * k if not small else 1.0

    # 2 khung file (trên / dưới)
    for i in range(2):
        y = pad + i * (panel_h + gap)
        rrect(cr, pad, y, left_w, panel_h, rad)
        cr.set_source_rgb(1, 1, 1)
        cr.fill()
        # thanh đường dẫn (cam ở khung trên = khung đang dùng)
        bar_h = panel_h * 0.22
        rrect(cr, pad, y, left_w, bar_h, rad)
        if i == 0:
            cr.set_source_rgb(1.0, 0.55, 0.2)
        else:
            cr.set_source_rgb(0.80, 0.86, 0.95)
        cr.fill()
        if not small:
            # các dòng file + một dòng đang chọn
            lines = 3 if s >= 48 else 2
            ly0 = y + bar_h + panel_h * 0.12
            lh = (panel_h - bar_h - panel_h * 0.2) / lines
            for j in range(lines):
                ly = ly0 + j * lh
                if i == 0 and j == 1:
                    cr.rectangle(pad + 3 * k, ly - lh * 0.1, left_w - 6 * k, lh * 0.75)
                    cr.set_source_rgb(0.62, 0.80, 1.0)
                    cr.fill()
                # biểu tượng thư mục nhỏ + vạch tên
                fx = pad + 10 * k
                fh = lh * 0.5
                cr.rectangle(fx, ly + lh * 0.02, fh * 1.25, fh)
                cr.set_source_rgb(0.98, 0.76, 0.22)
                cr.fill()
                cr.rectangle(fx + fh * 1.6, ly + fh * 0.3, left_w * (0.55 - 0.12 * (j % 2)), fh * 0.45)
                cr.set_source_rgb(0.55, 0.60, 0.70)
                cr.fill()

    # khung xem trước bên phải (cao hết)
    px = pad + left_w + gap
    pw = inner_w - left_w - gap
    rrect(cr, px, pad, pw, inner_h, rad)
    cr.set_source_rgb(0.93, 0.96, 1.0)
    cr.fill()
    if not small:
        # "trang tài liệu" trong khung xem trước
        dx = px + pw * 0.18
        dw = pw * 0.64
        dy = pad + inner_h * 0.12
        dh = inner_h * 0.62
        rrect(cr, dx, dy, dw, dh, 4 * k)
        cr.set_source_rgb(1, 1, 1)
        cr.fill_preserve()
        cr.set_source_rgb(0.60, 0.70, 0.85)
        cr.set_line_width(max(1.0, 3 * k))
        cr.stroke()
        for j in range(4):
            yy = dy + dh * (0.2 + 0.17 * j)
            cr.rectangle(dx + dw * 0.15, yy, dw * (0.7 if j % 2 == 0 else 0.5), max(1.0, 5 * k))
            cr.set_source_rgb(0.20, 0.45, 0.85 if j == 0 else 0.60)
            cr.fill()
    else:
        cr.rectangle(px + pw * 0.25, pad + inner_h * 0.2, pw * 0.5, max(1.0, s * 0.06))
        cr.set_source_rgb(0.2, 0.45, 0.85)
        cr.fill()

    buf = io.BytesIO()
    surf.write_to_png(buf)
    buf.seek(0)
    return Image.open(buf).convert("RGBA")


sizes = [16, 20, 24, 32, 40, 48, 64, 96, 128, 256]
imgs = {s: draw(s) for s in sizes}
imgs[256].save(f"{OUT}/icon-256.png")
for s in (16, 32, 48):
    imgs[s].save(f"/home/claude/iconwork/icon-{s}.png")
# ICO nhiều cỡ: mỗi cỡ vẽ riêng (sắc nét ở cỡ nhỏ)
imgs[256].save(f"{OUT}/rcommander.ico", format="ICO", sizes=[(s, s) for s in sizes], append_images=[imgs[s] for s in sizes if s != 256])
print("ok")
