"""Distance bins and table comparison for T-998 wireless experiments."""
from __future__ import annotations

import math

__all__ = ["BIN_M", "BinAccumulator", "aggregate_rows", "bin_of", "format_probe_table",
           "parse_probe_table", "merge_tables", "compare_tables", "tables_equal"]
BIN_M = 10.0
HEADER = "bin_start_m bin_end_m attempts accepted accept_rate mean_delay_us"


def bin_of(x: float, y: float, rsu_x: float, rsu_y: float, bin_m: float = BIN_M) -> tuple[float, int]:
    """Return ``(distance_m, bin_index)`` from a position to the RSU; reject non-finite inputs."""
    if not all(math.isfinite(v) for v in (x, y, rsu_x, rsu_y, bin_m)) or bin_m <= 0:
        raise ValueError("invalid position or bin width")
    d = math.hypot(x - rsu_x, y - rsu_y)
    return d, int(math.floor(d / bin_m))


class BinAccumulator:
    """Count attempts and accepted BSMs per send-time distance bin."""

    def __init__(self, rsu_x: float, rsu_y: float, bin_m: float = BIN_M) -> None:
        """Initialize an accumulator at the RSU position with the given bin width."""
        if not (math.isfinite(rsu_x) and math.isfinite(rsu_y) and math.isfinite(bin_m) and bin_m > 0):
            raise ValueError("invalid RSU position or bin width")
        self.rsu_x, self.rsu_y, self.bin_m = rsu_x, rsu_y, bin_m
        self._attempts: dict[int, int] = {}
        self._accepted: dict[int, int] = {}
        self._delay: dict[int, float] = {}

    def add_attempt(self, x: float, y: float) -> int:
        """Record one send attempt at ``(x, y)`` and return its bin index."""
        b = bin_of(x, y, self.rsu_x, self.rsu_y, self.bin_m)[1]
        self._attempts[b] = self._attempts.get(b, 0) + 1
        return b

    def add_received(self, x: float, y: float, delay_s: float) -> int:
        """Record one accepted BSM with a non-negative finite delay; return its bin index."""
        if not math.isfinite(delay_s) or delay_s < 0:
            raise ValueError(f"invalid reception delay: {delay_s!r}")
        b = bin_of(x, y, self.rsu_x, self.rsu_y, self.bin_m)[1]
        self._accepted[b] = self._accepted.get(b, 0) + 1
        self._delay[b] = self._delay.get(b, 0.0) + delay_s
        return b

    def rows(self) -> list[dict]:
        """Return sorted per-bin rows with attempts, accepted, accept_rate and mean delay."""
        out = []
        for b in sorted(set(self._attempts) | set(self._accepted)):
            a, k = self._attempts.get(b, 0), self._accepted.get(b, 0)
            out.append({"bin_start": b * self.bin_m, "bin_end": (b + 1) * self.bin_m,
                        "attempts": a, "accepted": k,
                        "accept_rate": k / a if a > 0 else None,
                        "mean_delay_us": self._delay[b] / k * 1e6 if k > 0 else None})
        return out


def format_probe_table(rows: list[dict], *, mode: str, rsu: str, end_time: float, dt: float,
                       bin_m: float = BIN_M) -> str:
    """Render probe rows as the canonical text table consumed by :func:`parse_probe_table`."""
    lines = [f"# mode={mode} rsu={rsu} end_time={end_time} dt={dt} bin_m={bin_m}", HEADER]
    for r in rows:
        rate = "na" if r["accept_rate"] is None else f"{r['accept_rate']:.6f}"
        delay = "na" if r["mean_delay_us"] is None else f"{r['mean_delay_us']:.3f}"
        lines.append(f"{r['bin_start']:.0f} {r['bin_end']:.0f} {r['attempts']} {r['accepted']} {rate} {delay}")
    return "\n".join(lines) + "\n"


