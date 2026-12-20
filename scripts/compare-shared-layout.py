"""Compare rendered, installed Hub against the verified previous release on the same display."""
import json
from pathlib import Path
import sys

raw, evidence = map(Path, sys.argv[1:])
# Skip animated cursor and the input caret, version/status footer and taskbar.
ROIS = {"mark_and_title": (16, 5, 194, 34), "navigation": (12, 88, 192, 530),
        "catalog_and_actions": (222, 90, 1006, 480)}

# The 0.6.9 baseline is drawn in Segoe and the candidate in Inter: glyphs differ, the layout must not.
GLYPHS = 0.05

def img(name):
    p = (raw / (name + ".bgra")).read_bytes()
    if len(p) != 1024 * 720 * 4: raise ValueError("unexpected client size")
    return p

def compare(a, b, rect):
    x0,y0,x1,y1=rect
    count=0
    for y in range(y0,y1):
        for p in range((y*1024+x0)*4,(y*1024+x1)*4,4):
            if max(abs(a[p+i]-b[p+i]) for i in range(3))>8: count+=1
    return count, (x1-x0)*(y1-y0)

result={}
for theme in ("light","dark"):
    for state in ("on","off"):
        a,b=(img(f"{v}-{theme}-{state}") for v in ("released","candidate"))
        for zone,box in ROIS.items():
            n,total=compare(a,b,box)
            result[f"{theme}-{state}-{zone}"]={"different":n,"total":total,"fraction":n/total}
for v in ("released","candidate"):
    for th in ("light","dark"):
        n,_=compare(img(f"{v}-{th}-on"),img(f"{v}-{th}-off"),ROIS["catalog_and_actions"])
        result[f"{v}-{th}-enabled_vs_disabled"]={"different":n}
    n,_=compare(img(f"{v}-dark-on"),img(f"{v}-light-on"),ROIS["navigation"])
    result[f"{v}-theme_control"]={"different":n}
(evidence/"comparison.json").write_text(json.dumps(result,indent=2),encoding="utf-8")
print(json.dumps(result,indent=2))
for key,value in result.items():
    if "fraction" in value and value["fraction"]>GLYPHS: raise SystemExit("Visible new difference: "+key)
    if key.endswith("enabled_vs_disabled") and value["different"]<40: raise SystemExit("Disabled fixture not visibly different: "+key)
    if key.endswith("theme_control") and value["different"]<10000: raise SystemExit("Independent themes not rendered: "+key)
