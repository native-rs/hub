"""Verify the actual status in the installed app, independent of the action or IPC."""
import json
import subprocess
import sys
from pathlib import Path

from PIL import Image, ImageOps

root = Path(sys.argv[1])
out = root / "verification"
out.mkdir()
results = {}
providers = {
  "upgrade-opted-in": {
    "live-release": ("системная", "отпущена"),
    "live-reacquire": ("системная", "активна"),
  },
  "upgrade-default": {"no-consent-on": ("клавиша", "не назначена")},
  "fresh": {"no-consent-on": ("клавиша", "не назначена")},
}
for provider, phases in providers.items():
    directory = root / f"public-srez-{provider}"
    for phase, words in phases.items():
        matches = list(directory.rglob(f"{phase}-status.png"))
        if len(matches) != 1:
            raise SystemExit(f"{provider}/{phase}: missing or duplicate actual screenshot")
        with Image.open(matches[0]) as image:
            if image.size != (1024, 720):
                raise SystemExit(f"{provider}/{phase}: wrong client area {image.size}")
            crop = ImageOps.grayscale(image.crop((0, 665, 1024, 720))).resize((3072, 165))
            name = out / f"{provider}-{phase}.png"
            crop.save(name)
        raw = subprocess.check_output(
            ["tesseract", str(name), "stdout", "-l", "rus+eng", "--psm", "11"],
            text=True,
        )
        text = " ".join(raw.lower().replace("ё", "е").split())
        results[f"{provider}/{phase}"] = {"visible": text, "checks": {word: word in text for word in words}}
report = json.dumps(results, ensure_ascii=False, indent=2)
(out / "results.json").write_text(report, encoding="utf-8")
print(report)
if not all(all(result["checks"].values()) for result in results.values()):
    raise SystemExit("One or more true Hub status messages were not present in the screenshot.")
