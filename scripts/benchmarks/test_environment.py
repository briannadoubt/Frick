"""A cached checkout must not masquerade as the published release."""
import json
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest

from environment import COMMIT, INTEGRITY, URL, VERSION, verify


class EnvironmentTests(unittest.TestCase):
    def setUp(self):
        tmp = TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.app = Path(tmp.name)
        package = self.app / "node_modules/@fricken/client"
        package.mkdir(parents=True)
        (package / "package.json").write_text(json.dumps({"version": VERSION}))
        (self.app / "package.json").write_text(json.dumps({"dependencies": {"@fricken/client": VERSION}}))
        (self.app / "pnpm-lock.yaml").write_text(
            f"  '@fricken/client@{VERSION}':\n    resolution: {{integrity: {INTEGRITY}}}\n")
        names = ("frick-schema", "frick-codegen")
        (self.app / "Cargo.toml").write_text("[dependencies]\n" + "".join(
            f'{n} = {{git="{URL}",tag="{VERSION}",version="={VERSION}"}}\n' for n in names))
        (self.app / "Cargo.lock").write_text("".join(
            f'[[package]]\nname="{n}"\nversion="{VERSION}"\nsource="git+{URL}?tag={VERSION}#{COMMIT}"\n'
            for n in names))

    def test_pin(self):
        verify(self.app, VERSION, INTEGRITY)

    def test_unexpected_commit(self):
        path = self.app / "Cargo.lock"
        path.write_text(path.read_text().replace(COMMIT, "deadbeef"))
        with self.assertRaisesRegex(ValueError, "published tag"):
            verify(self.app, VERSION, INTEGRITY)

    def test_wrong_tarball(self):
        with self.assertRaisesRegex(ValueError, "integrity mismatch"):
            verify(self.app, VERSION, "sha512-other")
