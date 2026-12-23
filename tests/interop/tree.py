#!/usr/bin/env python3
"""Query agent-desktop snapshot JSON.

Reads the JSON envelope printed by ``agent-desktop snapshot`` on stdin and
prints a matching ref, screen coordinates of an element, or checks whether a
text is present in the accessibility tree.

Usage:
    tree.py find [filters] [--attr FIELD] [--all]
    tree.py center [filters]
    tree.py sibling [filters] [--sibling-name NAME ...] [--attr FIELD]
    tree.py has-text TEXT [--exclude-native-suffix SUFFIX]

Filters:
    --role ROLE                     Exact accessibility role.
    --name NAME                     Exact accessible name (may be repeated).
    --name-contains TEXT            Substring of the accessible name (repeated).
    --name-not-contains TEXT        Forbidden substring of the name (repeated).
    --native-suffix SUFFIX          Suffix of native_id.value (repeated).
    --native-contains TEXT          Substring of native_id.value (repeated).
    --visible                       Exclude nodes whose states contain hidden.

Exit code is non-zero when nothing matches.
"""

import argparse
import json
import sys


def node_native_id(node):
    """Return the native id as a string, or an empty string."""
    raw = node.get("native_id")
    if isinstance(raw, dict):
        return str(raw.get("value") or "")
    return str(raw or "")


def node_visible(node):
    """Whether the node is not marked hidden."""
    states = node.get("states") or []
    return "hidden" not in states


def walk(node):
    """Yield every accessibility node in the tree depth-first."""
    if not isinstance(node, dict):
        return
    yield node
    for child in node.get("children") or []:
        yield from walk(child)


def load_tree():
    """Read a snapshot envelope from stdin and return its root tree node."""
    data = json.load(sys.stdin)
    if not data.get("ok"):
        raise SystemExit(1)
    tree = (data.get("data") or {}).get("tree")
    if not isinstance(tree, dict):
        raise SystemExit(1)
    return tree


def add_filters(parser):
    """Add shared node filters to an argparse parser."""
    parser.add_argument("--role")
    parser.add_argument("--name", action="append", default=[])
    parser.add_argument("--name-contains", action="append", default=[])
    parser.add_argument("--name-not-contains", action="append", default=[])
    parser.add_argument("--native-suffix", action="append", default=[])
    parser.add_argument("--native-contains", action="append", default=[])
    parser.add_argument("--visible", action="store_true")


def matches(node, args):
    """Return True when a node satisfies all supplied filters."""
    if args.role and node.get("role") != args.role:
        return False
    name = str(node.get("name") or "")
    if args.name and name not in args.name:
        return False
    if any(part not in name for part in args.name_contains):
        return False
    if any(part in name for part in args.name_not_contains):
        return False
    native = node_native_id(node)
    if any(not native.endswith(suffix) for suffix in args.native_suffix):
        return False
    if any(part not in native for part in args.native_contains):
        return False
    if args.visible and not node_visible(node):
        return False
    return True


def matching_nodes(args):
    """Yield nodes from the snapshot that satisfy the filters."""
    for node in walk(load_tree()):
        if matches(node, args):
            yield node


def attr_value(node, attr):
    """Read one printable attribute from a node."""
    if attr == "native_id":
        return node_native_id(node)
    if attr == "states":
        return ",".join(node.get("states") or [])
    return str(node.get(attr) or "")


def cmd_find(args):
    """Print the matching node attribute (first match by default)."""
    found = False
    for node in matching_nodes(args):
        value = attr_value(node, args.attr)
        if not value and not args.all:
            continue
        if value:
            print(value)
            found = True
            if not args.all:
                return 0
    return 0 if found else 1


def cmd_center(args):
    """Print the screen coordinates of the first matching node's center."""
    for node in matching_nodes(args):
        bounds = node.get("bounds")
        if not isinstance(bounds, dict):
            continue
        x = bounds.get("x")
        y = bounds.get("y")
        width = bounds.get("width")
        height = bounds.get("height")
        if None in (x, y, width, height):
            continue
        print(f"{round(float(x) + float(width) / 2)},{round(float(y) + float(height) / 2)}")
        return 0
    return 1


def cmd_sibling(args):
    """Print a button that shares a parent with a named sibling button.

    A chat list row in Stauri is a group with two sibling buttons: the row
    itself and its "Remove from list" button. The row's accessible name is
    the contact name plus the message preview, which changes between runs,
    so the sibling is a stabler way to identify the row.
    """
    for node in walk(load_tree()):
        children = [c for c in node.get("children") or [] if isinstance(c, dict)]
        has_sibling = any(
            child.get("role") == "button" and str(child.get("name") or "") in args.sibling_name
            for child in children
        )
        if not has_sibling:
            continue
        for child in children:
            if child.get("role") != "button":
                continue
            # Never return one of the sibling buttons themselves.
            if str(child.get("name") or "") in args.sibling_name:
                continue
            if matches(child, args):
                value = attr_value(child, args.attr)
                if value:
                    print(value)
                    return 0
    return 1


def cmd_has_text(args):
    """Exit 0 when any accessible text field contains the given substring."""
    for node in walk(load_tree()):
        native = node_native_id(node)
        if any(native.endswith(suffix) for suffix in args.exclude_native_suffix):
            continue
        for field in ("name", "description", "value", "placeholder"):
            value = node.get(field)
            if isinstance(value, str) and args.text in value:
                print("1")
                return 0
    return 1


def main():
    """Parse the command line and dispatch to the selected command."""
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest="command", required=True)

    find = sub.add_parser("find")
    add_filters(find)
    find.add_argument("--attr", default="ref_id")
    find.add_argument("--all", action="store_true")
    find.set_defaults(func=cmd_find)

    center = sub.add_parser("center")
    add_filters(center)
    center.set_defaults(func=cmd_center)

    sibling = sub.add_parser("sibling")
    add_filters(sibling)
    sibling.add_argument("--sibling-name", action="append", default=[])
    sibling.add_argument("--attr", default="ref_id")
    sibling.set_defaults(func=cmd_sibling)

    has_text = sub.add_parser("has-text")
    has_text.add_argument("text")
    has_text.add_argument("--exclude-native-suffix", action="append", default=[])
    has_text.set_defaults(func=cmd_has_text)

    args = parser.parse_args()
    sys.exit(args.func(args))


if __name__ == "__main__":
    main()
