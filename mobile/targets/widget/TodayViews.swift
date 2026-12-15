// Today widget: the next events, the "Needs you" threads (large) and the zero streak.
import SwiftUI
import WidgetKit

struct EventRow: View {
  let ev: Snapshot.Event
  let now: Date
  var body: some View {
    HStack(alignment: .firstTextBaseline, spacing: 8) {
      Text(Fmt.event(ev, now: now)).font(Ink.sans(11, .medium)).foregroundStyle(Ink.acc).monospacedDigit()
        .frame(width: 96, alignment: .leading).lineLimit(1).minimumScaleFactor(0.8)
      VStack(alignment: .leading, spacing: 0) {
        Text(ev.title).font(Ink.serif(14)).foregroundStyle(Ink.ink).lineLimit(1)
        if let w = ev.where, !w.isEmpty {
          Text(w).font(Ink.sans(10)).foregroundStyle(Ink.mut).lineLimit(1)
        }
      }
    }
  }
}

struct TodayHead: View {
  let e: MailEntry
  var body: some View {
    HStack(alignment: .firstTextBaseline) {
      Text(Fmt.headline(e.date)).font(Ink.serif(17, .medium)).foregroundStyle(Ink.ink).lineLimit(1)
        .minimumScaleFactor(0.8)
      Spacer(minLength: 6)
      Link(destination: Links.zero) {
        HStack(spacing: 3) {
          Image(systemName: e.snap.zero.done_today ? "checkmark.circle.fill" : "flame")
          Text(e.snap.zero.streak > 0 ? "\(e.snap.zero.streak)" : "–").monospacedDigit()
        }
        .font(Ink.sans(11, .semibold)).foregroundStyle(e.snap.zero.done_today ? Ink.acc : Ink.mut)
      }
    }
  }
}

struct Agenda: View {
  let e: MailEntry
  let max: Int
  var body: some View {
    VStack(alignment: .leading, spacing: 6) {
      if e.snap.agenda.isEmpty {
        Text("No more events today").font(Ink.serif(14).italic()).foregroundStyle(Ink.mut)
      } else {
        ForEach(e.snap.agenda.prefix(max), id: \.self) { ev in
          Link(destination: Links.calendar) { EventRow(ev: ev, now: e.date) }
        }
      }
    }
  }
}

struct CountsLine: View {
  let s: Snapshot
  var body: some View {
    HStack(spacing: 10) {
      Link(destination: Links.needsAnswer) { stat(s.needs_answer.total, "need answer", s.needs_answer.unread > 0) }
      Link(destination: Links.screener) { stat(s.screener.senders, "to screen", false) }
      stat(s.waiting.total, "waiting", false)
    }
  }
  private func stat(_ n: Int, _ label: String, _ hot: Bool) -> some View {
    HStack(alignment: .firstTextBaseline, spacing: 3) {
      Text("\(n)").font(Ink.serif(15, .medium)).foregroundStyle(hot ? Ink.acc : Ink.ink).monospacedDigit()
      Text(label).font(Ink.sans(10)).foregroundStyle(Ink.mut).lineLimit(1)
    }
  }
}

struct TodayMedium: View {
  let e: MailEntry
  var body: some View {
    VStack(alignment: .leading, spacing: 8) {
      TodayHead(e: e)
      Agenda(e: e, max: 2)
      Spacer(minLength: 0)
      CountsLine(s: e.snap)
    }
    .widgetURL(Links.today)
  }
}

struct TodayLarge: View {
  let e: MailEntry
  var body: some View {
    VStack(alignment: .leading, spacing: 10) {
      TodayHead(e: e)
      Caption(text: "Agenda")
      Agenda(e: e, max: 3)
      Rectangle().fill(Ink.line).frame(height: 1)
      Caption(text: "Needs you")
      if e.snap.top.isEmpty {
        Text("Nothing needs you").font(Ink.serif(14).italic()).foregroundStyle(Ink.mut)
      } else {
        ForEach(e.snap.top.prefix(3), id: \.self) { TopRow(t: $0, now: e.date) }
      }
      Spacer(minLength: 0)
      CountsLine(s: e.snap)
    }
    .widgetURL(Links.today)
  }
}

struct TodayView: View {
  @Environment(\.widgetFamily) var family
  let e: MailEntry
  var body: some View {
    Group {
      if !e.paired { NotPaired() }
      else if family == .systemLarge { TodayLarge(e: e) }
      else { TodayMedium(e: e) }
    }
    .paper(family)
  }
}
