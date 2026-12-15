// Zero widget: a ring that fills towards inbox zero, the open count and the streak.
import SwiftUI
import WidgetKit

struct ZeroSmall: View {
  let e: MailEntry
  var body: some View {
    VStack(spacing: 6) {
      ZStack {
        Circle().stroke(Ink.line, lineWidth: 7)
        Circle().trim(from: 0, to: e.snap.zeroFill)
          .stroke(Ink.acc, style: StrokeStyle(lineWidth: 7, lineCap: .round))
          .rotationEffect(.degrees(-90))
        VStack(spacing: -2) {
          Text(e.snap.open == 0 ? "0" : "\(e.snap.open)").font(Ink.serif(28, .light)).foregroundStyle(Ink.ink)
            .monospacedDigit().minimumScaleFactor(0.6)
          Text(e.snap.open == 0 ? "zero" : "open").font(Ink.sans(10)).foregroundStyle(Ink.mut)
        }
      }
      .padding(.horizontal, 10)
      HStack(spacing: 3) {
        Image(systemName: e.snap.zero.done_today ? "checkmark.circle.fill" : "flame")
        Text(e.snap.streakText)
      }
      .font(Ink.sans(11, .semibold)).foregroundStyle(e.snap.zero.done_today ? Ink.acc : Ink.ink2)
    }
    .widgetURL(Links.zero)
  }
}

struct ZeroCircular: View {
  let e: MailEntry
  var body: some View {
    Gauge(value: e.snap.zeroFill) {
      Image(systemName: "flame")
    } currentValueLabel: {
      Text("\(e.snap.zero.streak)").font(Ink.serif(18, .medium)).widgetAccentable()
    }
    .gaugeStyle(.accessoryCircularCapacity)
    .widgetURL(Links.zero)
  }
}

struct ZeroView: View {
  @Environment(\.widgetFamily) var family
  let e: MailEntry
  var body: some View {
    Group {
      if family == .accessoryCircular { ZeroCircular(e: e) }
      else if !e.paired { NotPaired() }
      else { ZeroSmall(e: e) }
    }
    .paper(family)
  }
}
