"""make_update_feed.py with a signer of our own in place of Tauri's: no key and no network."""
import base64
import json
import os
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

import make_update_feed

CONFIG = json.loads((make_update_feed.ROOT / "apps/studio-window/tauri.conf.json").read_text())
VERSION = CONFIG["version"]
PUBLIC = CONFIG["plugins"]["updater"]["pubkey"]

# Signs as `tauri signer sign` does, with the key whose id the "private key" file holds.
SIGNER = """
import base64, sys
from pathlib import Path
args = sys.argv[1:]
option = lambda name: args[args.index(name) + 1]
key = bytes.fromhex(Path(option("--private-key-path")).read_text())
assert args[:2] == ["signer", "sign"] and option("--password") == ""
line = base64.b64encode(b"ED" + key + bytes(64)).decode()
text = f"untrusted comment: x\\n{line}\\ntrusted comment: timestamp:1\\tfile:{Path(args[-1]).name}\\tversion:{option('--app-version')}\\n{line}\\n"
Path(args[-1] + ".sig").write_text(base64.b64encode(text.encode()).decode())
"""
NOTES = """**Fixed: the game on UMD is accepted**
- GT Beyond said "damaged" to `everyone`. See [the issue](https://example.invalid/1).

## More
* Two
- Three
- Four, which is one line too many
"""


class Feed(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.root = Path(folder.name)
        (self.root / "signer.py").write_text(SIGNER)
        (self.root / "notes.md").write_text(NOTES)
        (self.root / "key").write_text(make_update_feed.key_id(PUBLIC).hex())
        self.files = self.root / "files"
        self.files.mkdir()
        self.setup = self.files / f"GT-Beyond-Studio_{VERSION}_x64-setup.exe"
        self.setup.write_bytes(b"MZ")
        (self.files / f"GT-Beyond-Studio_{VERSION}_amd64.AppImage").write_bytes(b"\x7fELF")

    def run_it(self):
        return subprocess.run(
            [sys.executable, make_update_feed.__file__, "--notes", self.root / "notes.md", "--out", self.root / "latest.json",
             "--key", self.root / "key", "--tauri", f"{sys.executable} {self.root / 'signer.py'}", self.files],
            capture_output=True, text=True, env={**os.environ, "PYTHONDONTWRITEBYTECODE": "1"})

    def test_the_feed_names_the_public_files_and_their_signatures(self):
        done = self.run_it()
        self.assertEqual(done.returncode, 0, done.stderr)
        feed = json.loads((self.root / "latest.json").read_text())
        self.assertEqual(feed["version"], VERSION)
        self.assertRegex(feed["pub_date"], r"^\d{4}-\d\d-\d\dT\d\d:\d\d:\d\dZ$")
        self.assertEqual(feed["notes"].splitlines(), [
            "Fixed: the game on UMD is accepted", 'GT Beyond said "damaged" to everyone. See the issue.', "More", "Two", "Three"])
        base = f"https://github.com/JeSaisPaz/GT-Beyond-Studio/releases/download/v{VERSION}/GT-Beyond-Studio_{VERSION}_"
        self.assertEqual({p: f["url"] for p, f in feed["platforms"].items()},
                         {"windows-x86_64": base + "x64-setup.exe", "linux-x86_64": base + "amd64.AppImage"})
        for platform in feed["platforms"].values():
            self.assertIn(f"version:{VERSION}", base64.b64decode(platform["signature"]).decode())
        # Nothing is left beside the files that are published.
        self.assertEqual(len(list(self.files.iterdir())), 2)

    def test_another_key_or_another_version_writes_no_feed(self):
        (self.root / "key").write_text("00" * 8)
        done = self.run_it()
        self.assertIn("is not the key the Studio knows", done.stderr)
        (self.root / "key").write_text(make_update_feed.key_id(PUBLIC).hex())
        self.setup.rename(self.files / "GT-Beyond-Studio_0.0.1_x64-setup.exe")
        done = self.run_it()
        self.assertIn("needs one", done.stderr)
        self.assertFalse((self.root / "latest.json").exists())


if __name__ == "__main__":
    unittest.main()
