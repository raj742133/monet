"""Drives Monet over a flat backdrop and keeps every frame, to catch
split-second glitches: glitch.py outdir. Writes strips per action."""
import ctypes, os, sys, threading, time
import numpy as np, cv2
from PIL import ImageGrab
u = ctypes.windll.user32; u.SetProcessDPIAware()
MARK = 0x4D4F4E54
def key(v, up): u.keybd_event(v, 0, 2 if up else 0, ctypes.c_void_p(MARK))
def win(): key(0x5B, 0); key(0x5B, 1)
def winn(): key(0x5B, 0); key(0x4E, 0); key(0x4E, 1); key(0x5B, 1)
def esc(): key(0x1B, 0); key(0x1B, 1)
def move(x, y): u.SetCursorPos(x, y); u.mouse_event(1, 1, 0, 0, 0); u.mouse_event(1, -1, 0, 0, 0)
def click(x, y): move(x, y); time.sleep(.05); u.mouse_event(2, 0, 0, 0, 0); time.sleep(.03); u.mouse_event(4, 0, 0, 0, 0)
steps = [
 ('shade-open', winn, 1.0), ('hover-tile', lambda: move(1565, 388), 1.2), ('hover-off', lambda: move(1600, 900), .6),
 ('sheet', lambda: click(1565, 388), 1.0), ('sheet-back', esc, .8), ('sound', lambda: click(1842, 293), 1.0),
 ('shade-close', winn, 1.0), ('launcher-open', win, 1.0), ('launcher-close', win, 1.0),
 ('shade-again', winn, .25), ('shade-interrupt', winn, .9),
 ('dock-hover', lambda: move(960, 1079), .5), ('dock-up', lambda: move(960, 1040), .6), ('dock-item', lambda: move(1010, 1040), .8), ('dock-leave', lambda: move(500, 500), 1.2),
 ('island-hover', lambda: move(960, 6), 1.2), ('island-leave', lambda: move(500, 500), 1.5),
]
out = sys.argv[1]; os.makedirs(out, exist_ok=True)
frames, now, done = [], ['idle'], False
def run():
    global done
    move(500, 500); time.sleep(1.5)
    for n, f, t in steps:
        now[0] = n; f(); time.sleep(t)
    done = True
th = threading.Thread(target=run); t0 = time.time(); th.start()
while not done:
    a = np.asarray(ImageGrab.grab()); frames.append((now[0], time.time() - t0, a[::2, ::2, ::-1].copy()))
print(len(frames), 'frames', round(len(frames) / (time.time() - t0), 1), 'fps')
groups = {}
for n, t, f in frames: groups.setdefault(n, []).append((t, f))
prev = None
for n, fs in groups.items():
    keep = [fs[0]]
    for t, f in fs[1:]:
        if cv2.absdiff(f, keep[-1][1]).max() > 14: keep.append((t, f))
    tiles = []
    for t, f in keep[:20]:
        s = cv2.resize(f, (480, 270), interpolation=cv2.INTER_AREA)
        cv2.putText(s, f'{n} {t - fs[0][0]:.2f}', (150, 150), 0, .45, (0, 0, 0), 1); tiles.append(s)
    while len(tiles) % 5: tiles.append(np.zeros_like(tiles[0]))
    cv2.imwrite(f'{out}/{n}.png', np.vstack([np.hstack(tiles[i:i+5]) for i in range(0, len(tiles), 5)]))
    print(n, len(fs), 'changed', len(keep))

