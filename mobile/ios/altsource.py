#!/usr/bin/env python3
"""Puts a new iPhone build into the AltStore source on the website (site/altstore.json).

AltStore and SideStore read that file: people add it once, see One for All there, and get each
new version from it. The permissions must match the app exactly, or AltStore refuses to install,
so they are read from the build itself.
    ./ipa.sh && ./altsource.py "$TMPDIR/ofa-ipa/OneForAll-iPhone.ipa" v0.1.0
Then upload the .ipa to that GitHub release under the same name.
"""
import datetime
import json
import plistlib
import subprocess
import sys
import zipfile
from pathlib import Path

ipa, tag = Path(sys.argv[1]), sys.argv[2]
source = Path(__file__).resolve().parents[2] / "site" / "altstore.json"
with zipfile.ZipFile(ipa) as z:
    info = plistlib.loads(z.read("Payload/OneForAll.app/Info.plist"))
app = ipa.parent / "Payload" / "OneForAll.app"
signed = subprocess.run(["codesign", "-d", "--entitlements", ":-", str(app)], capture_output=True, check=True).stdout
entitlements = sorted(plistlib.loads(signed)) if signed.strip() else []

data = json.loads(source.read_text())
entry = data["apps"][0]
entry["appPermissions"] = {
    "entitlements": entitlements,
    "privacy": {k: v for k, v in info.items() if k.startswith("NS") and k.endswith("UsageDescription")},
}
version = {
    "version": info["CFBundleShortVersionString"],
    "buildVersion": info["CFBundleVersion"],
    "date": datetime.date.today().isoformat(),
    "localizedDescription": entry["versions"][0]["localizedDescription"] if entry["versions"] else "",
    "downloadURL": f"https://github.com/khaledOghli/one-for-all-downloader/releases/download/{tag}/OneForAll-iPhone.ipa",
    "size": ipa.stat().st_size,
    "minOSVersion": info["MinimumOSVersion"],
}
entry["versions"] = [version] + [v for v in entry["versions"] if v["downloadURL"] and v["buildVersion"] != version["buildVersion"]][:4]
source.write_text(json.dumps(data, indent=2, ensure_ascii=False) + "\n")
print(f"{source}: {version['version']} ({version['buildVersion']}), {version['size']} bytes")
