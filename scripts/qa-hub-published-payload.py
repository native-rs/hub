"""Read the pinned 0.6.7 Preview payload without executing Setup; this Hub.exe is
byte-identical to the official stable payload according to the package build."""
import hashlib
import json
from pathlib import Path
import struct
import subprocess
import sys

SETUP = "6fad51c4d6956f5c1524beb84625ea1ae7104f5bdf43374db3ac105b21fab438"
HUB = "170a987237ef2be4fcfdfe0df46a28fca1416b913c3364edf06c342c2ec0eefb"

original, out = map(Path, sys.argv[1:3])
data = original.read_bytes()
assert len(data) == 19108176 and hashlib.sha256(data).hexdigest() == SETUP
payload_size, manifest_size = struct.unpack_from("<QI", data, len(data)-52)
assert data[-8:] == b"NATIVE\x01\0" and 0 < manifest_size < 4096 and payload_size > 0
assert payload_size + manifest_size + 52 < len(data)
manifest_at = len(data) - 52 - manifest_size
payload_at = manifest_at - payload_size
assert hashlib.sha256(data[payload_at:-52]).digest() == data[-40:-8]
m = json.loads(data[manifest_at:-52])
assert (m["id"],m["version"],m["exe"],m["arp"]) == (
    "native.hub","0.6.7","Hub.exe","native.Hub.Preview_is1"
)
plain = subprocess.run(
    ["zstd", "-d", "-q", "--stdout"], input=data[payload_at:manifest_at],
    capture_output=True, check=True
).stdout
assert 0 < len(plain) < 70_000_000
i = 0
files = {}
while i < len(plain):
    n, = struct.unpack_from("<H", plain, i)
    i += 2
    name = plain[i : i+n].decode("utf-8")
    i += n
    length, = struct.unpack_from("<Q", plain, i)
    i += 8
    assert name in {"Hub.exe", "gpui-apache.txt"} and name not in files and i+length <= len(plain)
    files[name] = plain[i : i+length]
    i += length
hub = files["Hub.exe"]
assert hub.startswith(b"MZ") and hashlib.sha256(hub).hexdigest() == HUB
out.mkdir()
(out / "Hub.exe").write_bytes(hub)
print("Hub.exe SHA-256", HUB)
