import os, sys
from concurrent.futures import ProcessPoolExecutor
from PIL import Image, ImageChops, ImageDraw

out, designs, *names = sys.argv[1:]


def check(full):
    name = full.split('+')[0].split('@')[0]
    mine = Image.open(f'{out}/{full}.png').convert('RGB')
    want = f'{designs}/x-{name}.png'
    if not os.path.exists(want):
        return None, f'{full}: no design picture'
    design = Image.open(want).convert('RGB')
    if design.size != mine.size:
        print(f'{full}: size {mine.size}, design {design.size}')
        mine = mine.resize(design.size)
    diff = ImageChops.difference(mine, design).convert('L')
    off = diff.point(lambda v: 255 if v > 24 else 0)
    share = sum(off.histogram()[255:]) / (off.width * off.height) * 100
    w, h = design.size
    rows = []
    small = off.resize((1, h // 8), Image.BOX)
    start = None
    for y in range(small.height + 1):
        hot = y < small.height and small.getpixel((0, y)) > 6
        if hot and start is None:
            start = y
        if not hot and start is not None:
            rows.append(f'{start * 4}-{y * 4}')
            start = None
    cells = off.resize((w // 40, h // 20), Image.BOX)
    spots = [f'{x * 20},{y * 10}' for y in range(cells.height) for x in range(cells.width) if cells.getpixel((x, y)) > 50]
    board = Image.new('RGB', (w * 3 + 40, h + 40), (60, 60, 64))
    red = Image.merge('RGB', (off, Image.new('L', off.size), Image.new('L', off.size)))
    for i, im in enumerate([design, mine, ImageChops.add(red, design.point(lambda v: v // 4))]):
        board.paste(im, (i * (w + 20), 40))
    ImageDraw.Draw(board).text((10, 10), f'{full}: design | app | differences ({share:.2f}%)', fill=(255, 255, 255), font_size=22)
    board.save(f'{out}/{full}-compare.png')
    return share, f'{full}: {share:.2f}% differs; rows (y in points): {", ".join(rows[:14]) or "none"}; spots (x,y): {len(spots)} {" ".join(spots[:8])}'


if __name__ == '__main__':
    with ProcessPoolExecutor(4) as pool:
        for share, line in pool.map(check, names):
            print(line)
