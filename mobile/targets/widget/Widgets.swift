// The widget bundle: Inbox, Today, Zero streak and (iOS 18) the Compose control.
import SwiftUI
import WidgetKit

struct InboxWidget: Widget {
  let kind = "inbox"
  var body: some WidgetConfiguration {
    StaticConfiguration(kind: kind, provider: MailProvider()) { InboxView(e: $0) }
      .configurationDisplayName("Needs answer")
      .description("What waits for your answer, and who waits in the Screener.")
      .supportedFamilies([.systemSmall, .systemMedium, .accessoryCircular, .accessoryRectangular, .accessoryInline])
  }
}

struct TodayWidget: Widget {
  let kind = "today"
  var body: some WidgetConfiguration {
    StaticConfiguration(kind: kind, provider: MailProvider()) { TodayView(e: $0) }
      .configurationDisplayName("Today")
      .description("Your next events, the mail that needs you and your streak.")
      .supportedFamilies([.systemMedium, .systemLarge])
  }
}

struct ZeroWidget: Widget {
  let kind = "zero"
  var body: some WidgetConfiguration {
    StaticConfiguration(kind: kind, provider: MailProvider()) { ZeroView(e: $0) }
      .configurationDisplayName("Inbox zero")
      .description("Open threads and your inbox-zero streak.")
      .supportedFamilies([.systemSmall, .accessoryCircular])
  }
}

@main
struct KmailWidgets: WidgetBundle {
  var body: some Widget {
    InboxWidget()
    TodayWidget()
    ZeroWidget()
    if #available(iOS 18.0, *) {
      ComposeControl()
    }
  }
}

#Preview("Inbox medium", as: .systemMedium) { InboxWidget() } timeline: {
  MailEntry(date: .now, snap: .sample(), paired: true)
}
#Preview("Today large", as: .systemLarge) { TodayWidget() } timeline: {
  MailEntry(date: .now, snap: .sample(), paired: true)
}
