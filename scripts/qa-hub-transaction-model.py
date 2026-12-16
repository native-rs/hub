#!/usr/bin/env python3
"""Review-only crash model. No subprocess, network, Win32 registry, or real install.
Run: python3 scripts/qa-hub-transaction-model.py
"""
from hashlib import sha256
import json
import os
from pathlib import Path
import tempfile
import unittest

OWNED = ("files/Hub.exe", "start/Hub.lnk", "arp/native.Hub_is1.json")
IDENTITY = "native.Hub_is1"
OLD = (b"published old payload", b"fixed target + old shortcut metadata",
       b'{"id":"native.Hub_is1","version":"0.6.6","path":"synthetic"}')
NEW = (b"published new payload", b"fixed target + new shortcut metadata",
       b'{"id":"native.Hub_is1","version":"0.6.7","path":"synthetic"}')
EPOCH = (6, 7)


class Denied(Exception):
    pass


class Cut(Exception):
    pass


def encode(obj):
    return json.dumps(obj, sort_keys=True, separators=(",", ":")).encode()


def digest(data):
    return sha256(data).hexdigest()


def force_directory(path):
    fd = os.open(path, os.O_RDONLY | os.O_DIRECTORY)
    try:
        os.fsync(fd)
    finally:
        os.close(fd)


def atomic_write(path, data):
    # The fixture root is a private TemporaryDirectory, one writer, no reparse.
    # This is POSIX instrumentation; it does not prove Windows durability.
    assert path.parent.is_dir()
    with tempfile.NamedTemporaryFile(dir=path.parent, delete=False) as temp:
        temp.write(data)
        temp.flush()
        os.fsync(temp.fileno())
    os.replace(temp.name, path)
    force_directory(path.parent)


