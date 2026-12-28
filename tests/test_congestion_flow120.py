from __future__ import annotations

import hashlib
import unittest

from benchmarks.vsl.congestion.flow120 import run


class Flow120Test(unittest.TestCase):
    def test_derived_network_hash(self):
        net = run.flow.sweep.demand_net((run.ROOT / "networks/highM.xml").read_bytes(), run.DEMAND)
        self.assertEqual(hashlib.sha256(net).hexdigest(), run.NET_HASH)

    def test_rust_pairs_and_ports(self):
        jobs = run._rust_jobs()
        self.assertEqual([run._port(j) for j in jobs[:5]], list(range(7581, 7586)))
        self.assertEqual([run._port(j) for j in jobs[5:]], list(range(7586, 7591)))
        for i, (a, b) in enumerate(zip(jobs[:5], jobs[5:]), 1):
            self.assertEqual(a[0], f"rust-108-{i}")
            self.assertEqual(b[0], f"rust-60-{i}")
            self.assertEqual(a[3], b[3])
        java = run._java_jobs(False) + run._java_jobs(True)
        self.assertEqual([run._port(j) for j in java], list(range(7571, 7576)) * 2)

    def test_rust_reference_requires_state_and_prefix(self):
        base = [dict(ms=[10] * 8) for _ in range(5)]
        pulse = [dict(ms=[10] * 8) for _ in range(5)]
        run._check_rust(base + pulse)
        pulse[0]["ms"][0] = 11
        with self.assertRaisesRegex(ValueError, "Rust reference"):
            run._check_rust(base + pulse)
