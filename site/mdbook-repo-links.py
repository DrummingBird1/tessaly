#!/usr/bin/env python3
"""mdBook preprocessor for the guide (book.toml).

The book contains only docs/guide, so a link from a chapter to a file
elsewhere in the repository, such as ../../apps/demo or
../../CONTRIBUTING.md#android, would lead nowhere on the website. This
rewrites those links to the file on GitHub, at the ref in
TESSALY_SOURCE_REF (a release tag when the website is built for a
release), or main. The Markdown files keep their relative links, which
work on GitHub.
"""

import json
import os
import posixpath
import re
import sys

REPOSITORY = "https://github.com/solvaris-studio/tessaly"
GUIDE = "docs/guide"
# Markdown links whose target starts with ../
LINK = re.compile(r"\]\((\.\./[^)\s]*)\)")


def rewrite(content, chapter_path, ref):
    folder = posixpath.dirname(posixpath.join(GUIDE, chapter_path.replace("\\", "/")))

    def link(match):
        target, hash_sign, anchor = match.group(1).partition("#")
        path = posixpath.normpath(posixpath.join(folder, target))
        if path == GUIDE or path.startswith(GUIDE + "/"):
            return match.group(0)
        return f"]({REPOSITORY}/blob/{ref}/{path}{hash_sign}{anchor})"

    return LINK.sub(link, content)


def walk(items, ref):
    for item in items:
        chapter = item.get("Chapter") if isinstance(item, dict) else None
        if not chapter:
            continue
        if chapter.get("path"):
            chapter["content"] = rewrite(chapter["content"], chapter["path"], ref)
        walk(chapter.get("sub_items", []), ref)


def main():
    if len(sys.argv) > 1 and sys.argv[1] == "supports":
        # Every renderer is supported.
        return
    _context, book = json.loads(sys.stdin.buffer.read().decode("utf-8"))
    ref = os.environ.get("TESSALY_SOURCE_REF") or "main"
    # mdBook 0.5 calls the chapters "items", earlier versions "sections".
    walk(book.get("items", book.get("sections", [])), ref)
    sys.stdout.write(json.dumps(book))


if __name__ == "__main__":
    main()
