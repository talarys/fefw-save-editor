"""Dump what the reference editor reads from each slot as JSON (read-only).

usage: python -I dump.py <reference dir> <slots dir> <out dir>
"""
import json
import os
import sys

ref, slots_dir, out_dir = sys.argv[1:4]
sys.path.insert(0, ref)

import fefw_core as core      # noqa: E402
import fefw_layer as layer    # noqa: E402
import supports               # noqa: E402


def dump(raw: bytes) -> dict:
    payload = core.unpack(raw)
    f = core.SaveFile(bytes(payload))
    tree = f.tree()
    out = {
        "payload_len": len(f.payload),
        "version": f.version,
        "blocks": [{"name": b.name, "hash": b.hash, "start": b.start, "end": b.end}
                   for b in f.blocks],
        "tree_nodes": len(tree.nodes),
        "tree_refs": len(tree.refs),
    }
    ud = core.user_data(f)
    out["route"] = [f.payload[ud + 3], f.payload[ud + 4], f.payload[ud + 5]] if ud >= 0 else None
    st = core.read_settings(f)
    out["settings"] = list(st) if st else None
    out["player"] = ({"gold": f.u32(ud + core.GOLD_AT), "renown": f.u32(ud + core.RENOWN_AT),
                      "karma": f.u32(ud + core.KARMA_AT)} if ud >= 0 else None)

    units = []
    withdrawn = []
    by_start = {u.start: u for u in f.units()}
    for rec in layer.find_units(bytes(f.payload)):
        if rec.withdrawn:
            withdrawn.append(rec.start)
        u = by_start.get(rec.start) or f.unit_at(rec.start)
        items = [[it.id, it.extra.hex(), bool(it.magic)] for it in core.unit_items(f, u)]
        units.append({
            "start": u.start, "end": u.end, "flags": u.flags, "person": u.person,
            "klass": u.klass, "level": rec.level, "exp": rec.exp,
            "hp": f.u16(u.hp_off), "max_hp": rec.max_hp,  # both read u16@+64, as the reference does
            "u16_at_66": f.u16(u.max_hp_off),
            "stats": list(u.stats),
            "masteries": [list(m) for m in u.masteries],
            "classes": [list(c) for c in u.classes],
            "items": items,
            "skill_lists": [list(s) for s in u.skill_lists],
            "growth_seed": rec.growth_seed,
        })
    out["units"] = units
    out["withdrawn"] = withdrawn

    at = core.convoy_at(f)
    if at < 0:
        out["convoy"] = None
    else:
        out["convoy"] = {"at": at, "slots": [
            [s.qty, s.item.id if s.item else None, s.item.extra.hex() if s.item else ""]
            for s in core.convoy_read(f, at)]}

    out["flag_maps"] = [
        {"index": m.index, "start": m.start,
         "flags": [[fl.hash, fl.offset, bool(fl.wide), fl.value] for fl in m.flags]}
        for m in core.flag_maps(f)]

    blk = f.block("GameUserData")
    table = supports.find_table(bytes(f.payload), blk.start, blk.end) if blk else None
    out["support_table"] = ({str(h): list(v) for h, v in table.items()}
                            if table else None)
    out["support_known_hashes"] = sorted(supports._known_hashes())
    out["present_flags_count"] = len(supports.present_flags(bytes(f.payload)))
    return out


def main() -> int:
    os.makedirs(out_dir, exist_ok=True)
    bad = 0
    for name in sorted(os.listdir(slots_dir)):
        path = os.path.join(slots_dir, name)
        if not os.path.isfile(path):
            continue
        with open(path, "rb") as fh:
            raw = fh.read()
        try:
            data = dump(raw)
        except Exception as e:  # noqa: BLE001 - report and carry on with the other slots
            print(f"{name}: FAILED {type(e).__name__}: {e}", file=sys.stderr)
            bad += 1
            continue
        with open(os.path.join(out_dir, name + ".json"), "w", encoding="utf-8") as fh:
            json.dump(data, fh)
        print(f"{name}: ok ({len(data['units'])} units)")
    return 1 if bad else 0


sys.exit(main())
