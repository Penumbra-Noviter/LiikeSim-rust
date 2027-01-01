from __future__ import annotations

import hashlib
import subprocess
import tempfile
import unittest
import zipfile
from pathlib import Path

from scripts.package_research import baseline_files, write_baselines


class BaselinesPackageTest(unittest.TestCase):
    def test_baselines_archive_carries_the_gate_inputs(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            repo = Path(tmp) / "repo"
            (repo / "runs" / "orig_sock_highM").mkdir(parents=True)
            (repo / "VERSION").write_text("9.9\n", encoding="utf8")
            (repo / "runs" / "highM_decoded.xml").write_bytes(b"net")
            out = Path(tmp) / "dist"
            with self.assertRaises(FileNotFoundError) as caught:
                write_baselines(repo, out)
            self.assertIn("runs/orig_sock_highM/traj.csv", str(caught.exception))
            trajectory = repo / "runs" / "orig_sock_highM" / "traj.csv"
            trajectory.write_bytes(b"a,b\n1,2\n")
            git = ["git", "-C", str(repo)]
            for command in (["init", "-q"], ["add", "."],
                            ["-c", "user.name=t", "-c", "user.email=t@example.com", "commit", "-q", "-m", "init"]):
                subprocess.run([*git, *command], check=True, capture_output=True)
            path = write_baselines(repo, out)
            self.assertEqual(path.name, "liikesim-baselines-9.9.zip")
            prefix = "liikesim-baselines-9.9/"
            payload = {"runs/highM_decoded.xml": b"net", "runs/orig_sock_highM/traj.csv": b"a,b\n1,2\n"}
            with zipfile.ZipFile(path) as archive:
                self.assertEqual(sorted(archive.namelist()), sorted(
                    prefix + name for name in ("BUILD_INFO.txt", "SHA256SUMS.txt", *baseline_files())))
                for name, data in payload.items():
                    self.assertEqual(archive.read(prefix + name), data)
                sums = archive.read(prefix + "SHA256SUMS.txt").decode()
                self.assertIn(b"git commit: ", archive.read(prefix + "BUILD_INFO.txt"))
            expected = "".join(f"{hashlib.sha256(data).hexdigest()}  {name}\n"
                               for name, data in sorted(payload.items()))
            self.assertIn(expected, sums)
            before = path.read_bytes()
            with self.assertRaises(FileExistsError):
                write_baselines(repo, out)
            self.assertEqual(path.read_bytes(), before)
            fresh = Path(tmp) / "dist-existing"
            fresh.mkdir()
            (fresh / "neighbor.txt").write_bytes(b"kept")
            self.assertEqual(write_baselines(repo, fresh).parent, fresh)
            self.assertEqual((fresh / "neighbor.txt").read_bytes(), b"kept")
            (repo / "VERSION").write_text("10.0\n", encoding="utf8")
            with self.assertRaises(RuntimeError):
                write_baselines(repo, Path(tmp) / "dist-dirty")


if __name__ == "__main__":
    unittest.main()
