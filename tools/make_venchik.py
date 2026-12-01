"""Cuts Venchik's poses out of the sticker sheets into sprite strips for the panel (4 frames of 240 px, WebP with alpha).

    python tools/make_venchik.py <folder with the sheets> [panel/src/venchik]

The sheets are not part of the repository. Boxes are in thousandths of the sheet side.
"""
import glob
import os
import sys

import numpy as np
from PIL import Image
from scipy import ndimage

SIDE = 240
PAD = 6
# state -> list of poses: (sheet index in name order, box)
POSES = {
    'sleep': [(0, (640, 705, 965, 960))],
    'calm': [(4, (770, 25, 955, 250))],
    'happy': [(4, (740, 730, 985, 965)), (2, (525, 735, 725, 960))],
    'hot': [(4, (258, 495, 450, 705))],
    'alarm': [(2, (55, 515, 262, 725))],
    'call': [(0, (635, 380, 958, 652))],
}


def cut(sheet, box):
    """Pose with the white paper turned into transparency; the inside of the outline stays as it is."""
    w, h = sheet.size
    c = sheet.crop((box[0] * w // 1000, box[1] * h // 1000, box[2] * w // 1000, box[3] * h // 1000))
    a = np.asarray(c.convert('RGB')).astype(float)
    light = a.min(axis=2) > 200
    green = (a[:, :, 1] > 150) & (a[:, :, 1] - a[:, :, 0] > 40)
    # paper and glow reached from the border; the dark outline stops the flood
    lab, _ = ndimage.label(light | green)
    edge = set(np.unique(np.concatenate([lab[0], lab[-1], lab[:, 0], lab[:, -1]]))) - {0}
    out = np.isin(lab, list(edge))
    out = ndimage.binary_dilation(out, iterations=1)
    alpha = np.ones(out.shape)
    k = 1 - a.min(axis=2) / 255
    alpha[out] = np.clip(k[out] * 1.15, 0, 1)
    alpha[alpha < 0.06] = 0
    safe = np.where(alpha > 0.01, alpha, 1)[:, :, None]
    rgb = np.where(out[:, :, None], np.clip((a - (1 - alpha[:, :, None]) * 255) / safe, 0, 255), a)
    img = Image.fromarray(np.dstack([rgb, alpha * 255]).astype('uint8'), 'RGBA')
    return img.crop(img.getbbox())


def frame(pose, sx=1.0, sy=1.0, dx=0, rot=0.0):
    """Pose on the 240 px square, standing on its lower edge."""
    room = SIDE - 2 * PAD
    f = min(room / pose.width, room / pose.height) * 0.97
    p = pose.resize((max(1, round(pose.width * f * sx)), max(1, round(pose.height * f * sy))), Image.LANCZOS)
    if rot:
        p = p.rotate(rot, Image.BICUBIC, expand=True)
    out = Image.new('RGBA', (SIDE, SIDE))
    out.alpha_composite(p, (max(0, (SIDE - p.width) // 2 + dx), max(0, SIDE - PAD - p.height)))
    return out


def frames(state, poses):
    p = poses[0]
    if state == 'happy':
        return [frame(p), frame(p, 1.02, 0.97), frame(poses[1]), frame(poses[1], 1.02, 0.97)]
    if state == 'alarm':
        return [frame(p, dx=-3), frame(p, 1.0, 1.0, 3), frame(p, 0.99, 1.02, -2, 1.5), frame(p, 0.99, 1.02, 2, -1.5)]
    if state == 'hot':
        return [frame(p), frame(p, 1.01, 0.985), frame(p, 1.025, 0.965), frame(p, 1.01, 0.985)]
    return [frame(p), frame(p, 1.003, 0.992), frame(p, 1.008, 0.982), frame(p, 1.003, 0.992)]


def main():
    sheets = sorted(glob.glob(os.path.join(sys.argv[1], '*.png')))
    target = sys.argv[2] if len(sys.argv) > 2 else os.path.join(os.path.dirname(__file__), '..', 'panel', 'src', 'venchik')
    os.makedirs(target, exist_ok=True)
    for state, poses in POSES.items():
        cuts = [cut(Image.open(sheets[i]).convert('RGB'), box) for i, box in poses]
        strip = Image.new('RGBA', (SIDE * 4, SIDE))
        for i, f in enumerate(frames(state, cuts)):
            strip.paste(f, (i * SIDE, 0))
        path = os.path.join(target, state + '.webp')
        strip.save(path, 'WEBP', quality=78, alpha_quality=85, method=6)
        print(f'{state}: {os.path.getsize(path) / 1024:.1f} KB')


main()
