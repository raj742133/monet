"""Contact sheet of burst frames, plus a list of frames that differ a lot
from both neighbours (one-frame flashes): sheet.py dir out.png [cols] [scale]"""
import sys, glob, os
from PIL import Image, ImageChops, ImageStat
d, out = sys.argv[1], sys.argv[2]
cols = int(sys.argv[3]) if len(sys.argv) > 3 else 6
scale = float(sys.argv[4]) if len(sys.argv) > 4 else 0.4
fs = sorted(glob.glob(os.path.join(d, 'f*.png')))
ims = [Image.open(f).convert('RGB') for f in fs]
def diff(a, b): return sum(ImageStat.Stat(ImageChops.difference(a, b)).mean)
for i in range(1, len(ims) - 1):
    a, b = diff(ims[i-1], ims[i]), diff(ims[i], ims[i+1])
    ac = diff(ims[i-1], ims[i+1])
    if a > 4 and b > 4 and ac < min(a, b) * 0.5:
        print('FLASH', os.path.basename(fs[i]), round(a, 1), round(b, 1), 'neighbours differ', round(ac, 1))
w, h = int(ims[0].width * scale), int(ims[0].height * scale)
rows = (len(ims) + cols - 1) // cols
sheet = Image.new('RGB', (cols * w, rows * h), 'red')
for i, im in enumerate(ims):
    sheet.paste(im.resize((w, h)), ((i % cols) * w, (i // cols) * h))
sheet.save(out)
print(len(ims), 'frames')
