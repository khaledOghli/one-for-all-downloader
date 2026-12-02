// node --test extension
const { test } = require("node:test");
const assert = require("node:assert");
const { isMedia, handOver } = require("./shared.js");

test("whole media only", () => {
  const m = (url, type = "", size = null) => isMedia({ url, type, size });
  assert.ok(m("https://a.com/x/master.m3u8?t=1"));
  assert.ok(m("https://a.com/x", "application/vnd.apple.mpegurl", 900));
  assert.ok(m("https://a.com/v.mp4", "video/mp4", 5e6));
  assert.ok(m("https://a.com/v", "audio/mpeg"));
  assert.ok(!m("https://a.com/seg-1.ts", "video/mp2t", 9e6));
  assert.ok(!m("https://a.com/seg-1.m4s", "video/mp4", 9e6));
  assert.ok(!m("https://a.com/click.mp3", "audio/mpeg", 9000));
  assert.ok(!m("https://a.com/page", "text/html", 9e6));
  assert.ok(!m("blob:https://a.com/1", "video/mp4"));
  assert.ok(!m("nonsense", "video/mp4"));
});

test("links into the app survive odd characters", () => {
  const u = new URL(handOver("https://a.com/?a=1&b=2#c", "It’s & more", ["https://a.com/x.m3u8?k=1&l=2"]));
  assert.equal(u.protocol, "oneforall:");
  assert.equal(u.searchParams.get("url"), "https://a.com/?a=1&b=2#c");
  assert.equal(u.searchParams.get("title"), "It’s & more");
  assert.deepEqual(u.searchParams.getAll("media"), ["https://a.com/x.m3u8?k=1&l=2"]);
});
