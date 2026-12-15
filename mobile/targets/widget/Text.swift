// Texts and small values, the Swift twin of the helpers in src/widgets/snapshot-core.ts.
import Foundation

extension Snapshot {
  var inlineText: String {
    var p: [String] = []
    if needs_answer.total > 0 { p.append("\(needs_answer.total) need answer") }
    if screener.senders > 0 { p.append("\(screener.senders) in Screener") }
    return p.isEmpty ? "Inbox zero" : p.joined(separator: " · ")
  }
  var unreadText: String { needs_answer.unread > 0 ? "\(needs_answer.unread) new" : "all read" }
  var screenerText: String {
    switch screener.senders {
    case 0: return "Screener clear"
    case 1: return "1 sender to screen"
    default: return "\(screener.senders) senders to screen"
    }
  }
  var streakText: String {
    switch zero.streak {
    case 0: return "No streak yet"
    case 1: return "1 day"
    default: return "\(zero.streak) days"
    }
  }
  /// 1 at inbox zero, falling with open threads (0 at 20+).
  var zeroFill: Double { max(0, min(1, 1 - Double(open) / 20)) }
}

enum Fmt {
  private static let hm: DateFormatter = {
    let f = DateFormatter(); f.locale = Locale(identifier: "en_GB"); f.dateFormat = "HH:mm"; return f
  }()
  private static let wd: DateFormatter = {
    let f = DateFormatter(); f.locale = Locale(identifier: "en_GB"); f.dateFormat = "EEE HH:mm"; return f
  }()
  private static let head: DateFormatter = {
    let f = DateFormatter(); f.locale = Locale(identifier: "en_GB"); f.dateFormat = "EEEE d MMMM"; return f
  }()

  static func date(_ t: Int) -> Date { Date(timeIntervalSince1970: TimeInterval(t)) }

  /// Agenda time: "All day", "14:05", "Tomorrow 09:00", "Mon 09:00" (like agendaTime in time-core.ts).
  static func event(_ e: Snapshot.Event, now: Date) -> String {
    if e.all_day { return "All day" }
    let d = date(e.start)
    let cal = Calendar.current
    if cal.isDate(d, inSameDayAs: now) { return hm.string(from: d) }
    if let t = cal.date(byAdding: .day, value: 1, to: now), cal.isDate(d, inSameDayAs: t) { return "Tomorrow \(hm.string(from: d))" }
    return wd.string(from: d)
  }

  /// Row time: "now", "12 min", "3 h", "14:05", "Yesterday", "Mon" (like rowTime).
  static func row(_ t: Int, now: Date) -> String {
    let ago = Int(now.timeIntervalSince1970) - t
    if ago < 60 { return "now" }
    if ago < 3600 { return "\(ago / 60) min" }
    if ago < 6 * 3600 { return "\(ago / 3600) h" }
    let d = date(t)
    let cal = Calendar.current
    if cal.isDate(d, inSameDayAs: now) { return hm.string(from: d) }
    if cal.isDateInYesterday(d) { return "Yesterday" }
    return String(wd.string(from: d).prefix(3))
  }

  static func headline(_ now: Date) -> String { head.string(from: now) }
}
