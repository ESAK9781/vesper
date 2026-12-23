#!/usr/bin/env python3
"""Mirror Public Domain / CC0 Bible translations & commentaries into the repo.

Reads ``data/manifest.json`` and downloads every listed translation and
commentary from the HelloAO Free Use Bible API into ``data/corpus/`` using the
exact same path layout as the API, so the directory (or its GitHub raw URL)
can be used directly as the app's ``repo_mirror_base_url``::

    data/corpus/available_translations.json
    data/corpus/{translation}/books.json
    data/corpus/{translation}/{BOOK}/{chapter}.json
    data/corpus/available_commentaries.json
    data/corpus/c/{commentary}/books.json
    data/corpus/c/{commentary}/{BOOK}/{chapter}.json

It can also regenerate the small offline starter bundle compiled into the app
(``data/bundled/starter.json``) with ``--starter``.

Licensing: only resources that the manifest lists *and* that the upstream API
flags as public domain (or whose license URL is a public-domain mark) are
downloaded. Copyrighted works (e.g. Enduring Word) are refused. See
``data/LICENSES.md``.

Standard library only (Python 3.8+).

Usage::

    python3 scripts/sync_pd_corpus.py                 # everything in the manifest
    python3 scripts/sync_pd_corpus.py --only BSB lat_clv
    python3 scripts/sync_pd_corpus.py --no-commentaries
    python3 scripts/sync_pd_corpus.py --starter       # rebuild data/bundled/starter.json only
"""

from __future__ import annotations

import argparse
import json
import os
import re
import sys
import tempfile
import time
import urllib.error
import urllib.request
from pathlib import Path
from typing import Any, Dict, Iterable, List, Optional

REPO_ROOT = Path(__file__).resolve().parent.parent
MANIFEST_PATH = REPO_ROOT / "data" / "manifest.json"
USER_AGENT = "bible-app-corpus-sync/1.0 (+https://bible.helloao.org)"

PD_LICENSE_URL_MARKERS = (
    "publicdomain/mark",
    "publicdomain/zero",
)

NEW_TESTAMENT = {
    "MAT", "MRK", "LUK", "JHN", "ACT", "ROM", "1CO", "2CO", "GAL", "EPH",
    "PHP", "COL", "1TH", "2TH", "1TI", "2TI", "TIT", "PHM", "HEB", "JAS",
    "1PE", "2PE", "1JN", "2JN", "3JN", "JUD", "REV",
}


BOOK_ORDER = [
    "GEN", "EXO", "LEV", "NUM", "DEU", "JOS", "JDG", "RUT", "1SA", "2SA",
    "1KI", "2KI", "1CH", "2CH", "EZR", "NEH", "EST", "JOB", "PSA", "PRO",
    "ECC", "SNG", "ISA", "JER", "LAM", "EZK", "DAN", "HOS", "JOL", "AMO",
    "OBA", "JON", "MIC", "NAM", "HAB", "ZEP", "HAG", "ZEC", "MAL",
    "MAT", "MRK", "LUK", "JHN", "ACT", "ROM", "1CO", "2CO", "GAL", "EPH",
    "PHP", "COL", "1TH", "2TH", "1TI", "2TI", "TIT", "PHM", "HEB", "JAS",
    "1PE", "2PE", "1JN", "2JN", "3JN", "JUD", "REV",
]

# --------------------------------------------------------------------------- #
# HTTP helpers
# --------------------------------------------------------------------------- #

def fetch_json(url: str, retries: int = 3, delay: float = 0.0) -> Any:
    last_err: Optional[Exception] = None
    for attempt in range(retries):
        try:
            req = urllib.request.Request(url, headers={"User-Agent": USER_AGENT})
            with urllib.request.urlopen(req, timeout=30) as resp:
                data = resp.read().decode("utf-8")
            if delay:
                time.sleep(delay)
            return json.loads(data)
        except urllib.error.HTTPError as err:
            if err.code == 404:
                raise
            last_err = err
        except (urllib.error.URLError, TimeoutError, json.JSONDecodeError) as err:
            last_err = err
        time.sleep(1.5 * (attempt + 1))
    raise RuntimeError(f"failed to fetch {url}: {last_err}")


def write_json(path: Path, payload: Any, pretty: bool = False) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    fd, tmp = tempfile.mkstemp(dir=str(path.parent), suffix=".tmp")
    with os.fdopen(fd, "w", encoding="utf-8") as fh:
        if pretty:
            json.dump(payload, fh, ensure_ascii=False, indent=1)
            fh.write("\n")
        else:
            json.dump(payload, fh, ensure_ascii=False, separators=(",", ":"))
    os.replace(tmp, path)


# --------------------------------------------------------------------------- #
# Licensing guard
# --------------------------------------------------------------------------- #