def parse_probe_table(text: str) -> list[dict]:
    """Parse a canonical probe table; reject malformed headers, rows and inconsistent rates."""
    body = [ln.strip() for ln in text.splitlines() if ln.strip() and not ln.strip().startswith("#")]
    if not body or body[0] != HEADER:
        raise ValueError("missing or malformed bin table header")
    rows, seen = [], set()
    for line in body[1:]:
        parts = line.split()
        if len(parts) != 6:
            raise ValueError(f"malformed bin row: {line!r}")
        try:
            start, end, a, k = float(parts[0]), float(parts[1]), int(parts[2]), int(parts[3])
            rate = None if parts[4] == "na" else float(parts[4])
            delay = None if parts[5] == "na" else float(parts[5])
        except ValueError as exc:
            raise ValueError(f"malformed bin row: {line!r}") from exc
        if (not all(math.isfinite(v) for v in (start, end, rate, delay) if v is not None)
                or a < 0 or k < 0 or start in seen or end <= start
                or (a > 0 and rate is None) or (a == 0 and rate is not None)
                or (k > 0 and delay is None) or (k == 0 and delay is not None)):
            raise ValueError(f"invalid bin row: {line!r}")
        seen.add(start)
        rows.append({"bin_start": start, "bin_end": end, "attempts": a, "accepted": k,
                     "accept_rate": rate, "mean_delay_us": delay})
    return sorted(rows, key=lambda r: r["bin_start"])


def merge_tables(tables: list[list[dict]]) -> list[dict]:
    """Pool per-bin counts/delay sums across tables and recompute rates."""
    attempts: dict[float, int] = {}
    accepted: dict[float, int] = {}
    delay_sum: dict[float, float] = {}
    ends: dict[float, float] = {}
    for table in tables:
        for r in table:
            b = r["bin_start"]
            ends[b] = r["bin_end"]
            attempts[b] = attempts.get(b, 0) + r["attempts"]
            accepted[b] = accepted.get(b, 0) + r["accepted"]
            if r["mean_delay_us"] is not None:
                delay_sum[b] = delay_sum.get(b, 0.0) + r["mean_delay_us"] * r["accepted"]
    return [{"bin_start": b, "bin_end": ends[b], "attempts": attempts[b], "accepted": accepted[b],
             "accept_rate": accepted[b] / attempts[b] if attempts[b] > 0 else None,
             "mean_delay_us": delay_sum[b] / accepted[b] if accepted[b] > 0 and b in delay_sum else None}
            for b in sorted(attempts)]


def compare_tables(left: list[dict], right: list[dict]) -> list[dict]:
    """Return per-bin left/right metrics and signed deltas (right minus left)."""
    lm, rm = {r["bin_start"]: r for r in left}, {r["bin_start"]: r for r in right}
    out = []
    for b in sorted(set(lm) | set(rm)):
        l, r = lm.get(b), rm.get(b)
        both = l is not None and r is not None
        lr = l["accept_rate"] if l else None
        rr = r["accept_rate"] if r else None
        ld = l["mean_delay_us"] if l else None
        rd = r["mean_delay_us"] if r else None
        out.append({"bin_start": b, "bin_end": (l or r)["bin_end"],
                    "left_attempts": l["attempts"] if l else None, "right_attempts": r["attempts"] if r else None,
                    "attempts_delta": r["attempts"] - l["attempts"] if both else None,
                    "left_accepted": l["accepted"] if l else None, "right_accepted": r["accepted"] if r else None,
                    "accepted_delta": r["accepted"] - l["accepted"] if both else None,
                    "left_accept_rate": lr, "right_accept_rate": rr,
                    "accept_rate_delta": rr - lr if lr is not None and rr is not None else None,
                    "left_mean_delay_us": ld, "right_mean_delay_us": rd,
                    "mean_delay_delta_us": rd - ld if ld is not None and rd is not None else None})
    return out


def aggregate_rows(rows: list[dict]) -> dict:
    """Aggregate per-bin rows into attempts, accepted, accept_rate and mean_delay_us."""
    attempts = sum(int(r["attempts"]) for r in rows)
    accepted = sum(int(r["accepted"]) for r in rows)
    delay_sum = sum(float(r["mean_delay_us"]) * int(r["accepted"])
                    for r in rows if r["mean_delay_us"] is not None)
    return {
        "attempts": attempts,
        "accepted": accepted,
        "accept_rate": accepted / attempts if attempts else None,
        "mean_delay_us": delay_sum / accepted if accepted else None,
    }


def tables_equal(a: list[dict], b: list[dict]) -> bool:
    """Return whether two tables contain the same rows regardless of input order."""
    return sorted(a, key=lambda r: r["bin_start"]) == sorted(b, key=lambda r: r["bin_start"])
