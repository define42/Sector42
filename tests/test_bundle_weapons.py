"""Small local archives exercise the offline packer without external assets."""
import json
from pathlib import Path
import tempfile
import unittest
import zipfile

from tools.bundle_weapons import bundle


MODEL = "models/weapons2/demo/demo.md3"
HEADER = b"IDP3\x0f\x00\x00\x00" + bytes(100)


class WeaponPackTest(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.source = Path(temp.name) / "in"
        self.output = Path(temp.name) / "web"
        self.source.mkdir()

    def pack(self, name, data):
        with zipfile.ZipFile(self.source / name, "w") as archive:
            for path, content in data.items():
                archive.writestr(path, content)

    def test_patch_order_filter_and_repeatability(self):
        self.pack("z.pk3", {MODEL.upper(): HEADER+b"patch", "LICENSE": b"patch notice"})
        self.pack("a.pk3", {MODEL: HEADER, "COPYING": b"license", "vm/code.qvm": b"ignore",
                            "maps/world.bsp": b"ignore", "music/theme.ogg": b"ignore"})
        self.assertEqual(bundle(self.source, self.output), [MODEL])
        self.assertEqual(json.loads((self.output / "index.json").read_text()), ["weapons.pk3"])
        target = self.output / "weapons.pk3"
        with zipfile.ZipFile(target) as packed:
            self.assertEqual(packed.read(MODEL), HEADER+b"patch")
            self.assertEqual(set(packed.namelist()), {MODEL,"notices/00/copying","notices/01/license"})
        first = target.read_bytes()
        bundle(self.source, self.output)
        self.assertEqual(first, target.read_bytes())

    def test_failed_build_preserves_previous_pack(self):
        self.pack("test.pk3", {MODEL: HEADER})
        bundle(self.source, self.output)
        target = self.output / "weapons.pk3"
        first = target.read_bytes()
        for invalid in [{MODEL:b"bad"}, {"models/weapons2/../bad.md3":HEADER}, {"maps/a.bsp":b""}]:
            self.pack("test.pk3", invalid)
            with self.assertRaises(ValueError):
                bundle(self.source, self.output)
            self.assertEqual(first, target.read_bytes())


if __name__ == "__main__":
    unittest.main()
