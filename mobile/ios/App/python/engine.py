"""The download engine inside the iPhone app. Runs in the app's own process:
iOS starts no other programs, so there is no ffmpeg and no JavaScript program.
Apple's engines do that work, reached through the built-in module `_ofa`."""

import hashlib
import io
import json
import os
import sys
import time
import urllib.request
import zipfile

import functools

import _ofa

os.environ.setdefault("XDG_CACHE_HOME", os.path.join(os.environ.get("OFA_DATA", ""), "cache"))


@functools.cache
def _prepare():
    import certifi
    import yt_dlp
    from yt_dlp.extractor.youtube.jsc._builtin.ejs import EJSBaseJCP
    from yt_dlp.extractor.youtube.jsc.provider import JsChallengeProviderError, register_preference, register_provider
    from yt_dlp.extractor.youtube.pot._provider import BuiltinIEContentProvider
    from yt_dlp.postprocessor.ffmpeg import FFmpegPostProcessor

    os.environ["SSL_CERT_FILE"] = certifi.where()
    # Looking for programs is pointless here, and starting one is an error.
    FFmpegPostProcessor._determine_executables = lambda self: None
    for name in ("available", "probe_available"):
        setattr(FFmpegPostProcessor, name, property(lambda self: False))
    FFmpegPostProcessor._versions = {}
    FFmpegPostProcessor._features = {}

    @register_provider
    class AppleJCP(EJSBaseJCP, BuiltinIEContentProvider):
        PROVIDER_NAME = "apple"
        JS_RUNTIME_NAME = "apple"

        def is_available(self, /):
            return self._available

        def _run_js_runtime(self, stdin, /):
            out = json.loads(_ofa.javascript(stdin))
            if out.get("error"):
                raise JsChallengeProviderError(out["error"])
            return out["text"]

    @register_preference(AppleJCP)
    def preference(provider, requests):
        return 2000

    return yt_dlp


class Log:
    def __init__(self):
        self.last = ""
        self.known = 0

    def debug(self, text):
        self.known += "already been recorded in the archive" in text
        if os.environ.get("OFA_VERBOSE"):
            print(text, file=sys.stderr, flush=True)

    info = warning = debug

    def error(self, text):
        self.last = text
        self.debug(text)


# H.264 and AAC first: what Photos, Messages and every other app accept. Picture and
# sound only as a pair, so no sound gets lost; the app joins them afterwards.
VIDEO = ("bv[vcodec^=avc1]+ba[acodec^=mp4a]/b[vcodec^=avc1]/bv[vcodec^=avc1]+ba[ext=m4a]/bv[vcodec^=avc1]+ba[ext=mp4]"
         "/b[vcodec~='^(h264|hvc1|hev1|h265)']/bv[vcodec~='^(hvc1|hev1)']+ba[acodec^=mp4a]/b[ext=mp4]/b")
SOUND = "ba[ext=m4a]/ba[acodec^=mp4a]/b[acodec^=mp4a]/ba[ext=mp3]/ba/b"


# A lost or patchy connection: trying another way of reading the site does not help.
NETWORK = ("timed out", "Connection", "connection", "Network is unreachable", "No route to host", "getaddrinfo",
           "nodename", "Errno 8", "Errno 50", "Errno 51", "Errno 60", "Errno 65", "IncompleteRead",
           "Unable to download webpage", "name resolution")
# The stream chosen at the first start, so that a later start continues the same file.
PIN = ".format"
PICTURES = (".jpg", ".jpeg", ".png", ".webp", ".avif", ".gif", ".heic")


def known(spec):
    """What was saved before. A set, so that nothing is noted before it is in place."""
    path = spec.get("archive")
    if not spec.get("skip") or not path or not os.path.exists(path):
        return None
    with open(path, encoding="utf-8") as f:
        return {line.strip() for line in f if line.strip()}


def entries(spec):
    """The links of a playlist, without downloading anything."""
    yt_dlp = _prepare()
    log = Log()
    options = {
        "extract_flat": "in_playlist", "quiet": True, "no_color": True, "socket_timeout": 30, "js_runtimes": {}, "logger": log,
        "cachedir": os.path.join(os.environ["OFA_DATA"], "cache"), "noplaylist": False, "playlistend": 100,
        "playlist_items": spec.get("items") or None, "download_archive": known(spec),
    }
    try:
        with yt_dlp.YoutubeDL(options) as y:
            info = y.extract_info(spec["url"], download=False)
            found = info.get("entries") if info else None
            found = [info] if info and found is None else [e for e in found or [] if e]
            fresh = [e for e in found if not y.in_download_archive(e)]
    except Exception as e:
        return {"error": log.last or str(e)}
    out = []
    for e in fresh:
        url = next((u for u in (e.get("webpage_url"), e.get("url")) if u and u.startswith(("http://", "https://"))), None)
        if url:
            out.append({"url": url, "title": e.get("title") or ""})
    return {"entries": out, "known": len(found) - len(fresh) + log.known} if out or found or log.known else {"error": log.last or "No video"}


