#!/usr/bin/env python3
"""Exports the app's illuminated initials for the website.

Reads the artwork and the letter-to-motif rules straight from
src/ui/ornaments.rs and writes:
  docs/assets/initials/<motif>-gold.svg, <motif>-rubric.svg
  docs/initials.js   letter -> motif, used by the typography preview

It also checks that every initial written into docs/index.html
(<span class="initial" data-motif="..."><b>X</b></span>) carries the motif the app
would choose. Run it again whenever the ornaments change.
"""
import json
import pathlib
import re
import string
import sys

root = pathlib.Path(__file__).resolve().parent.parent
source = (root / "src/ui/ornaments.rs").read_text()
docs = root / "docs"
out = docs / "assets/initials"
out.mkdir(parents=True, exist_ok=True)

svgs = dict(re.findall(
    r'const DROP_CAP_(\w+)_SVG: &\[u8\] = br##"(.*?)"##;', source, re.S))
motifs = re.findall(
    r'\("(\w+)", DROP_CAP_(\w+)_GOLD_SVG, DROP_CAP_(\w+)_RUBRIC_SVG\)', source)
order = {int(i): name.lower() for name, i in re.findall(
    r'const (\w+): usize = (\d+);', source)}
if not motifs or [order[i] for i in range(len(motifs))] != [m[0] for m in motifs]:
    sys.exit("ornaments.rs has changed shape: update scripts/export_initials.py")

for name, gold, rubric in motifs:
    for layer, key in (("gold", f"{gold}_GOLD"), ("rubric", f"{rubric}_RUBRIC")):
        svg = re.sub(r">\s+<", "><", svgs[key].strip())
        (out / f"{name}-{layer}.svg").write_text(svg + "\n")

body = source[source.index("fn drop_cap_motif_index"):]
arms = re.findall(r"((?:'.'\s*\|?\s*)+)=> ([A-Z]+),", body[:body.index("\n}\n")])
known = {ch: name.lower() for chars, name in arms for ch in re.findall(r"'(.)'", chars)}
letters = {ch: known.get(ch, "fern") for ch in string.ascii_uppercase}
(docs / "initials.js").write_text(
    "// Written by scripts/export_initials.py from src/ui/ornaments.rs. Do not edit.\n"
    f"window.VESPER_MOTIFS = {json.dumps(letters)};\n")

page = (docs / "index.html").read_text()
found = re.findall(r'<span class="initial" data-motif="(\w+)"><b>(.)</b></span>', page)
wrong = [f"{ch}: {motif}, should be {letters[ch]}" for motif, ch in found if letters[ch] != motif]
if wrong:
    sys.exit("docs/index.html has the wrong motif for " + "; ".join(wrong))
print(f"{len(motifs)} motifs exported, {len(found)} initials in index.html checked")
