#!/usr/bin/env python3
"""Turns docs/PRIVACY.md, TERMS.md and SUPPORT.md into the site's privacy, terms and help pages.

The Markdown files stay the one source: the apps show the same privacy text. Run after
changing any of them:  python3 site/make.py
"""
import html
import re
from pathlib import Path

SITE = Path(__file__).resolve().parent
DOCS = SITE.parent / "docs"
PAGES = {"PRIVACY.md": "privacy.html", "TERMS.md": "terms.html", "SUPPORT.md": "support.html"}


def contact() -> str:
    m = re.search(r'contact:\s*"([^"]*)"', (SITE / "downloads.js").read_text())
    return m.group(1).strip() if m else ""


def inline(text: str) -> str:
    text = html.escape(text, quote=False)
    text = re.sub(r"`([^`]+)`", r"<code>\1</code>", text)
    text = re.sub(r"\*\*([^*]+)\*\*", r"<strong>\1</strong>", text)

    def link(m: re.Match) -> str:
        href = PAGES.get(m.group(2), m.group(2))
        return f'<a href="{html.escape(href)}">{m.group(1)}</a>'

    return re.sub(r"\[([^\]]+)\]\(([^)]+)\)", link, text)


def render(md: str) -> tuple[str, str]:
    out, title, para, items, kind = [], "", [], [], ""

    def flush():
        nonlocal para, items, kind
        if para:
            out.append(f"<p>{inline(' '.join(para))}</p>")
        if items:
            out.append(f"<{kind}>" + "".join(f"<li>{inline(i)}</li>" for i in items) + f"</{kind}>")
        para, items, kind = [], [], ""

    for raw in md.splitlines():
        line = raw.rstrip()
        heading = re.match(r"^(#{1,3}) (.*?)(?: \{#([\w-]+)\})?$", line)
        bullet = re.match(r"^(?:- |(\d+)\. )(.*)$", line)
        if heading:
            flush()
            level, text, anchor = len(heading.group(1)), heading.group(2), heading.group(3)
            if level == 1:
                title = text
                out.append(f"<h1>{inline(text)}</h1>")
            else:
                slug = anchor or re.sub(r"[^a-z0-9]+", "-", text.lower()).strip("-")
                out.append(f'<h{level} id="{slug}">{inline(text)}</h{level}>')
        elif bullet:
            if para:
                flush()
            want = "ol" if bullet.group(1) else "ul"
            if kind and kind != want:
                flush()
            kind = want
            items.append(bullet.group(2))
        elif line.startswith("  ") and items:
            items[-1] += " " + line.strip()
        elif not line:
            flush()
        elif line.startswith("Last changed:") and not para:
            out.append(f'<p class="stamp">{inline(line)}</p>')
        else:
            if items:
                flush()
            para.append(line)
    flush()
    return title, "\n".join(out)


SHELL = """<!doctype html>
<html lang="en">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width, initial-scale=1">
  <title>{title} · One for All</title>
  <meta name="theme-color" content="#0f3d34">
  <link rel="icon" href="icon.svg" type="image/svg+xml">
  <link rel="stylesheet" href="style.css">
</head>
<body>
  <header class="top">
    <a class="brand" href="./" aria-label="One for All, home"><img src="icon.svg" alt="" width="32" height="32"><span>One for All</span></a>
    <nav aria-label="Main"><a href="./#get">Download</a><a href="privacy.html">Privacy</a><a href="terms.html">Terms</a><a href="support.html">Help</a></nav>
  </header>
  <main class="doc">
{body}
  </main>
  <footer class="foot">
    <div class="foot-brand"><img src="icon.svg" alt="" width="24" height="24"> One for All</div>
    <nav aria-label="About"><a href="privacy.html">Privacy</a><a href="terms.html">Terms</a><a href="support.html">Help</a></nav>
    <p class="fine">Save only what you have the right to keep.</p>
  </footer>
</body>
</html>
"""


def main() -> None:
    mail = contact()
    for source, target in PAGES.items():
        md = (DOCS / source).read_text()
        if mail:
            md = md.replace("the address on the download page", f"[{mail}](mailto:{mail})")
        title, body = render(md)
        (SITE / target).write_text(SHELL.format(title=html.escape(title), body=body))
        print(f"{target}: {title}")
    if not mail:
        print("Note: no contact address in site/downloads.js; the stores ask for one.")


if __name__ == "__main__":
    main()