def _bytes(f, seconds):
    s = f.get("filesize") or f.get("filesize_approx")
    if not s and f.get("tbr") and seconds:
        s = f["tbr"] * 125 * seconds
    return int(s) if s else None


def _picture(e):
    """A small picture of a playlist entry or video: the smallest that is still sharp."""
    pics = [t for t in e.get("thumbnails") or [] if t.get("url", "").startswith("https://")]
    sharp = [t for t in pics if (t.get("width") or 0) >= 320]
    pick = min(sharp, key=lambda t: t.get("width") or 0) if sharp else (pics[-1] if pics else None)
    return pick["url"] if pick else (e.get("thumbnail") if str(e.get("thumbnail", "")).startswith("https://") else None)


def choose(kind, height, av1):
    """The format wanted, as the download asks for it."""
    sound = kind in ("m4a", "mp3")
    # Above 1080p YouTube offers only AV1, which newer iPhones play.
    video = f"bv[vcodec^=av01][height>1080]+ba[acodec^=mp4a]/{VIDEO}" if av1 and (height or 0) > 1080 else VIDEO
    return {
        "format": (f"ba[ext=mp3]/{SOUND}" if kind == "mp3" else SOUND) if sound else video,
        # Stereo: surround is twice the size on a phone.
        "format_sort": ([] if sound else [f"res:{height or 1080}"]) + ["channels:2"],
    }


def qualities(y, info, av1):
    """Each height this iPhone can save, with the size it comes to. The download's own
    format choice makes each one, so the size is that of the file that comes."""
    import copy

    seconds = info.get("duration") or 0
    heights = sorted({min(f["height"], f.get("width") or f["height"]) for f in info.get("formats") or []
                      if f.get("height") and f.get("vcodec") != "none"}, reverse=True)

    def picked(kind, height):
        params = {**y.params, **choose(kind, height, av1), "logger": Log()}
        try:
            with yt_dlp_module().YoutubeDL(params) as z:
                r = z.process_video_result(copy.deepcopy(info), download=False)
        except Exception:
            return None
        parts = r.get("requested_formats") or [r]
        sizes = [_bytes(f, seconds) for f in parts]
        # Worked out from the bitrate, not told by the site.
        exact = all(f.get("filesize") for f in parts)
        return parts, (sum(sizes) if all(sizes) else None), exact

    out, seen = [], set()
    for h in heights:
        got = picked("best", h)
        if not got:
            continue
        parts, size, exact = got
        v = next((f for f in parts if f.get("vcodec") not in (None, "none")), parts[0])
        short = min(v.get("height") or h, v.get("width") or h)
        if short in seen or short > h:
            continue
        seen.add(short)
        c = str(v.get("vcodec") or "")
        codec = "AV1" if c.startswith("av01") else "H.265" if c.startswith(("hvc1", "hev1", "h265")) else "H.264"
        out.append({"height": short, "fps": round(v.get("fps") or 0), "size": size, "exact": exact, "codec": codec})
    sound = picked("m4a", None)
    return out, sound[1] if sound else None


def yt_dlp_module():
    return _prepare()


def _info_file(spec):
    key = hashlib.sha256(spec["url"].encode()).hexdigest()[:24]
    return os.path.join(os.environ["OFA_DATA"], "cache", f"look-{key}.json")


