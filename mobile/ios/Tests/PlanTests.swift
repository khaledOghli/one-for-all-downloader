import Foundation
import Testing

@testable import OneForAll

struct PlanTests {
    @Test(arguments: [("1-10, 15, 20-", "1-10,15,20-"), ("3", "3"), (" 2 - 4 ", "2-4"), ("7-7", "7-7"), ("", ""), ("  ", ""), ("20-", "20-")])
    func `parts of a playlist`(text: String, want: String) { #expect(parts(of: text) == want) }

    @Test(arguments: ["0", "a", "5-2", "1,,2", ",", "1-2-3", "-3", "1:5", "1;2", "1 2", "--exec x", "1-inf", "١", "999999", "1.5", "1\n;2"])
    func `nonsense is no part of a playlist`(text: String) { #expect(parts(of: text) == nil) }

    @Test func `not more parts than sensible`() {
        #expect(parts(of: Array(repeating: "1", count: 100).joined(separator: ",")) != nil)
        #expect(parts(of: Array(repeating: "1", count: 101).joined(separator: ",")) == nil)
    }

    private var berlin: Calendar {
        var c = Calendar(identifier: .gregorian)
        c.timeZone = TimeZone(identifier: "Europe/Berlin")!
        return c
    }
    private func day(_ y: Int, _ m: Int, _ d: Int, _ h: Int = 0, _ min: Int = 0) -> Date { berlin.date(from: DateComponents(year: y, month: m, day: d, hour: h, minute: min))! }

    @Test func `the next start`() {
        let evening = day(2026, 12, 1, 22, 30)
        #expect(When.now.start(evening, now: evening) == nil)
        #expect(When.hour.start(evening, now: evening) == day(2026, 12, 1, 23, 30))
        #expect(When.tonight.start(evening, now: evening, calendar: berlin) == day(2026, 12, 2, 1))
        #expect(When.tonight.start(evening, now: day(2026, 12, 2, 0, 59), calendar: berlin) == day(2026, 12, 2, 1))
        #expect(When.tonight.start(evening, now: day(2026, 12, 2, 1), calendar: berlin) == day(2026, 12, 3, 1))
        #expect(When.tonight.start(evening, now: day(2026, 12, 31, 12), calendar: berlin) == day(2027, 1, 1, 1))
        #expect(When.date.start(day(2026, 12, 5), now: evening) == day(2026, 12, 5))
        #expect(When.date.start(day(2026, 11, 5), now: evening) == nil)
    }

    @Test func `one every so often`() {
        let first = day(2026, 10, 24, 12)
        #expect(Every.none.times(3, from: first) == [first, first, first])
        #expect(Every.hour.times(3, from: first, calendar: berlin) == [first, first + 3_600, first + 7_200])
        #expect(Every.hours.times(2, from: first, calendar: berlin) == [first, first + 21_600])
        // The clocks go back on the 25th.
        #expect(Every.day.times(3, from: first, calendar: berlin) == [first, day(2026, 10, 25, 12), day(2026, 10, 26, 12)])
        #expect(Every.day.times(0, from: first).isEmpty)
    }

    @Test func `the sheet makes a plan`() {
        var d = Draft()
        #expect(d.plan() == Plan())
        d.items = "junk"
        d.every = .day
        d.skip = true
        #expect(d.fine && d.plan() == Plan())
        d.list = true
        #expect(!d.fine)
        d.items = "2-3"
        #expect(d.fine && d.plan() == Plan(every: .day, items: "2-3", skip: true))
    }

    @Test(arguments: [("https://www.youtube.com/playlist?list=PL1", true), ("https://www.youtube.com/watch?v=a&list=PL1", false), ("https://youtu.be/a?list=PL1", false), ("https://soundcloud.com/a/sets/b", true), ("https://a.com/v", false)])
    func `a page that is a playlist is taken whole`(text: String, want: Bool) { #expect(Draft(URL(string: text)).list == want) }

    private func job(_ name: String, _ age: Double, _ body: (inout Job) -> Void = { _ in }) -> Job {
        var j = Job(id: name, url: URL(string: "https://a.com/\(name)")!, choice: .best, created: Date(timeIntervalSince1970: 1_000 - age))
        body(&j)
        return j
    }
    private let now = Date(timeIntervalSince1970: 2_000)

    @Test func `which comes next`() {
        let a = job("a", 10), b = job("b", 20), c = job("c", 5) { $0.front = .now }, done = job("d", 99) { $0.state = .done }
        #expect(Gate(now: now).next([a, b, done])?.id == "b")
        #expect(Gate(now: now).next([a, b, c])?.id == "c")
        #expect(Gate(now: now, paused: true).next([a, b, c]) == nil)
        #expect(Gate(now: now, noWifi: true).next([a, b, c]) == nil)
    }

    @Test func `nothing starts before its time`() {
        let later = job("l", 50) { $0.plan = Plan(start: Date(timeIntervalSince1970: 2_001)) }, due = job("e", 1) { $0.plan = Plan(start: Date(timeIntervalSince1970: 1_999)) }
        #expect(Gate(now: now).next([later]) == nil)
        #expect(Gate(now: now).hold(later) == .later(Date(timeIntervalSince1970: 2_001)))
        #expect(Gate(now: now).next([later, due])?.id == "e")
        #expect(Gate(now: now + 2).next([later])?.id == "l")
        // A playlist that comes bit by bit is read right away.
        let drip = job("p", 1) { $0.list = true; $0.plan = Plan(start: Date(timeIntervalSince1970: 9_000), every: .day) }
        #expect(Gate(now: now).next([drip])?.id == "p")
    }

    @Test func `converting needs the screen and no network`() {
        let c = job("c", 1) { $0.change = Job.Change(edit: .p720, files: [], photos: false) }
        #expect(Gate(now: now, noWifi: true).next([c])?.id == "c")
        #expect(Gate(now: now, screen: false).next([c]) == nil)
    }

    @Test func `lists from before still open`() throws {
        let old = #"[{"id":"1","url":"https:\/\/a.com","choice":"best","list":true,"title":"","state":"waiting","share":0,"step":"","files":[],"error":"","created":7}]"#
        #expect(try JSONDecoder().decode([Job].self, from: Data(old.utf8)).first?.plan == nil)
        #expect(try JSONDecoder().decode([Pending].self, from: Data(#"[{"url":"https:\/\/a.com","title":"","choice":"m4a","list":false}]"#.utf8)).count == 1)
    }

    @Test(arguments: [("https://a.com/x", true), ("HTTP://a.com", true), ("file:///etc/passwd", false), ("javascript:alert(1)", false), ("oneforall://x", false), ("ftp://a.com", false), ("https://", false), ("data:text/html,x", false)])
    func `only links of the web`(text: String, want: Bool) { #expect(URL(string: text).map(isWeb) ?? false == want) }

    @Test(arguments: [("1:05", 65.0), ("65", 65), ("0:01:05.5", 65.5), ("1:02:03", 3723), ("90:00", 5400), ("1,5", 1.5), (" 7 ", 7)])
    func `times people write`(text: String, want: Double) { #expect(seconds(text) == want) }
    @Test(arguments: ["", "a", "1:60", "1:70:00", "-1", "1:", "1:2:3:4", "1e5"])
    func `what is no time`(text: String) { #expect(seconds(text) == nil) }
    @Test func `lengths are shown`() { #expect(clock(5.4) == "0:05" && clock(65) == "1:05" && clock(3_725) == "1:02:05") }
}