class Lab:
    def __init__(self, base: Path, limit=None):
        self.base = base
        self.limit = limit
        self.cuts = []
        self.meta = base / "journal"
        self.prepared = self.meta / "prepared.json"
        self.committed = self.meta / "committed.json"
        self.aborting = self.meta / "aborting.json"
        self.aborted = self.meta / "aborted.json"
        self.watermark = self.meta / "watermark.json"

    def write(self, name, path, data):
        atomic_write(path, data)
        self.cuts.append(name)
        if self.limit == len(self.cuts):
            raise Cut(name)

    def state(self):
        try:
            return tuple((self.base / name).read_bytes() for name in OWNED)
        except OSError as err:
            raise Denied("absent or inaccessible observed state") from err

    def prepare(self, successor=EPOCH[1]):
        if successor != EPOCH[1] or successor <= EPOCH[0] or self.state() != OLD:
            raise Denied("unsupported or stale successor")
        if self.watermark.read_bytes() != encode(EPOCH[0]) or any(
            x.exists() for x in (self.prepared, self.committed, self.aborting, self.aborted)
        ):
            raise Denied("cannot prepare over existing receipt/history")
        # No live changes until the prepared manifest exists durably.
        # These named blobs model same-volume stage + explicit preimage.
        stage = [(side+str(i), self.meta/(side+str(i)), data)
                 for side, values in (("old", OLD), ("next", NEW))
                 for i, data in enumerate(values)]
        pending = []
        for label, blob, data in stage:
            found = self.read(blob)
            if found is None:
                pending.append((label, blob, data))
            elif found != data:
                raise Denied("stage conflict; do not overwrite")
        for label, blob, data in pending:
            self.write(label, blob, data)
        self.write("prepared", self.prepared, self.manifest())

    @staticmethod
    def manifest():
        return encode({"schema": 1, "id": IDENTITY, "from": EPOCH[0], "to": EPOCH[1],
                       "old": list(map(digest, OLD)), "next": list(map(digest, NEW)),
                       "allowlist": OWNED})

    def read(self, path):
        # A corrupt record is not equivalent to not existing.
        try:
            return path.read_bytes()
        except FileNotFoundError:
            return None
        except OSError as err:
            raise Denied("journal inaccessible") from err

    def check(self):
        observed = self.state()
        known = [n for n in range(len(OWNED) + 1) if observed == NEW[:n] + OLD[n:]]
        if len(known) != 1:
            raise Denied("outside owned old/next prefix; no blind restore")
        applied = known[0]
        if self.read(self.prepared) != self.manifest():
            raise Denied("no valid durable PREPARED")
        for side, values in (("old", OLD), ("next", NEW)):
            if any(self.read(self.meta / (side + str(i))) != v for i, v in enumerate(values)):
                raise Denied("staged bytes or preimage changed")
        stamp = digest(self.manifest())
        commit = self.read(self.committed)
        abort = self.read(self.aborting)
        aborted = self.read(self.aborted)
        if (commit is not None and commit != encode({"committed": stamp})) or (
            abort is not None and abort != encode({"aborting": stamp})
        ) or (aborted is not None and aborted != encode({"aborted": stamp})):
            raise Denied("malformed sentinel")
        wm = self.read(self.watermark)
        if (wm not in [encode(n) for n in EPOCH] or (wm == encode(EPOCH[1]) and commit is None)
                or (commit is not None and (abort is not None or applied != len(OWNED)))
                or (aborted is not None and (abort is None or applied != 0))):
            raise Denied("commit state does not match persisted evidence")
        return applied, stamp, commit is not None, abort is not None, aborted is not None

    def resume(self):
        applied, stamp, committed, aborting, aborted = self.check()
        if aborting or aborted:
            raise Denied("rollback intent is durable; cannot switch back to resume")
        if not committed:
            for i in range(applied, len(OWNED)):
                # Model exact per-object compare and swap. Real code must hold
                # handles, reserve writers, and re-check file identity in Windows.
                if self.state() != NEW[:i] + OLD[i:]:
                    raise Denied("concurrent change")
                self.write("replace-" + OWNED[i], self.base / OWNED[i], NEW[i])
            if self.state() != NEW:
                raise Denied("postcondition absent")
            self.write("committed", self.committed, encode({"committed": stamp}))
        if self.read(self.watermark) != encode(EPOCH[1]):
            self.write("watermark", self.watermark, encode(EPOCH[1]))
        self.check()
        return "committed"

    def rollback(self):
        applied, stamp, committed, aborting, aborted = self.check()
        if committed:
            raise Denied("cannot undo committed state")
        if aborted:
            return "aborted"
        if not aborting:
            self.write("aborting", self.aborting, encode({"aborting": stamp}))
        for i in range(applied - 1, -1, -1):
            if self.state() != NEW[:i+1] + OLD[i+1:]:
                raise Denied("changed live state; leave intact")
            # No deletion. All objects existed at prepare; write only an exact
            # owned preimage over its exact known after-image in this fixture.
            self.write("restore-" + OWNED[i], self.base / OWNED[i], OLD[i])
        if self.state() != OLD:
            raise Denied("original state not verified")
        self.write("aborted", self.aborted, encode({"aborted": stamp}))
        return "aborted"


