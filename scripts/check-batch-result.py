"""Read the real GPUI footer, not a result embedded in the fixture."""
from pathlib import Path
import json
import subprocess
import sys
import tempfile
from PIL import Image, ImageOps

root = Path(sys.argv[1])
proof = json.loads((root / "proof.json").read_text(encoding="utf-8-sig"))
if proof.get("result") != "PASS":
    raise SystemExit("Missing successful Windows proof")
frames = sorted(root.glob("result-*.png"))
if len(frames) != 24:
    raise SystemExit("Missing Hub completion samples")
with tempfile.TemporaryDirectory() as tmp:
    image_path = Path(tmp) / "footer.png"
    for frame in frames:
        with Image.open(frame) as image:
            if image.size != (1024, 720):
                raise SystemExit(f"Unexpected client geometry: {image.size}")
            crop = ImageOps.grayscale(image.crop((0, 665, 1024, 720))).resize((3072, 165))
            crop.save(image_path)
        raw = subprocess.check_output(["tesseract", str(image_path), "stdout", "-l", "rus+eng", "--psm", "11"], text=True)
        visible = " ".join(raw.lower().replace("ё", "е").split())
        if "все обновления установлены" in visible:
            print(frame.name, visible)
            break
    else:
        raise SystemExit("No visible all-updates-installed message on the installed Hub")
