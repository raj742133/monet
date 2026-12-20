# Poor man's screen recorder: a JPEG of the screen every 0.5 s (no ffmpeg needed).
import sys, time
from PIL import ImageGrab
out, secs = sys.argv[1], int(sys.argv[2])
t0 = time.time(); i = 0
while time.time() - t0 < secs:
    ImageGrab.grab().resize((960, 540)).save(f"{out}/{i:05d}.jpg", quality=60)
    i += 1
    time.sleep(0.5)
