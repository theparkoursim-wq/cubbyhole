"""Puts the gallery's pictures on a pegboard, for the README."""
from pathlib import Path
from PIL import Image, ImageDraw

here = Path(__file__).parent
W, H = 2184, 1204
board = Image.new("RGBA", (W, H), "#8fa3a0")
d = ImageDraw.Draw(board)
for y in range(28, H, 56):
    for x in range(28, W, 56):
        d.ellipse((x - 5, y - 5, x + 5, y + 5), fill="#5f736f")
for name, x, y in [
    ("Clock", 56, 56), ("Tally", 56, 404), ("Break", 56, 856),
    ("Offices", 566, 56), ("Computer", 566, 472), ("Weather", 566, 819),
    ("Calendar", 1082, 56), ("Notes", 1082, 543), ("Stars", 1082, 859),
    ("Traffic", 1588, 526),
]:
    board.alpha_composite(Image.open(here.parent / f"gallery/pictures/{name}.png").convert("RGBA"), (x, y))
ask = Image.open(here / "ask.png").convert("RGBA")
board.alpha_composite(ask, (1588, 56))
mistake = Image.open(here / "mistake.png").convert("RGBA")
board.alpha_composite(mistake, (1588, 822))
board.save(here / "shelf.png")
