"""Paints Monet's icon: a water-lily pond in impressionist brush dabs on a
squircle. Writes assets/monet.png (1024) and assets/monet.ico (16-256)."""
import math, random
from PIL import Image, ImageDraw, ImageFilter, ImageChops

S = 1024
random.seed(7)

def lerp(a, b, t): return tuple(int(a[i] + (b[i] - a[i]) * t) for i in range(3))

# Sky-to-water gradient: deep indigo -> violet -> teal.
stops = [(0.0, (22, 14, 70)), (0.45, (94, 48, 150)), (0.75, (36, 120, 160)), (1.0, (18, 70, 110))]
bg = Image.new('RGB', (S, S))
px = bg.load()
for y in range(S):
    t = y / (S - 1)
    for i in range(len(stops) - 1):
        if stops[i][0] <= t <= stops[i + 1][0]:
            c = lerp(stops[i][1], stops[i + 1][1], (t - stops[i][0]) / (stops[i + 1][0] - stops[i][0]))
            break
    for x in range(S):
        # A diagonal sweep so it is not a plain ramp.
        k = 0.12 * math.sin((x + y) / 140.0)
        px[x, y] = tuple(max(0, min(255, int(v * (1 + k)))) for v in c)

img = bg.convert('RGBA')

def layer(): return Image.new('RGBA', (S, S), (0, 0, 0, 0))

def dabs(n, palette, size, alpha, area, angle_jit=0.35, blur=1.2):
    l = layer(); d = ImageDraw.Draw(l)
    for _ in range(n):
        cx = random.uniform(area[0], area[2]); cy = random.uniform(area[1], area[3])
        w = random.uniform(*size); h = w * random.uniform(0.18, 0.4)
        col = random.choice(palette) + (random.randint(*alpha),)
        stroke = Image.new('RGBA', (int(w * 2), int(w * 2)), (0, 0, 0, 0))
        ImageDraw.Draw(stroke).ellipse((w * 0.5, w - h, w * 1.5, w + h), fill=col)
        stroke = stroke.rotate(math.degrees(random.uniform(-angle_jit, angle_jit)), resample=Image.BICUBIC)
        l.alpha_composite(stroke, (int(cx - w), int(cy - w)))
    return l.filter(ImageFilter.GaussianBlur(blur))

water = [(120, 190, 220), (170, 140, 230), (90, 160, 200), (210, 160, 220), (60, 110, 170), (240, 190, 220)]
img.alpha_composite(dabs(900, water, (50, 150), (30, 90), (-40, 380, S + 40, S + 40)))
img.alpha_composite(dabs(260, [(255, 210, 230), (255, 235, 200), (190, 220, 255)], (30, 90), (25, 70), (0, 0, S, 420), 0.5))

def pad(cx, cy, r, tilt, col, edge):
    l = layer(); d = ImageDraw.Draw(l)
    box = (cx - r, cy - r * 0.42, cx + r, cy + r * 0.42)
    d.ellipse(box, fill=col)
    # Notch: a wedge cut toward the viewer's right.
    wedge = [(cx, cy), (cx + r * 1.2, cy - r * 0.25), (cx + r * 1.2, cy + r * 0.05)]
    cut = layer(); ImageDraw.Draw(cut).polygon(wedge, fill=(0, 0, 0, 255))
    a = ImageChops.subtract(l.split()[3], cut.split()[3])
    l.putalpha(a)
    ImageDraw.Draw(l).arc(box, 200, 340, fill=edge, width=5)
    l = l.rotate(tilt, center=(cx, cy), resample=Image.BICUBIC)
    return l

pads = [(250, 760, 190, 8, (46, 150, 96, 255), (140, 230, 170, 255)),
        (770, 820, 170, -10, (34, 130, 110, 255), (120, 215, 190, 255)),
        (560, 880, 140, 4, (60, 165, 100, 255), (160, 235, 170, 255)),
        (120, 900, 110, -6, (30, 120, 90, 255), (110, 200, 150, 255)),
        (900, 700, 100, 14, (50, 150, 110, 255), (150, 225, 180, 255))]
for cx, cy, r, tilt, col, edge in pads:
    shadow = layer(); ImageDraw.Draw(shadow).ellipse((cx - r, cy - r * 0.38 + 14, cx + r, cy + r * 0.5 + 14), fill=(5, 20, 40, 110))
    img.alpha_composite(shadow.filter(ImageFilter.GaussianBlur(14)))
    img.alpha_composite(pad(cx, cy, r, tilt, col, edge))
    img.alpha_composite(dabs(40, [(150, 235, 170), (30, 110, 80), (200, 250, 190)], (20, 60), (40, 90), (cx - r * 0.7, cy - r * 0.2, cx + r * 0.7, cy + r * 0.25), 0.6, 0.8))

