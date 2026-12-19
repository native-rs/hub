"""Read the actual client pixels, not window titles or artifact names."""
import json,re,subprocess,sys
from pathlib import Path
from PIL import Image,ImageOps
root=Path(sys.argv[1])
result={}
for rev in ("release","candidate"):
    identity=json.loads((root/(rev+".json")).read_text(encoding="utf-8-sig"))
    assert identity["foreground_same_window"] is True, identity
    for view in ("filtered","details","restored","settings"):
        with Image.open(root/f"{rev}-{view}.png") as im:
            assert im.size==(1024,720)
            im=ImageOps.grayscale(im).resize((2048,1440))
            out=root/f"{rev}-{view}-ocr.png"
            im.save(out)
        t=subprocess.check_output(["tesseract",str(out),"stdout","-l","rus+eng","--psm","11"],text=True)
        out.unlink()
        (root/f"{rev}-{view}.txt").write_text(t,encoding="utf-8")
        compact=" ".join(t.lower().split())
        if view=="settings":
            gates=[("appearance","оформление"),("notifications","уведомления"),("app_only","для hub")]
        elif view=="details":
            gates=[("archive_format","zip"),("ordinary_close","закрыть"),("archive_reading","rar")]
        else:
            assert "закрыть" not in compact and "оформление" not in compact,(rev,view,compact)
            gates=[("catalog","программ"),("pack","pack")]
        result[f"{rev}-{view}"]={key:(word in compact) for key,word in gates}
(root/"semantics.json").write_text(json.dumps(result,ensure_ascii=False,indent=2))
for k,bs in result.items():
    if not all(bs.values()):
        print((root/(k+".txt")).read_text()); raise SystemExit(f"{k}: {bs}")
print(json.dumps(result,ensure_ascii=False,indent=2))
