#!/usr/bin/env python3
"""Small consumer-visible cases for the release public check; forbidden bytes are made at run time."""

import tempfile
import unittest
from pathlib import Path

import public_check


class PublicCheck(unittest.TestCase):
    def setUp(self):
        self.temporary = tempfile.TemporaryDirectory()
        self.root = Path(self.temporary.name)
        self.missing_hashes = self.root / "no-hashes.json"

    def tearDown(self):
        self.temporary.cleanup()

    def findings(self, private=()):
        return public_check.check_download(self.root, self.missing_hashes, private)

    def test_clean_programs_and_kit_pass(self):
        (self.root / "gt-studio.exe").write_bytes(b"MZ\x90\x00clean")
        (self.root / "kit/tools/gtts").mkdir(parents=True)
        (self.root / "kit/tools/gtts/gtts.mjs").write_text("// compiler\n")
        self.assertEqual(self.findings(), [])

    def test_private_key_home_path_and_builder_path_are_found(self):
        key = ("-" * 5 + "BEGIN PRIVATE KEY" + "-" * 5).encode()
        (self.root / "kit").mkdir()
        (self.root / "kit/update.key").write_bytes(key)
        (self.root / "gtstudio.exe").write_bytes(b"MZ\x90\x00/home/builder/studio\x00")
        (self.root / "node.exe").write_bytes(b"MZ\x90\x00/private/checkout\x00")
        found = self.findings(["/private/checkout"])
        rules = {(path, rule) for path, rule, _ in found}
        self.assertIn(("kit/update.key", "secret"), rules)
        self.assertIn(("gtstudio.exe", "home-path"), rules)
        self.assertIn(("node.exe", "home-path"), rules)

    def test_game_disc_content_is_not_shipped(self):
        (self.root / "kit").mkdir()
        (self.root / "kit/disc.iso").write_bytes(bytes(0x8001) + b"CD001")
        found = self.findings()
        self.assertIn(("kit/disc.iso", "game-data"), {(path, rule) for path, rule, _ in found})
        self.assertIn(("kit/disc.iso", "game-name"), {(path, rule) for path, rule, _ in found})


if __name__ == "__main__":
    unittest.main()
