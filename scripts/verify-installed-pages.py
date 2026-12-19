"""Reject mislabeled screenshots from the actual installed Hub, not window titles."""
import json
import subprocess
import sys
from pathlib import Path

from PIL import Image, ImageOps

root = Path(sys.argv[1])
expected = {
    "filtered": ("программ", "pack"),
    "details": ("zip", "rar", "закрыть"),
    "restored": ("программ", "pack"),
    "settings": ("оформление", "уведомления", "для hub"),
}
results = {}
for view, words in expected.items():
    with Image.open(root / f"{view}.png") as screenshot:
        if screenshot.size != (1024, 720):
            raise SystemExit(f"{view}: unexpected client size {screenshot.size}")
        enlarged = ImageOps.grayscale(screenshot).resize((2048, 1440))
        runner_input = root / f"{view}-ocr.png"
        enlarged.save(runner_input)
    command = ["tesseract", str(runner_input), "stdout", "-l", "rus+eng", "--psm", "11"]
    try:
        recognized = subprocess.check_output(command, text=True)
    finally:
        runner_input.unlink()
    (root / f"{view}.txt").write_text(recognized, encoding="utf-8")
    text = " ".join(recognized.lower().split())
    result = {word: word in text for word in words}
    if view in ("filtered", "restored"):
        result["not_details_or_settings"] = "закрыть" not in text and "оформление" not in text
    results[view] = result

report = json.dumps(results, ensure_ascii=False, indent=2)
(root / "semantics.json").write_text(report, encoding="utf-8")
print(report)
if not all(all(gates.values()) for gates in results.values()):
    raise SystemExit("The installer opened Hub, but its screenshots did not show the expected pages.")