def is_public_domain(meta: Dict[str, Any]) -> bool:
    license_info = meta.get("license")
    if isinstance(license_info, dict) and license_info.get("publicDomain") is True:
        return True
    url = (meta.get("licenseUrl") or "").lower()
    return any(marker in url for marker in PD_LICENSE_URL_MARKERS)


def manifest_allows(manifest: Dict[str, Any], kind: str, resource_id: str) -> bool:
    blocked = {entry["id"] for entry in manifest.get("never_bundle", [])}
    allowed = {entry["id"] for entry in manifest.get(kind, [])}
    return resource_id in allowed and resource_id not in blocked


# --------------------------------------------------------------------------- #
# Verse content cleaning (mirrors src/bible_api/helloao.rs)
# --------------------------------------------------------------------------- #

def clean_verse_content(items: Iterable[Any]) -> str:
    out = ""
    for item in items:
        piece = None
        if isinstance(item, str):
            piece = item
        elif isinstance(item, dict) and isinstance(item.get("text"), str):
            piece = item["text"]
        # noteId (footnote markers), heading, lineBreak are not verse text.
        if piece is None or not piece.strip():
            continue
        piece = piece.strip().lstrip("\u00b6").strip()  # drop pilcrow paragraph markers
        if not piece:
            continue
        if out and piece[0] not in ",.;:!?)\u2019\u201d":
            out += " "
        out += piece
    return re.sub(r"\s+", " ", out).strip()


def title_case_if_shouting(name: str) -> str:
    letters = [c for c in name if c.isalpha()]
    if letters and all(c.isupper() for c in letters):
        return " ".join(w[:1].upper() + w[1:].lower() for w in name.split(" "))
    return name


# --------------------------------------------------------------------------- #
# Sync
# --------------------------------------------------------------------------- #

def sync_translation(api: str, corpus: Path, tid: str, manifest: Dict[str, Any],
                     delay: float, force: bool) -> None:
    books_doc = fetch_json(f"{api}/{tid}/books.json", delay=delay)
    meta = books_doc.get("translation", {})
    if not is_public_domain(meta):
        print(f"  ! skipping {tid}: upstream does not mark it public domain", file=sys.stderr)
        return
    write_json(corpus / tid / "books.json", books_doc)
    for book in books_doc.get("books", []):
        bid = book["id"]
        first = int(book.get("firstChapterNumber", 1))
        last = int(book.get("lastChapterNumber", book.get("numberOfChapters", 0)))
        for ch in range(first, last + 1):
            out = corpus / tid / bid / f"{ch}.json"
            if out.exists() and not force:
                continue
            try:
                write_json(out, fetch_json(f"{api}/{tid}/{bid}/{ch}.json", delay=delay))
            except urllib.error.HTTPError as err:
                print(f"  ! {tid} {bid} {ch}: HTTP {err.code}", file=sys.stderr)
        print(f"  {tid} {bid} ({last} ch)")


def sync_commentary(api: str, prefix: str, corpus: Path, cid: str,
                    delay: float, force: bool) -> None:
    books_doc = fetch_json(f"{api}/{prefix}/{cid}/books.json", delay=delay)
    meta = books_doc.get("commentary", {})
    if not is_public_domain(meta):
        # CrossWire SWORD modules (e.g. Adam Clarke, Catena Aurea) are public
        # domain works without a machine-readable PD flag upstream. They are
        # mirrored only because data/manifest.json explicitly lists them as PD.
        print(f"  note: {cid} has no upstream PD flag ({meta.get('licenseUrl')}); "
              f"trusting manifest entry", file=sys.stderr)
    write_json(corpus / prefix / cid / "books.json", books_doc)
    for book in books_doc.get("books", []):
        bid = book["id"]
        first = int(book.get("firstChapterNumber", 1))
        last = int(book.get("lastChapterNumber", book.get("numberOfChapters", 0)))
        for ch in range(first, last + 1):
            out = corpus / prefix / cid / bid / f"{ch}.json"
            if out.exists() and not force:
                continue
            try:
                write_json(out, fetch_json(f"{api}/{prefix}/{cid}/{bid}/{ch}.json", delay=delay))
            except urllib.error.HTTPError as err:
                print(f"  ! {cid} {bid} {ch}: HTTP {err.code}", file=sys.stderr)
        print(f"  {cid} {bid} ({last} ch)")


def sync_indexes(api: str, prefix: str, corpus: Path, manifest: Dict[str, Any]) -> None:
    translations = fetch_json(f"{api}/available_translations.json")
    keep = {t["id"] for t in manifest["translations"]}
    translations["translations"] = [
        t for t in translations.get("translations", []) if t.get("id") in keep
    ]
    write_json(corpus / "available_translations.json", translations, pretty=True)

    try:
        commentaries = fetch_json(f"{api}/available_commentaries.json")
        keep_c = {c["id"] for c in manifest["commentaries"]}
        commentaries["commentaries"] = [
            c for c in commentaries.get("commentaries", []) if c.get("id") in keep_c
        ]
        write_json(corpus / "available_commentaries.json", commentaries, pretty=True)
    except (RuntimeError, urllib.error.HTTPError) as err:
        print(f"  ! could not fetch commentary index: {err}", file=sys.stderr)


