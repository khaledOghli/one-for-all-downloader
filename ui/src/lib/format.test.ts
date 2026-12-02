import { expect, test } from "vitest";
import { bytes, clock, csv, fileKind, left, looksLikeLink, parseClock, splitInput, toolName } from "./format";

test("bytes", () => {
  expect([0, 999, 1000, 1_500_000, 999_900_000, 12e9].map(bytes)).toEqual(["0 B", "999 B", "1.0 kB", "1.5 MB", "1.0 GB", "12 GB"]);
});
test("clock round trip", () => {
  for (const s of [0, 5, 65, 3600, 3723]) expect(parseClock(clock(s))).toBe(s);
  expect(parseClock("1:02:03.5")).toBe(3723.5);
  for (const bad of ["", "abc", "1:75", "1:2:3:4", "-1", "1:"]) expect(parseClock(bad)).toBeNull();
});
test("left", () => {
  expect([0, 59, 61, 3700].map(left)).toEqual(["1 s left", "59 s left", "2 min left", "1 h 2 min left"]);
});
test("input", () => {
  expect(splitInput("https://a.com/1 https://b.com/2\n\nhttps://a.com/1")).toEqual(["https://a.com/1", "https://b.com/2"]);
  expect(splitInput("lofi beats to study")).toEqual(["lofi beats to study"]);
  expect(looksLikeLink("https://a.com/x")).toBe(true);
  expect(looksLikeLink("hello there")).toBe(false);
});
test("csv is inert", () => {
  expect(csv([["=1+1", 'a"b', 3]])).toBe(`'=1+1,"a""b",3`);
});

import { fromMinutes, nextAt, pickItems, toMinutes, whenText } from "./format";
import { expect as ok, test as check } from "vitest";

check("ranges mean the same as in the engine", () => {
  const p = (t: string) => pickItems(t, 10);
  ok(p("1-3, 5")).toEqual([0, 1, 2, 4]);
  ok(p("8-")).toEqual([7, 8, 9]);
  ok(p("-2")).toEqual([8, 9]);
  ok(p("9-99")).toEqual([8, 9]);
  ok(p("-50")).toHaveLength(10);
  ok(p("3,3,1")).toEqual([0, 2]);
  ok(p("")).toEqual([]);
  ok(p("20-")).toEqual([]);
  for (const bad of ["a", "0", "3-1", "1-2-3", "--1", "99999999999", "1-x", "-0", "-"]) ok(p(bad), bad).toBeNull();
});

check("times of day", () => {
  ok([toMinutes("01:30"), fromMinutes(1439), fromMinutes(0)]).toEqual([90, "23:59", "00:00"]);
  const noon = new Date(2026, 0, 5, 12, 0);
  ok(new Date(nextAt(60, noon) * 1000)).toEqual(new Date(2026, 0, 6, 1, 0));
  ok(new Date(nextAt(13 * 60, noon) * 1000)).toEqual(new Date(2026, 0, 5, 13, 0));
  ok(whenText(nextAt(60, noon), noon.getTime())).toMatch(/^tomorrow /);
});

test("a file is named by its kind, not its type code", () => {
    expect(fileKind("Report.PDF", "application/pdf")).toBe("PDF document");
    expect(fileKind("setup.exe")).toBe("Program");
    expect(fileKind("blob", "image/png")).toBe("Picture");
    expect(fileKind("big.bin", "application/octet-stream")).toBe("File");
});

test("the names of the programs inside are never shown", () => {
    expect(toolName("yt-dlp")).toBe("Site support");
    expect(toolName("something new")).toBe("A part of the app");
});
