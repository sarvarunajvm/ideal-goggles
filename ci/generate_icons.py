#!/usr/bin/env python3
"""Generate original Ideal Goggles geometric technical-display icons.

Design: near-black chassis, thin border frame, sparse warm off-white dot-grid
viewfinder motif, and a single red signal accent dot. No third-party artwork.
"""

from pathlib import Path

from PIL import Image, ImageDraw

BG = (14, 14, 16, 255)  # #0E0E10 near-black
BORDER = (46, 46, 52, 255)  # thin technical hairline
DOT_DIM = (112, 110, 104, 255)  # subtle grid dot
DOT_LIGHT = (244, 242, 237, 255)  # #F4F2ED warm off-white
SIGNAL_RED = (225, 45, 57, 255)  # #E12D39 signal accent


def render_icon(size: int) -> Image.Image:
    # Supersample 4x for crisp anti-aliased circles and borders.
    scale = 4
    s = size * scale
    img = Image.new("RGBA", (s, s), (0, 0, 0, 0))
    draw = ImageDraw.Draw(img)

    pad = int(s * 0.04)
    radius = int(s * 0.14)
    stroke = max(scale, int(s * 0.018))
    draw.rounded_rectangle(
        [pad, pad, s - pad, s - pad],
        radius=radius,
        fill=BG,
        outline=BORDER,
        width=stroke,
    )

    # 7x7 technical dot-grid matrix centered inside the frame.
    grid = 7
    margin = s * 0.19
    step = (s - 2 * margin) / (grid - 1)
    r_dim = max(scale, int(s * 0.022))
    r_ring = max(scale, int(s * 0.036))
    r_signal = max(scale, int(s * 0.048))

    # Original viewfinder/lens corners + subtle cross ring coordinates.
    ring_pts = {
        (1, 1),
        (2, 1),
        (1, 2),
        (5, 1),
        (4, 1),
        (5, 2),
        (1, 5),
        (2, 5),
        (1, 4),
        (5, 5),
        (4, 5),
        (5, 4),
        (3, 2),
        (2, 3),
        (4, 3),
        (3, 4),
    }
    signal_pt = (3, 3)

    for row in range(grid):
        for col in range(grid):
            cx = margin + col * step
            cy = margin + row * step
            if (col, row) == signal_pt:
                draw.ellipse(
                    [cx - r_signal, cy - r_signal, cx + r_signal, cy + r_signal],
                    fill=SIGNAL_RED,
                )
            elif (col, row) in ring_pts:
                draw.ellipse(
                    [cx - r_ring, cy - r_ring, cx + r_ring, cy + r_ring],
                    fill=DOT_LIGHT,
                )
            else:
                draw.ellipse(
                    [cx - r_dim, cy - r_dim, cx + r_dim, cy + r_dim],
                    fill=DOT_DIM,
                )

    return img.resize((size, size), Image.Resampling.LANCZOS)


def main() -> None:
    out_dir = Path(__file__).resolve().parent.parent / "src-tauri" / "icons"
    out_dir.mkdir(parents=True, exist_ok=True)

    master = render_icon(512)
    master.save(out_dir / "icon.png", format="PNG")
    render_icon(32).save(out_dir / "32x32.png", format="PNG")
    render_icon(128).save(out_dir / "128x128.png", format="PNG")
    render_icon(256).save(out_dir / "128x128@2x.png", format="PNG")
    master.save(
        out_dir / "icon.ico",
        format="ICO",
        sizes=[(16, 16), (32, 32), (48, 48), (64, 64), (128, 128), (256, 256)],
    )
    master.save(out_dir / "icon.icns", format="ICNS")
    print(f"Generated original icons in {out_dir}")


if __name__ == "__main__":
    main()
