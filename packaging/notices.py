#!/usr/bin/env python3
"""Prints the licences of the Rust libraries in the program, for the Mac app.

Reads the copies that cargo already downloaded; fetches nothing.
"""
import json
import pathlib
import subprocess

TARGET = "aarch64-apple-darwin"
meta = json.loads(
    subprocess.check_output(
        ["cargo", "metadata", "--locked", "--format-version", "1", "--filter-platform", TARGET]
    )
)
packages = {p["id"]: p for p in meta["packages"]}
nodes = {n["id"]: n for n in meta["resolve"]["nodes"]}
root = meta["resolve"]["root"]
used, todo = set(), [root]
while todo:
    for dep in nodes[todo.pop()]["deps"]:
        normal = any(k["kind"] is None for k in dep["dep_kinds"])
        if normal and dep["pkg"] not in used:
            used.add(dep["pkg"])
            todo.append(dep["pkg"])

print("This app contains the following open-source libraries.\n")
for p in sorted((packages[i] for i in used), key=lambda p: (p["name"], p["version"])):
    print("=" * 72)
    print(f'{p["name"]} {p["version"]}  ({p["license"] or "see below"})')
    print(p["repository"] or "")
    folder = pathlib.Path(p["manifest_path"]).parent
    names = ("LICENSE", "LICENCE", "COPYING", "NOTICE", "COPYRIGHT", "UNLICENSE")
    for f in sorted(folder.iterdir()):
        if f.is_file() and f.name.upper().startswith(names):
            print(f"\n--- {f.name}\n{f.read_text(errors='replace').strip()}")
    print()
