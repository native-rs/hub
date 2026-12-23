"""Verify the actual Russian Hub status from disposable hosted desktop frames."""
import json, re, subprocess, sys, tempfile
from pathlib import Path
from PIL import Image, ImageOps

root = Path(sys.argv[1])
proof = json.loads((root / "evidence.json").read_text(encoding="utf-8-sig"))
if proof.get("result") != "PASS":
    raise SystemExit("Windows scenario did not complete")
family = proof["family"]
evidence = {
    "completed": (24, (0, 665, 1024, 720), r"все обновления установлены"),
    "rechecked": (10, (0, 40, 1024, 170), r"доступных обновлений\s*[:.]?\s*[0о]\b"),
}
if family == "inno":
    evidence["running-inno-refusal"] = (12, (0, 665, 1024, 720), r"часть обновлений не установлена")
for tag, (count, bounds, expected) in evidence.items():
    frames = sorted(root.glob(f"{tag}-*.png"))
    if len(frames) != count:
        raise SystemExit(f"Expected {count} {tag} frames, found {len(frames)}")
    seen = []
    with tempfile.TemporaryDirectory() as work:
        cropfile = Path(work) / "crop.png"
        for frame in frames:
            with Image.open(frame) as whole:
                if whole.size != (1024, 720):
                    raise SystemExit(f"Unknown frame geometry {whole.size}")
                crop = ImageOps.grayscale(whole.crop(bounds))
                crop.resize((crop.width * 3, crop.height * 3)).save(cropfile)
            words = subprocess.check_output(
                ["tesseract", str(cropfile), "stdout", "-l", "rus+eng", "--psm", "11"],
                text=True, stderr=subprocess.DEVNULL,
            )
            observed = " ".join(words.lower().replace("ё", "е").split())
            seen.append(observed)
            if re.search(expected, observed):
                print(f"{family}: {frame.name}: {observed}")
                break
        else:
            raise SystemExit(f"Actual UI did not confirm {tag}: {seen!r}")