# The lotus: layered petals with a glow.
def petal(cx, cy, length, width, ang, col):
    l = layer(); d = ImageDraw.Draw(l)
    pts = []
    for i in range(0, 101):
        t = i / 100
        w = math.sin(t * math.pi) ** 0.8 * width / 2
        pts.append((cx - w, cy - length * t))
    for i in range(100, -1, -1):
        t = i / 100
        w = math.sin(t * math.pi) ** 0.8 * width / 2
        pts.append((cx + w, cy - length * t))
    d.polygon(pts, fill=col)
    # Soft inner highlight.
    hl = layer(); ImageDraw.Draw(hl).ellipse((cx - width * 0.18, cy - length * 0.8, cx + width * 0.18, cy - length * 0.25), fill=(255, 255, 255, 90))
    l.alpha_composite(hl.filter(ImageFilter.GaussianBlur(10)))
    return l.rotate(ang, center=(cx, cy), resample=Image.BICUBIC)

fx, fy = 512, 640
glow = layer(); ImageDraw.Draw(glow).ellipse((fx - 330, fy - 330, fx + 330, fy + 250), fill=(255, 120, 200, 120))
img.alpha_composite(glow.filter(ImageFilter.GaussianBlur(70)))
rows = [(7, 300, 150, 74, (232, 90, 170, 255)), (7, 250, 130, 62, (246, 120, 190, 255)), (5, 205, 110, 50, (255, 160, 210, 255)), (4, 150, 90, 38, (255, 200, 230, 255))]
for count, length, width, spread, col in rows:
    for i in range(count):
        ang = -spread + (2 * spread) * (i / (count - 1)) if count > 1 else 0
        img.alpha_composite(petal(fx, fy, length, width, ang, col))
# Heart of the flower.
core = layer(); ImageDraw.Draw(core).ellipse((fx - 46, fy - 100, fx + 46, fy - 20), fill=(255, 226, 120, 255))
img.alpha_composite(core.filter(ImageFilter.GaussianBlur(3)))
img.alpha_composite(dabs(60, [(255, 245, 190), (255, 200, 90)], (12, 28), (140, 230), (fx - 40, fy - 95, fx + 40, fy - 30), 3.0, 0.6))

# Sparkles: the "crazy" bit.
def sparkle(cx, cy, r, col=(255, 255, 255, 255)):
    l = layer(); d = ImageDraw.Draw(l)
    d.polygon([(cx, cy - r), (cx + r * 0.16, cy - r * 0.16), (cx + r, cy), (cx + r * 0.16, cy + r * 0.16), (cx, cy + r), (cx - r * 0.16, cy + r * 0.16), (cx - r, cy), (cx - r * 0.16, cy - r * 0.16)], fill=col)
    g = l.filter(ImageFilter.GaussianBlur(r * 0.35))
    img.alpha_composite(g); img.alpha_composite(l)
for cx, cy, r in [(770, 250, 78), (240, 200, 46), (860, 440, 34), (150, 470, 28), (610, 130, 30), (420, 310, 22)]:
    sparkle(cx, cy, r)

# Soft vignette + top gloss, then clip to a squircle.
vig = layer(); ImageDraw.Draw(vig).ellipse((-200, -200, S + 200, S + 200), outline=(0, 0, 0, 120), width=200)
img.alpha_composite(vig.filter(ImageFilter.GaussianBlur(90)))
gloss = layer(); ImageDraw.Draw(gloss).ellipse((-150, -520, S + 150, 330), fill=(255, 255, 255, 34))
img.alpha_composite(gloss.filter(ImageFilter.GaussianBlur(6)))

mask = Image.new('L', (S * 2, S * 2), 0); md = ImageDraw.Draw(mask)
n, half = 5.0, S - 8
pts = []
for i in range(720):
    t = i / 720 * 2 * math.pi
    c, s = math.cos(t), math.sin(t)
    x = S + half * math.copysign(abs(c) ** (2 / n), c)
    y = S + half * math.copysign(abs(s) ** (2 / n), s)
    pts.append((x, y))
md.polygon(pts, fill=255)
mask = mask.resize((S, S), Image.LANCZOS)
out = Image.new('RGBA', (S, S), (0, 0, 0, 0))
out.paste(img, (0, 0), mask)
# A fine rim highlight.
rim = layer(); rd = ImageDraw.Draw(rim)
rd.polygon([(x / 2, y / 2) for x, y in pts], outline=(255, 255, 255, 70), width=3)
out.alpha_composite(rim)
out.save('assets/monet.png')
out.save('assets/monet.ico', sizes=[(16, 16), (24, 24), (32, 32), (48, 48), (64, 64), (128, 128), (256, 256)])
print('ok')