class TestModel(unittest.TestCase):
    def fresh(self):
        d = tempfile.TemporaryDirectory(prefix="native-stage-model-")
        self.addCleanup(d.cleanup)
        base = Path(d.name)
        for directory in ("files", "start", "arp", "journal"):
            (base / directory).mkdir()
        for name, data in zip(OWNED, OLD, strict=True):
            atomic_write(base / name, data)
        atomic_write(base / "files/user-settings", b"untouched in every scenario")
        atomic_write(base / "journal/watermark.json", encode(EPOCH[0]))
        return base

    def snapshot(self, base):
        return {str(p.relative_to(base)): p.read_bytes() for p in base.rglob("*") if p.is_file()}

    def denied(self, action, base):
        before = self.snapshot(base)
        with self.assertRaises(Denied):
            action()
        self.assertEqual(self.snapshot(base), before)

    def drive(self, lab):
        lab.prepare()
        return lab.resume()

    def test_resume_after_every_durable_forward_write(self):
        full = Lab(self.fresh())
        self.assertEqual(self.drive(full), "committed")
        self.assertEqual(len(full.cuts), 12)
        for cut in range(1, len(full.cuts)+1):
            with self.subTest(cut=full.cuts[cut-1]):
                base = self.fresh()
                lab = Lab(base, cut)
                with self.assertRaises(Cut):
                    self.drive(lab)
                new_process = Lab(base)
                if cut < 7:
                    self.assertEqual(new_process.state(), OLD)
                    self.denied(new_process.resume, base)
                    new_process.prepare()
                self.assertEqual(new_process.resume(), "committed")
                self.assertEqual(new_process.state(), NEW)
                self.assertEqual(new_process.resume(), "committed")
                self.denied(new_process.rollback, base)
                self.assertEqual((base/"files/user-settings").read_bytes(), b"untouched in every scenario")

    def test_tamper_causes_no_new_writes_at_every_forward_cut(self):
        for cut in range(1, 13):
            for target in (*OWNED, "journal/old0", "journal/watermark.json"):
                with self.subTest(cut=cut, target=target):
                    base = self.fresh()
                    lab = Lab(base, cut)
                    with self.assertRaises(Cut):
                        self.drive(lab)
                    atomic_write(base / target, b"not ours")
                    restarted = Lab(base)
                    self.denied(restarted.resume, base)
                    self.denied(restarted.rollback, base)

    def test_resume_rollback_after_every_durable_undo_write(self):
        for written in range(4):
            for cut in range(1, written+3):
                with self.subTest(known_prefix=written, rollback_cut=cut):
                    base = self.fresh()
                    with self.assertRaises(Cut):
                        self.drive(Lab(base, 7+written))
                    with self.assertRaises(Cut):
                        Lab(base,cut).rollback()
                    resumed = Lab(base)
                    self.denied(resumed.resume, base)
                    self.assertEqual(resumed.rollback(), "aborted")
                    self.assertEqual(resumed.state(), OLD)
                    self.assertEqual(resumed.rollback(), "aborted")
                    self.assertEqual(resumed.watermark.read_bytes(), encode(EPOCH[0]))

    def test_tamper_causes_no_new_writes_at_every_undo_cut(self):
        for written in range(4):
            for cut in range(1, written+3):
                with self.subTest(known_prefix=written, rollback_cut=cut):
                    base = self.fresh()
                    with self.assertRaises(Cut):
                        self.drive(Lab(base, 7+written))
                    with self.assertRaises(Cut):
                        Lab(base,cut).rollback()
                    atomic_write(base / OWNED[written % len(OWNED)], b"new external version")
                    restarted = Lab(base)
                    self.denied(restarted.resume, base)
                    self.denied(restarted.rollback, base)

    def test_wrong_identity_stale_epoch_and_corrupt_sentinels(self):
        lab = Lab(self.fresh())
        self.denied(lambda: lab.prepare(EPOCH[0]), lab.base)
        lab.prepare()
        atomic_write(lab.prepared, self.manifest_with_foreign_app())
        self.denied(lab.resume, lab.base)
        self.denied(lab.rollback, lab.base)
        for sentinel in ("committed", "aborting", "aborted"):
            candidate = Lab(self.fresh())
            candidate.prepare()
            atomic_write(getattr(candidate,sentinel), b"malformed")
            self.denied(candidate.resume, candidate.base)
            self.denied(candidate.rollback, candidate.base)

    @staticmethod
    def manifest_with_foreign_app():
        m = json.loads(Lab.manifest())
        m["id"] = "foreign.App"
        return encode(m)


if __name__ == "__main__":
    unittest.main(verbosity=2)
