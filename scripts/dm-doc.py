#!/usr/bin/env python3
"""Render docs/data-model.md from the data model XML.

The XML (docs/reflex-1-0-0.xml) is the source; the markdown is generated so
it never drifts. CI fails when the committed markdown differs from what
this script produces.

    scripts/dm-doc.py docs/reflex-1-0-0.xml > docs/data-model.md
"""

import re
import sys
import xml.etree.ElementTree as ET

NS = {"dm": "urn:broadband-forum-org:cwmp:datamodel-1-16"}
ROOT = "Device."


def text(el, units=None):
    """A description's prose with BBF template markup made readable."""
    if el is None or el.text is None:
        return ""
    t = " ".join(el.text.split())
    t = re.sub(r"\{\{(?:param|object|command|event)\|([^}|]+)[^}]*\}\}", r"`\1`", t)
    t = re.sub(r"\{\{enum\|([^}|]+)[^}]*\}\}", r"`\1`", t)
    t = t.replace("{{empty}}", "empty").replace("{{numentries}}", "Number of entries in the table.")
    t = re.sub(r"\{\{datatype\|expand\}\}", "A non-volatile unique key for the row.", t)
    t = t.replace("{{units}}", units or "the stated units")
    t = re.sub(r"\{\{[^}]+\}\}", "", t)
    return t.replace("|", "\\|")


def syntax(p):
    """Type, range, units and default of a parameter, as table cells."""
    s = p.find("syntax", NS)
    if s is None:
        return "-", "-", "-"
    is_list = s.find("list", NS) is not None
    typ, extra, default = "", [], "-"
    for child in s:
        tag = child.tag.split("}")[-1]
        if tag in ("list", "default"):
            if tag == "default":
                default = child.get("value") if child.get("value") != "" else "empty"
            continue
        if tag == "dataType":
            typ = child.get("ref")
        else:
            typ = tag
        rng = child.find("range", NS)
        if rng is not None:
            lo, hi = rng.get("minInclusive", ""), rng.get("maxInclusive", "")
            typ += f" [{lo}:{hi}]"
        size = child.find("size", NS)
        if size is not None and size.get("maxLength"):
            typ += f"({size.get('maxLength')})"
        units = child.find("units", NS)
        if units is not None:
            extra.append(units.get("value"))
        enums = [e.get("value") for e in child.findall("enumeration", NS)]
        if enums:
            extra.append(", ".join(f"`{e}`" for e in enums))
    if is_list:
        typ = f"list of {typ}"
    if s.get("hidden") == "true":
        extra.append("reads back empty")
    return typ or "-", "; ".join(extra) or "-", default


def param_rows(obj, with_access=True):
    rows = []
    for p in obj.findall("parameter", NS):
        typ, extra, default = syntax(p)
        access = {"readWrite": "W", "readOnly": "R"}.get(p.get("access"), "-")
        cells = [f"`{p.get('name')}`", typ, extra]
        if with_access:
            cells += [access, default]
        else:
            cells += ["required" if p.get("mandatory") == "true" else default]
        unit_el = p.find(".//units", NS)
        unit = unit_el.get("value") if unit_el is not None else None
        cells.append(text(p.find("description", NS), unit) or "-")
        rows.append("| " + " | ".join(cells) + " |")
    return rows


def main(path):
    doc = ET.parse(path).getroot()
    comp = doc.find("component", NS)
    out = [
        "# reflex data model",
        "",
        "Generated from `docs/reflex-1-0-0.xml` by `scripts/dm-doc.py`; edit the",
        "XML, not this file. The XML is a Broadband Forum data model document",
        "(`cwmp-datamodel-1-16`) extending `Device:2.21` (TR-181 issue 2), and",
        "validates with the BBF report tool.",
        "",
        text(doc.find("description", NS)),
        "",
        "The same parameter names serve the objects reflex registers as a USP",
        "Service, the TR-181 Bulk Data JSON it pushes to a collector, and its",
        "configuration file.",
        "",
    ]
    for obj in comp.findall("object", NS):
        name = ROOT + obj.get("name")
        out += [f"## `{name}`", "", text(obj.find("description", NS)), ""]
        meta = []
        if obj.get("access") == "readWrite":
            meta.append("rows can be added and deleted")
        if obj.get("numEntriesParameter"):
            meta.append(f"counted by `{obj.get('numEntriesParameter')}`")
        if obj.get("maxEntries") not in (None, "1"):
            meta.append(f"up to {obj.get('maxEntries')} rows")
        keys = [k.get("ref") for u in obj.findall("uniqueKey", NS) for k in u.findall("parameter", NS)]
        if keys:
            meta.append("unique key " + ", ".join(f"`{k}`" for k in keys))
        if meta:
            out += ["Table: " + "; ".join(meta) + ".", ""]
        rows = param_rows(obj)
        if rows:
            out += [
                "| Parameter | Type | Units, values | Access | Default | Description |",
                "|---|---|---|---|---|---|",
                *rows,
                "",
            ]
        for cmd in obj.findall("command", NS):
            kind = "asynchronous" if cmd.get("async") == "true" else "synchronous"
            out += [f"### `{name}{cmd.get('name')}` ({kind} command)", "", text(cmd.find("description", NS)), ""]
            for io, label in (("input", "Input"), ("output", "Output")):
                part = cmd.find(io, NS)
                if part is None:
                    continue
                rows = param_rows(part, with_access=False)
                if rows:
                    out += [
                        f"{label}:",
                        "",
                        "| Argument | Type | Units, values | Default | Description |",
                        "|---|---|---|---|---|",
                        *rows,
                        "",
                    ]
                for sub in part.findall("object", NS):
                    out += [f"{label} table `{sub.get('name')}`: {text(sub.find('dm:description', NS))}", ""]
                    out += [
                        "| Field | Type | Units, values | Default | Description |",
                        "|---|---|---|---|---|",
                        *param_rows(sub, with_access=False),
                        "",
                    ]
        for ev in obj.findall("event", NS):
            out += [f"### `{name}{ev.get('name')}` (event)", "", text(ev.find("description", NS)), ""]
            out += [
                "| Argument | Type | Units, values | Default | Description |",
                "|---|---|---|---|---|",
                *param_rows(ev, with_access=False),
                "",
            ]
    sys.stdout.write("\n".join(out).rstrip() + "\n")


if __name__ == "__main__":
    main(sys.argv[1])
