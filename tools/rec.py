# Poor man's screen recorder (no ffmpeg needed): saves cropped frames at a fixed rate.
# rec.py outdir seconds fps x0 y0 x1 y1
import sys, time
from PIL import ImageGrab
out, secs, fps = sys.argv[1], float(sys.argv[2]), float(sys.argv[3])
box = tuple(int(v) for v in sys.argv[4:8]) if len(sys.argv) > 7 else None
import os; os.makedirs(out, exist_ok=True)
t0 = time.time(); i = 0
while time.time() - t0 < secs:
    t = time.time()
    ImageGrab.grab(bbox=box, all_screens=False).save(f"{out}/{i:05d}.png")
    i += 1
    time.sleep(max(0, 1 / fps - (time.time() - t)))
print(i, "frames")
