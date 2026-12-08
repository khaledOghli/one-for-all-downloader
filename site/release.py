#!/usr/bin/env python3
"""Puts a published release on the website: its version, date and file sizes on the landing
page, and latest.json, the file the apps read once a day to tell people a newer version is out.

    site/release.py 1.1.0      (run by release.sh after the GitHub release is published)
"""
import datetime, json, os, re, subprocess, sys

here = os.path.dirname(os.path.abspath(__file__))
version = sys.argv[1]
tag = "v" + version
today = datetime.date.today()

# The real sizes, from the release itself.
assets = json.loads(subprocess.check_output(["gh", "release", "view", tag, "--json", "assets"]))["assets"]
sizes = {a["name"]: a["size"] for a in assets}

def shown(n):
    return f"{round(n / 1e6)} MB" if n >= 1e6 else f"{max(1, round(n / 1e3))} kB"

path = os.path.join(here, "downloads.js")
js = open(path).read()
js = re.sub(r'version: "[^"]*"', f'version: "{version}"', js, count=1)
js = re.sub(r'released: "[^"]*"', f'released: "{today.day} {today:%B %Y}"', js, count=1)
for name, size in sizes.items():
    js = re.sub(r'(REL \+ "' + re.escape(name) + r'", size: ")[^"]*"', lambda m: m.group(1) + shown(size) + '"', js)
open(path, "w").write(js)

# The text the landing page shows before its script runs.
path = os.path.join(here, "index.html")
html = open(path).read()
html = re.sub(r"(<span data-version>)[^<]*(</span>)", rf"\g<1>{version}\g<2>", html)
open(path, "w").write(html)

with open(os.path.join(here, "latest.json"), "w") as f:
    json.dump({"version": version, "released": today.isoformat(), "page": "https://one-for-all-app.vercel.app/#get"}, f, indent=2)
    f.write("\n")

print(f"website: version {version}, {len(sizes)} files")