# --------------------------------------------------------------------------- #
# Starter bundle
# --------------------------------------------------------------------------- #

def build_starter(api: str, manifest: Dict[str, Any], out_path: Path) -> None:
    starter_ids = [t for t in manifest["translations"] if t.get("starter")]
    chapters_wanted = manifest["starter_chapters"]
    bundle: Dict[str, Any] = {
        "generated_from": api,
        "note": "Public Domain / CC0 starter chapters compiled into the app for offline use. "
                "Regenerate with: python3 scripts/sync_pd_corpus.py --starter",
        "translations": [],
    }
    for entry in starter_ids:
        tid = entry["id"]
        books_doc = fetch_json(f"{api}/{tid}/books.json")
        meta = books_doc.get("translation", {})
        if not is_public_domain(meta):
            raise SystemExit(f"refusing to bundle {tid}: not public domain upstream")
        books = [
            {
                "id": b["id"],
                "name": title_case_if_shouting(b.get("commonName") or b.get("name") or b["id"]),
                "abbrev": b["id"].title(),
                "testament": "New" if b["id"] in NEW_TESTAMENT else "Old",
                "chapter_count": int(b.get("numberOfChapters", 0)),
            }
            for b in books_doc.get("books", [])
        ]
        names = {b["id"]: b["name"] for b in books}
        chapters = []
        extra = manifest.get("starter_extra_chapters", {}).get(tid, [])
        wanted = sorted(
            list(chapters_wanted) + list(extra),
            key=lambda w: (BOOK_ORDER.index(w["book"]) if w["book"] in BOOK_ORDER else 999,
                           int(w["chapter"])),
        )
        for want in wanted:
            bid, ch = want["book"], int(want["chapter"])
            doc = fetch_json(f"{api}/{tid}/{bid}/{ch}.json")
            verses = [
                {"number": int(item["number"]), "text": clean_verse_content(item.get("content", []))}
                for item in doc["chapter"]["content"]
                if item.get("type") == "verse"
            ]
            chapters.append({
                "book_id": bid,
                "book_name": names.get(bid, bid),
                "number": ch,
                "verses": [v for v in verses if v["text"]],
            })
            print(f"  starter {tid} {bid} {ch}: {len(verses)} verses")
        bundle["translations"].append({
            "info": {
                "id": tid,
                "code": entry.get("code") or meta.get("shortName") or tid,
                "name": entry.get("name") or meta.get("englishName") or tid,
                "language": entry.get("language") or meta.get("language", ""),
                "language_name": entry.get("language_name") or meta.get("languageName", ""),
            },
            "books": books,
            "chapters": chapters,
        })
    write_json(out_path, bundle, pretty=True)
    print(f"wrote {out_path.relative_to(REPO_ROOT)}")


# --------------------------------------------------------------------------- #

def main(argv: Optional[List[str]] = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    parser.add_argument("--manifest", type=Path, default=MANIFEST_PATH)
    parser.add_argument("--only", nargs="*", help="limit to these translation/commentary ids")
    parser.add_argument("--no-commentaries", action="store_true")
    parser.add_argument("--no-translations", action="store_true")
    parser.add_argument("--starter", action="store_true",
                        help="only rebuild data/bundled/starter.json")
    parser.add_argument("--force", action="store_true", help="re-download existing files")
    parser.add_argument("--delay", type=float, default=0.05,
                        help="seconds to sleep between requests (be polite)")
    args = parser.parse_args(argv)

    manifest = json.loads(args.manifest.read_text(encoding="utf-8"))
    api = manifest["source"]["api_base_url"].rstrip("/")
    prefix = manifest["source"].get("commentary_prefix", "c")
    corpus = REPO_ROOT / manifest.get("corpus_dir", "data/corpus")

    if args.starter:
        build_starter(api, manifest, REPO_ROOT / manifest["bundled_starter_file"])
        return 0

    only = set(args.only or [])
    sync_indexes(api, prefix, corpus, manifest)

    if not args.no_translations:
        for entry in manifest["translations"]:
            tid = entry["id"]
            if only and tid not in only:
                continue
            if not manifest_allows(manifest, "translations", tid):
                continue
            print(f"translation {tid}")
            sync_translation(api, corpus, tid, manifest, args.delay, args.force)

    if not args.no_commentaries:
        for entry in manifest["commentaries"]:
            cid = entry["id"]
            if only and cid not in only:
                continue
            if not manifest_allows(manifest, "commentaries", cid):
                continue
            print(f"commentary {cid}")
            sync_commentary(api, prefix, corpus, cid, args.delay, args.force)

    print("done.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
