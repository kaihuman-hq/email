// Inbox widget: Needs answer count + Screener; medium adds the newest "Needs you" threads.
import SwiftUI
import WidgetKit

struct InboxSmall: View {
  let e: MailEntry
  var body: some View {
    VStack(alignment: .leading, spacing: 2) {
      Caption(text: "Needs answer")
      Spacer(minLength: 0)
      Text("\(e.snap.needs_answer.total)").font(Ink.serif(52, .light)).foregroundStyle(Ink.ink)
        .minimumScaleFactor(0.5).lineLimit(1)
      Text(e.snap.unreadText).font(Ink.sans(13, .medium))
        .foregroundStyle(e.snap.needs_answer.unread > 0 ? Ink.acc : Ink.mut)
      Spacer(minLength: 0)
      Text(e.snap.screenerText).font(Ink.sans(11)).foregroundStyle(Ink.mut).lineLimit(1)
    }
    .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .leading)
    .widgetURL(Links.needsAnswer)
  }
}

struct TopRow: View {
  let t: Snapshot.Top
  let now: Date
  var body: some View {
    Link(destination: Links.thread(t.id)) {
      HStack(alignment: .firstTextBaseline, spacing: 6) {
        Dot(on: t.unread)
        VStack(alignment: .leading, spacing: 0) {
          HStack(alignment: .firstTextBaseline) {
            Text(t.from).font(Ink.serif(14, t.unread ? .semibold : .regular)).foregroundStyle(Ink.ink).lineLimit(1)
            Spacer(minLength: 4)
            Text(Fmt.row(t.at, now: now)).font(Ink.sans(10)).foregroundStyle(Ink.mut).monospacedDigit()
          }
          Text(t.subject).font(Ink.sans(11)).foregroundStyle(Ink.ink2).lineLimit(1)
        }
      }
    }
  }
}

struct InboxMedium: View {
  let e: MailEntry
  var body: some View {
    HStack(alignment: .top, spacing: 14) {
      VStack(alignment: .leading, spacing: 2) {
        Caption(text: "Needs answer")
        Text("\(e.snap.needs_answer.total)").font(Ink.serif(44, .light)).foregroundStyle(Ink.ink)
          .minimumScaleFactor(0.5).lineLimit(1)
        Text(e.snap.unreadText).font(Ink.sans(12, .medium))
          .foregroundStyle(e.snap.needs_answer.unread > 0 ? Ink.acc : Ink.mut)
        Spacer(minLength: 0)
        Link(destination: Links.screener) {
          Text(e.snap.screenerText).font(Ink.sans(11)).foregroundStyle(Ink.mut).lineLimit(2)
        }
      }
      .frame(width: 96, alignment: .leading)
      Rectangle().fill(Ink.line).frame(width: 1)
      VStack(alignment: .leading, spacing: 8) {
        Caption(text: "Needs you")
        if e.snap.top.isEmpty {
          Spacer(minLength: 0)
          Text("Nothing needs you").font(Ink.serif(15).italic()).foregroundStyle(Ink.mut)
          Spacer(minLength: 0)
        } else {
          ForEach(e.snap.top.prefix(3), id: \.self) { TopRow(t: $0, now: e.date) }
          Spacer(minLength: 0)
        }
      }
      .frame(maxWidth: .infinity, alignment: .leading)
    }
    .widgetURL(Links.needsAnswer)
  }
}

/// Lock Screen: circular = the count, rectangular = three short lines, inline = one line.
struct InboxCircular: View {
  let e: MailEntry
  var body: some View {
    ZStack {
      AccessoryWidgetBackground()
      VStack(spacing: 0) {
        Image(systemName: "envelope").font(.system(size: 11, weight: .semibold))
        Text("\(e.snap.needs_answer.total)").font(Ink.serif(22, .medium)).widgetAccentable()
          .minimumScaleFactor(0.6)
      }
    }
    .widgetURL(Links.needsAnswer)
  }
}

struct InboxRectangular: View {
  let e: MailEntry
  var body: some View {
    VStack(alignment: .leading, spacing: 0) {
      Text("\(e.snap.needs_answer.total) need answer").font(.headline).widgetAccentable().lineLimit(1)
      Text(e.snap.screenerText).font(.caption).lineLimit(1)
      if let ev = e.snap.agenda.first {
        Text("\(Fmt.event(ev, now: e.date)) \(ev.title)").font(.caption).lineLimit(1)
      } else {
        Text(e.snap.zero.streak > 0 ? "Streak \(e.snap.streakText)" : e.snap.unreadText).font(.caption).lineLimit(1)
      }
    }
    .frame(maxWidth: .infinity, alignment: .leading)
    .widgetURL(Links.needsAnswer)
  }
}

struct InboxInline: View {
  let e: MailEntry
  var body: some View {
    Label(e.snap.inlineText, systemImage: "envelope").widgetURL(Links.needsAnswer)
  }
}

struct InboxView: View {
  @Environment(\.widgetFamily) var family
  let e: MailEntry
  var body: some View {
    Group {
      if !e.paired && !family.isAccessory {
        NotPaired()
      } else {
        switch family {
        case .systemMedium: InboxMedium(e: e)
        case .accessoryCircular: InboxCircular(e: e)
        case .accessoryRectangular: InboxRectangular(e: e)
        case .accessoryInline: InboxInline(e: e)
        default: InboxSmall(e: e)
        }
      }
    }
    .paper(family)
  }
}

struct NotPaired: View {
  var body: some View {
    VStack(alignment: .leading, spacing: 6) {
      Caption(text: "kaihuman Mail")
      Spacer(minLength: 0)
      Text("Open the app to connect").font(Ink.serif(16).italic()).foregroundStyle(Ink.ink2)
    }
    .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .leading)
    .widgetURL(Links.pair)
  }
}

extension WidgetFamily {
  var isAccessory: Bool { self == .accessoryCircular || self == .accessoryRectangular || self == .accessoryInline }
}