def look(spec):
    """What a link holds, before anything is saved: the real qualities with their sizes,
    or the videos of a playlist with their pictures."""
    yt_dlp = _prepare()
    log = Log()
    listing = bool(spec.get("list"))
    options = {
        "quiet": True, "no_color": True, "socket_timeout": 30, "js_runtimes": {}, "logger": log,
        "cachedir": os.path.join(os.environ["OFA_DATA"], "cache"), "noplaylist": not listing,
        "extract_flat": "in_playlist" if listing else False, "playlistend": 500,
    }
    # Not given to yt-dlp: it would leave out what was saved before instead of marking it.
    saved = known({**spec, "skip": True}) or set()

    def was_saved(e):
        site = (e.get("ie_key") or e.get("extractor_key") or e.get("extractor") or "").lower()
        return f"{site} {e.get('id')}" in saved
    try:
        with yt_dlp.YoutubeDL(options) as y:
            info = y.extract_info(spec["url"], download=False)
            if not info:
                return {"error": log.last or "No video"}
            entries = info.get("entries")
            if listing or entries is not None:
                found = [e for e in entries or [] if e]
                items = []
                for e in found:
                    url = next((u for u in (e.get("webpage_url"), e.get("url")) if u and u.startswith(("http://", "https://"))), None)
                    if url:
                        items.append({"url": url, "title": e.get("title") or "", "duration": e.get("duration"),
                                      "thumbnail": _picture(e), "saved": was_saved(e)})
                return {"look": {"title": info.get("title") or "", "list": True, "entries": items, "uploader": info.get("uploader") or info.get("channel") or ""}}
            heights, audio = qualities(y, info, bool(spec.get("av1")))
            # The download uses this instead of asking the site again, while it is fresh.
            path = _info_file(spec)
            os.makedirs(os.path.dirname(path), exist_ok=True)
            with open(path + ".tmp", "w", encoding="utf-8") as f:
                json.dump(y.sanitize_info(info), f)
            os.replace(path + ".tmp", path)
            return {"look": {
                "title": info.get("title") or "", "list": False, "thumbnail": _picture(info),
                "duration": info.get("duration"), "uploader": info.get("uploader") or info.get("channel") or "",
                "qualities": heights, "audio": audio, "saved": was_saved(info)}}
    except Exception as e:
        return {"error": log.last or str(e)}


def download(spec):
    yt_dlp = _prepare()
    job, kind = spec["id"], spec["kind"]
    height = spec.get("height") or {"p720": 720, "p480": 480}.get(kind)
    state = {"shown": 0.0, "title": ""}
    marks = {}

    def hook(d):
        if _ofa.canceled(job):
            # The only kind that ends a playlist too.
            raise yt_dlp.utils.DownloadCancelled("Canceled")
        now = time.monotonic()
        info = d.get("info_dict") or {}
        if d["status"] == "finished" and info.get("id") and info.get("extractor_key") and d.get("filename"):
            artist = info.get("artist") or ", ".join(info.get("artists") or []) or info.get("channel") or info.get("uploader") or ""
            marks[os.path.basename(d["filename"])] = {
                "mark": f'{info["extractor_key"].lower()} {info["id"]}', "title": info.get("track") or info.get("title") or "", "artist": artist}
        if d["status"] == "downloading" and now - state["shown"] > 0.3:
            state["shown"] = now
            total = d.get("total_bytes") or d.get("total_bytes_estimate") or 0
            count = d.get("fragment_count") or 0
            share = d["downloaded_bytes"] / total if total else (d.get("fragment_index") or 0) / count if count else 0
            report(title=info.get("title") or "", share=min(share, 1.0), eta=d.get("eta") or 0, sound=info.get("vcodec") == "none")

    def report(**what):
        _ofa.emit(json.dumps({"id": job, **what}))

    chosen = choose(kind, height, spec.get("av1"))
    # A video continued hours later is asked for again, and the site may now offer other
    # streams first. The one begun before is asked for first, so its kept part is used.
    single, pin = not spec.get("list"), os.path.join(spec["dir"], PIN)
    # Each start adds the stream it began; the last one has the newest part.
    if single and spec.get("resume") and os.path.exists(pin):
        with open(pin, encoding="utf-8") as f:
            was = ([line.strip() for line in f if line.strip()] or [""])[-1]
        if was and all(c.isalnum() or c in "+-_." for c in was):
            chosen["format"] = f"{was}/{chosen['format']}"
    elif os.path.exists(pin):
        os.remove(pin)
    base = {
        "outtmpl": os.path.join(spec["dir"], "%(title).110B~ofa~%(id).40B.%(ext)s"),
        **chosen,
        "print_to_file": {"before_dl": [("%(format_id)s", pin)]} if single else {},
        # It becomes the cover.
        "writethumbnail": kind == "mp3",
        "noplaylist": not spec.get("list"),
        "playlistend": 100,
        "playlist_items": spec.get("items") or None,
        "download_archive": known(spec),
        "fixup": "never",
        "updatetime": False,
        "noprogress": True,
        "quiet": True,
        "no_color": True,
        # A slow or patchy network: many tries, each waiting longer, and what arrived
        # stays in .part files for the next start.
        "retries": 20,
        "fragment_retries": 20,
        "retry_sleep_functions": {"http": lambda n: min(2 ** n, 30), "fragment": lambda n: min(2 ** n, 30)},
        "continuedl": True,
        # Sites slow down one long request; ten-megabyte pieces keep the full speed.
        "http_chunk_size": 10 << 20,
        "socket_timeout": 30,
        "concurrent_fragment_downloads": 4,
        "progress_hooks": [hook],
        "cachedir": os.path.join(os.environ["OFA_DATA"], "cache"),
        "js_runtimes": {},
        # What a pause interrupted is used again.
        "overwrites": not spec.get("resume"),
        # Otherwise a pair that nobody here can merge counts as a failure, and one
        # missing video would end a playlist.
        "ignoreerrors": True if spec.get("list") else "only_download",
    }
    ways = [{}, {"extractor_retries": 3, "source_address": "0.0.0.0"}, {"force_generic_extractor": True}]
    failure = "It did not work"
    # Looked at moments ago: the site need not be asked again. Its links last hours.
    looked = _info_file(spec)
    reuse = not spec.get("list") and os.path.exists(looked) and time.time() - os.path.getmtime(looked) < 1200
    for way in ways:
        log = Log()
        try:
            with yt_dlp.YoutubeDL({**base, **way, "logger": log}) as y:
                report(step="Looking")
                if reuse and not way:
                    with open(looked, encoding="utf-8") as f:
                        info = y.process_ie_result(json.load(f), download=True)
                else:
                    info = y.extract_info(spec["url"], download=True)
            first = (info.get("entries") or [info])[0] if info else {}
            files = sorted(f for f in os.listdir(spec["dir"]) if not f.endswith((".part", ".ytdl")) and "~ofa~" in f)
            covers = [f for f in files if f.lower().endswith(PICTURES)]
            files = [f for f in files if f not in covers]
            if files:
                return {"covers": covers, "title": (info or {}).get("title") or first.get("title") or "", "files": files, "marks": marks, "page": spec["url"]}
            if log.known and not log.last:
                return {"files": [], "known": log.known}
            if _ofa.canceled(job):
                return {"canceled": True}
            failure = log.last or failure
            if any(t in failure for t in NETWORK):
                break
        except Exception as e:
            if _ofa.canceled(job) or "Canceled" in repr(e):
                return {"canceled": True}
            failure = log.last or str(e)
            # Another way only helps when the reader or the network is the problem.
            if any(t in failure for t in ("DRM", "Private", "ign in", "login", "country") + NETWORK):
                break
    return {"error": failure}


