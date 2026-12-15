#!/usr/bin/env python3
"""Render src/usp/schema.rs from the data model XML.

The USP Service answers GetSupportedDM, types Get values and decides what a
Set may touch from this table, so it is generated from the XML rather than
written twice. CI fails when the committed file differs from the output.

    scripts/dm-schema.py docs/reflex-1-0-0.xml > src/usp/schema.rs
"""

import sys
import xml.etree.ElementTree as ET

NS = {"dm": "urn:broadband-forum-org:cwmp:datamodel-1-16"}
ROOT = "Device."

# USP ParamValueType numbers (usp-msg-1-5.proto).
TYPES = {
    "boolean": 2,
    "dateTime": 3,
    "int": 6,
    "long": 7,
    "string": 8,
    "unsignedInt": 9,
    "unsignedLong": 10,
}
# The named data types this model uses are all strings underneath.
DATATYPES = {"Alias": "string", "IPAddress": "string", "MACAddress": "string", "URL": "string", "UUID": "string"}


def ptype(p):
    s = p.find("syntax", NS)
    # Lists travel as comma-separated strings.
    if s is None or s.find("list", NS) is not None:
        return 8
    for child in s:
        tag = child.tag.split("}")[-1]
        if tag in ("list", "default"):
            continue
        if tag == "dataType":
            tag = DATATYPES[child.get("ref")]
        return TYPES[tag]
    return 8


def rs(s):
    return '"' + s.replace("\\", "\\\\").replace('"', '\\"') + '"'


def strs(items):
    return "&[" + ", ".join(rs(i) for i in items) + "]"


def params(el):
    out = []
    for p in el.findall("parameter", NS):
        ty = ptype(p)
        out.append(
            "        Param { "
            f"name: {rs(p.get('name'))}, ty: {ty}, writable: {str(p.get('access') == 'readWrite').lower()} }},"
        )
    return out


def args(part):
    """Argument names, with a table's fields as Name.{i}.Field."""
    if part is None:
        return []
    names = [p.get("name") for p in part.findall("parameter", NS)]
    for sub in part.findall("object", NS):
        names += [sub.get("name") + p.get("name") for p in sub.findall("parameter", NS)]
    return names


def main(path):
    comp = ET.parse(path).getroot().find("component", NS)
    out = [
        "// Generated from docs/reflex-1-0-0.xml by scripts/dm-schema.py; edit the",
        "// XML and regenerate, never this file.",
        "",
        "use super::model::{Command, Event, Object, Param};",
        "",
        "pub const OBJECTS: &[Object] = &[",
    ]
    for obj in comp.findall("object", NS):
        keys = [k.get("ref") for u in obj.findall("uniqueKey", NS) for k in u.findall("parameter", NS)]
        out += [
            "    Object {",
            f"        path: {rs(ROOT + obj.get('name'))},",
            f"        multi: {str(obj.get('maxEntries') not in (None, '1')).lower()},",
            f"        writable: {str(obj.get('access') == 'readWrite').lower()},",
            f"        unique_keys: {strs(keys)},",
            "        params: &[",
            *["    " + line for line in params(obj)],
            "        ],",
            "        commands: &[",
        ]
        for c in obj.findall("command", NS):
            out.append(
                "            Command { "
                f"name: {rs(c.get('name'))}, is_async: {str(c.get('async') == 'true').lower()}, "
                f"inputs: {strs(args(c.find('input', NS)))}, outputs: {strs(args(c.find('output', NS)))} }},"
            )
        out += ["        ],", "        events: &["]
        for e in obj.findall("event", NS):
            out.append(
                f"            Event {{ name: {rs(e.get('name'))}, args: {strs(args(e))} }},"
            )
        out += ["        ],", "    },"]
    out.append("];")
    sys.stdout.write("\n".join(out) + "\n")


if __name__ == "__main__":
    main(sys.argv[1])
