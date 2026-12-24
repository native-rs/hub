"""Verify the actual Russian Hub status from disposable hosted desktop frames."""
import json, re, subprocess, sys, tempfile
from pathlib import Path
from PIL import Image, ImageOps

root = Path(sys.argv[1])
proof = json.loads((root / "evidence.json").read_text(encoding="utf-8-sig"))
if proof.get("result") != "PASS":
    raise SystemExit("Windows scenario did not complete")
family = proof["family"]
if len(sys.argv) != 4 or family != sys.argv[2] or proof.get("clip_from") != sys.argv[3]:
    raise SystemExit("Incorrect current history fixture family/baseline")
if proof.get("release_versions", {}).get("clip") != "0.9.12" or proof.get("clip_live_ack_expected") != (family == "native"):
    raise SystemExit("Wrong signed current target or acknowledged family")
evidence = {
    "completed": (24, (0, 665, 1024, 720), r"все обновления установлены"),
    "rechecked": (10, (0, 40, 1024, 170), r"доступных обновлений\s*[:.]?\s*[0о]\b"),
}
if family == "inno":
    evidence["running-inno-refusal"] = (12, (0, 665, 1024, 720), r"часть обновлений не установлена")
    evidence["after-upgrade-inno-clip-on-status"] = (32, (0, 665, 1024, 720), r"связь включена.*управляется в приложении")
    evidence["after-upgrade-inno-clip-off-status"] = (32, (0, 665, 1024, 720), r"связь отключена.*управляется в приложении")
if family == "native":
    if proof["clip_from"] == "0.9.10":
        evidence["disable-clip-status"] = (32, (0, 665, 1024, 720), r"управляется в приложении")
    evidence["after-upgrade-native-clip-on-status"] = (32, (0, 665, 1024, 720), r"системная клавиша активна")
    evidence["after-upgrade-native-clip-off-status"] = (32, (0, 665, 1024, 720), r"системная клавиша отпущена")
for tag, (count, bounds, expected) in evidence.items():
    frames = sorted(root.glob(f"{tag}-*.png"))
    if len(frames) != count:
        raise SystemExit(f"Expected {count} {tag} frames, found {len(frames)}")
    seen = []
    found = None
    negative = tag.startswith("after-upgrade-inno-clip") or (family == "native" and proof["clip_from"] == "0.9.10" and tag == "disable-clip-status")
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
            if negative and re.search(r"системная клавиша (?:активна|отпущена)", observed):
                raise SystemExit(f"Unreviewed family/version visibly gained live acknowledgement: {observed}")
            if re.search(expected, observed) and found is None:
                found = (frame.name, observed)
                if not negative:
                    break
        if found is None:
            raise SystemExit(f"Actual UI did not confirm {tag}: {seen!r}")
        print(f"{family}: {found[0]}: {found[1]}")
