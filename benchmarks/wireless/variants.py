"""Generate OBU/RSU power-separated XML variants (T-998).

Decoded XML feeds Rust; the base64-wrapped form feeds the Java jar.  Both are
written per variant so a power arm changes exactly the target txPower.
"""
from __future__ import annotations

import base64
import hashlib
import json
import re
from pathlib import Path

__all__ = ["generate", "verify_only_power_changed"]
TAG_RE = {"obu": re.compile(r"<obu\b[^>]*>"), "rsu": re.compile(r"<rsu\b[^>]*>")}
TX_RE = re.compile(r'\btxPower="([^"]*)"')


def _sha256(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def _tag_values(xml: str, tag: str) -> list[str]:
    out = []
    for m in TAG_RE[tag].finditer(xml):
        found = TX_RE.findall(m.group(0))
        if len(found) != 1:
            raise ValueError(f"<{tag}> must have exactly one txPower, got {len(found)}")
        out.append(found[0])
    return out


def _replace_tag_power(xml: str, tag: str, new_value: str) -> tuple[str, int]:
    pieces, last, changed = [], 0, 0
    for m in TAG_RE[tag].finditer(xml):
        tag_text = m.group(0)
        attr = TX_RE.search(tag_text)
        if attr is None:
            raise ValueError(f"<{tag}> is missing txPower")
        changed += int(attr.group(1) != new_value)
        pieces += [xml[last : m.start()], tag_text[: attr.start(1)] + new_value + tag_text[attr.end(1) :]]
        last = m.end()
    pieces.append(xml[last:])
    return "".join(pieces), changed


def verify_only_power_changed(base: str, variant: str, tag: str, expected_changes: int) -> None:
    """Fail unless ``variant`` differs from ``base`` only in target-tag txPower."""
    bt = list(TAG_RE[tag].finditer(base))
    vt = list(TAG_RE[tag].finditer(variant))
    if len(bt) != len(vt):
        raise ValueError(f"<{tag}> count changed: {len(bt)} -> {len(vt)}")
    first_b = bt[0].start() if bt else len(base)
    first_v = vt[0].start() if vt else len(variant)
    if base[:first_b] != variant[:first_v]:
        raise ValueError(f"text before first <{tag}> changed")
    changed = 0
    for i, (b, v) in enumerate(zip(bt, vt)):
        b_text, v_text = b.group(0), v.group(0)
        ba, va = TX_RE.search(b_text), TX_RE.search(v_text)
        if ba is None or va is None:
            raise ValueError(f"<{tag}> #{i} is missing txPower")
        if b_text[: ba.start(1)] + "<P>" + b_text[ba.end(1) :] != v_text[: va.start(1)] + "<P>" + v_text[va.end(1) :]:
            raise ValueError(f"<{tag}> #{i} changed beyond txPower")
        changed += int(ba.group(1) != va.group(1))
        b_next = bt[i + 1].start() if i + 1 < len(bt) else len(base)
        v_next = vt[i + 1].start() if i + 1 < len(vt) else len(variant)
        if base[b.end() : b_next] != variant[v.end() : v_next]:
            raise ValueError(f"text after <{tag}> #{i} changed")
    if changed != expected_changes:
        raise ValueError(f"expected {expected_changes} changed <{tag}> txPower, got {changed}")


def generate(base_path: str | Path, out_dir: str | Path, *, low_power: str = "10.0",
             base_power: str = "23.0", expected_obu: int = 6, expected_rsu: int = 1) -> dict:
    """Write base/obu_tx/rsu_tx decoded and base64 XML variants; return metadata."""
    base_path, out_dir = Path(base_path), Path(out_dir)
    out_dir.mkdir(parents=True, exist_ok=True)
    base_text = base_path.read_text(encoding="utf-8")
    obu_old, rsu_old = _tag_values(base_text, "obu"), _tag_values(base_text, "rsu")
    if len(obu_old) != expected_obu or len(rsu_old) != expected_rsu:
        raise ValueError(f"expected {expected_obu}/{expected_rsu} obu/rsu tags, got {len(obu_old)}/{len(rsu_old)}")
    if set(obu_old) != {base_power} or set(rsu_old) != {base_power}:
        raise ValueError(f"expected txPower={base_power!r}; obu={sorted(set(obu_old))} rsu={sorted(set(rsu_old))}")
    slug = f"{float(low_power):g}"
    obu_text, obu_changed = _replace_tag_power(base_text, "obu", low_power)
    rsu_text, rsu_changed = _replace_tag_power(base_text, "rsu", low_power)
    verify_only_power_changed(base_text, obu_text, "obu", expected_obu)
    verify_only_power_changed(base_text, rsu_text, "rsu", expected_rsu)
    variants = {"base": base_text, f"obu_tx{slug}": obu_text, f"rsu_tx{slug}": rsu_text}
    changes = {"base": 0, f"obu_tx{slug}": obu_changed, f"rsu_tx{slug}": rsu_changed}
    meta = {"base_power": base_power, "low_power": low_power,
            "counts": {"obu": len(obu_old), "rsu": len(rsu_old)},
            "changed": {"obu": obu_changed, "rsu": rsu_changed}, "variants": {}}
    for name, text in variants.items():
        raw = text.encode("utf-8")
        (out_dir / f"{name}.xml").write_bytes(raw)
        (out_dir / f"{name}.b64").write_bytes(base64.b64encode(raw))
        meta["variants"][name] = {"decoded": f"{name}.xml", "encoded": f"{name}.b64",
                                  "sha256": _sha256(raw), "bytes": len(raw), "power_changes": changes[name]}
    (out_dir / "variants.json").write_text(json.dumps(meta, ensure_ascii=False, indent=2), encoding="utf-8")
    return meta
