#!/usr/bin/env python3
"""Rebuild ``data/vespers/chapters.json``: where each chapter can be divided.

    python3 scripts/chapter_sections.py KJV.json BSB.json

The two files are ``https://bible.helloao.org/api/<id>/complete.json`` for
``eng_kjv``, whose words are counted, and ``BSB``, whose headings and paragraphs
show where something new begins. Both are in the public domain.

A chapter is a flat list: the first verse of a section and its words, for every
section, then the last verse: ``[1, 98, 5, 460, ..., 80]``.
"""

import json
import re
import sys
from pathlib import Path

# Longer sections are divided at a paragraph, or failing that a sentence.
LONGEST = 260
# Nothing shorter stands alone.
SHORTEST = 60


def plain(parts):
    out = []
    for part in parts:
        if isinstance(part, str):
            out.append(part)
        elif isinstance(part, dict) and "text" in part:
            out.append(part["text"])
    return " ".join(out)


def chapters(path):
    for book in json.loads(Path(path).read_text())["books"]:
        for entry in book["chapters"]:
            chapter = entry["chapter"]
            words, headings, paragraphs, texts = {}, set(), set(), {}
            heading = paragraph = False
            for item in chapter["content"]:
                kind = item["type"]
                if kind == "heading":
                    heading = True
                elif kind == "line_break":
                    paragraph = True
                elif kind == "verse":
                    number, text = item["number"], plain(item["content"])
                    if heading:
                        headings.add(number)
                    if heading or paragraph or text.startswith("¶"):
                        paragraphs.add(number)
                    heading = paragraph = False
                    texts[number] = text
                    words[number] = len(re.findall(r"[^\s¶]*\w[^\s¶]*", text))
            yield book["id"], chapter["number"], words, texts, headings, paragraphs


def divide(words, start, end, paragraphs, sentences):
    """Verses at which ``start..=end`` is divided further."""
    total = sum(words[v] for v in words if start <= v <= end)
    if total <= LONGEST:
        return []
    for candidates in (paragraphs, sentences):
        best = None
        for verse in sorted(candidates):
            if start < verse <= end:
                before = sum(words[v] for v in words if start <= v < verse)
                if min(before, total - before) >= SHORTEST:
                    miss = abs(total / 2 - before)
                    if best is None or miss < best[0]:
                        best = (miss, verse)
        if best and best[0] <= total * 0.3:
            at = best[1]
            return (divide(words, start, at - 1, paragraphs, sentences) + [at]
                    + divide(words, at, end, paragraphs, sentences))
    return []


def main():
    kjv, bsb = sys.argv[1:3]
    marks = {(b, c): (h, p) for b, c, _, _, h, p in chapters(bsb)}
    out = {}
    for book, chapter, words, texts, own_headings, own_paragraphs in chapters(kjv):
        headings, paragraphs = marks.get((book, chapter), (set(), set()))
        # The letters over the parts of Psalm 119 are its own headings.
        headings = (headings | own_headings) & set(words)
        paragraphs = (paragraphs | own_paragraphs) & set(words)
        verses = sorted(words)
        sentences = {b for a, b in zip(verses, verses[1:])
                     if texts[a].rstrip("”’)] ").endswith((".", "?", "!"))}
        starts, since = [verses[0]], 0
        for verse in verses:
            left = sum(words[v] for v in verses if v >= verse)
            if verse in headings and since >= SHORTEST and left >= SHORTEST:
                starts.append(verse)
                since = 0
            since += words[verse]
        ends = [v - 1 for v in starts[1:]] + [verses[-1]]
        for start, end in list(zip(starts, ends)):
            starts += divide(words, start, end, paragraphs, sentences)
        starts.sort()
        flat = []
        for i, start in enumerate(starts):
            end = starts[i + 1] if i + 1 < len(starts) else verses[-1] + 1
            flat += [start, sum(words[v] for v in verses if start <= v < end)]
        out.setdefault(book, []).append(flat + [verses[-1]])
    lines = [f'"{b}":{json.dumps(c, separators=(",", ":"))}' for b, c in out.items()]
    target = Path(__file__).resolve().parent.parent / "data/vespers/chapters.json"
    target.write_text("{\n" + ",\n".join(lines) + "\n}\n")


if __name__ == "__main__":
    main()