def refresh(spec):
    """Sites change every week. Once a day a newer engine is fetched, checked against
    the checksum PyPI publishes, and used from the next start on."""
    import certifi
    import ssl

    from yt_dlp.version import __version__

    home = spec["dir"]
    tls = ssl.create_default_context(cafile=certifi.where())
    with urllib.request.urlopen("https://pypi.org/pypi/yt-dlp/json", timeout=20, context=tls) as r:
        about = json.load(r)
    newest = about["info"]["version"]
    number = lambda v: [int(x) for x in v.split(".") if x.isdigit()]
    if number(newest) <= number(__version__):
        return {"version": __version__, "new": False}
    wheel = next(u for u in about["urls"] if u["packagetype"] == "bdist_wheel" and u["filename"].endswith("py3-none-any.whl"))
    with urllib.request.urlopen(wheel["url"], timeout=60, context=tls) as r:
        data = r.read(64 << 20)
    if hashlib.sha256(data).hexdigest() != wheel["digests"]["sha256"]:
        raise ValueError("The new engine does not match its checksum")
    target = os.path.join(home, newest)
    with zipfile.ZipFile(io.BytesIO(data)) as z:
        for name in z.namelist():
            if os.path.isabs(name) or ".." in name.split("/"):
                raise ValueError("The new engine holds something unexpected")
        z.extractall(target + ".part")
    os.replace(target + ".part", target)
    with open(os.path.join(home, "current.tmp"), "w") as f:
        f.write(newest)
    os.replace(os.path.join(home, "current.tmp"), os.path.join(home, "current"))
    return {"version": newest, "new": True}


def version(spec):
    from yt_dlp.version import __version__

    return {"version": __version__, "python": sys.version.split()[0]}


def call(name, spec):
    try:
        return json.dumps(globals()[name](json.loads(spec)))
    except BaseException as e:  # nothing may escape into the app
        import traceback

        return json.dumps({"error": f"{type(e).__name__}: {e}", "trace": traceback.format_exc()[-1500:]})
