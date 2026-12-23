"""Verify the actual status in the installed app, independent of the action or IPC."""
import json
import subprocess
import sys
from pathlib import Path

from PIL import Image, ImageOps

root = Path(sys.argv[1])
out = root / "verification"
out.mkdir()
current = {
    "00-closed-owner-locked": ("состояние", "не подтверждено"),
    "01-off-with-no-process": ("проверена", "при запуске"),
    "02-on-with-no-consent": ("клавиша", "не назначена"),
    "03-off-releases-live": ("системная", "отпущена"),
    "04-on-reacquires-live": ("системная", "активна"),
}
old = {
    "01-older-routing-off": ("отключена", "управляется в приложении"),
    "02-older-routing-on": ("включена", "управляется в приложении"),
}
results = {}
mismatch = {**current, "05-rejected-owner-mismatch": ("состояние", "не подтверждено")}
extra = {f"stage-{tag}-{family}": mismatch if family == "native" else old
         for tag in ("v0.1.26", "v0.1.27") for family in ("native", "msi", "exe")}
providers = extra if sys.argv[2:] == ["--staged"] else {
    k: (old if k.endswith(("-old", "-inno")) else current) for k in ("clip", "srez", "clip-old", "srez-old", "clip-inno")}
if not sys.argv[2:]:
    providers["clip-099"] = {**current, "05-rejected-owner-mismatch": ("состояние", "не подтверждено")}
    providers["clip-inno-099"] = old
for provider, phases in providers.items():
    directory = root / f"binding-ui-{provider}"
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
        checks = {word: word in text for word in words}
        if phases is old:
            # Even a contradictory second sentence must not imply a verified owner.
            checks.update({f"not {word}": word not in text for word in ("отпущена", "активна")})
        results[f"{provider}/{phase}"] = {"visible": text, "checks": checks}
report = json.dumps(results, ensure_ascii=False, indent=2)
(out / "results.json").write_text(report, encoding="utf-8")
print(report)
if not all(all(result["checks"].values()) for result in results.values()):
    raise SystemExit("One or more true Hub status messages were not present in the screenshot.")
