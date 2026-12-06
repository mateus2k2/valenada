#!/usr/bin/env python3
"""enhance.py <image> <out_prefix> [x0 y0 x1 y1] -- CLAHE+flat chip-marking enhancer."""
import sys, cv2, numpy as np
img = cv2.imread(sys.argv[1])
if img is None: raise SystemExit("read fail")
prefix = sys.argv[2]
if len(sys.argv) >= 7:
    x0,y0,x1,y1 = (int(v) for v in sys.argv[3:7]); img = img[y0:y1, x0:x1]
img = cv2.resize(img, None, fx=2, fy=2, interpolation=cv2.INTER_CUBIC)
gray = cv2.cvtColor(img, cv2.COLOR_BGR2GRAY)
clahe = cv2.createCLAHE(clipLimit=4.0, tileGridSize=(8,8))
cv2.imwrite(f"/tmp/{prefix}_clahe.png", clahe.apply(gray))
bg = cv2.GaussianBlur(gray.astype(np.float32),(0,0),25)
flat = np.clip((gray/(bg+1e-3))*128,0,255).astype(np.uint8)
cv2.imwrite(f"/tmp/{prefix}_flat.png", clahe.apply(flat))
print("ok", img.shape)
