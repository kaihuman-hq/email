// Control Center / Lock Screen / Action button: "New mail" opens the composer.
// In _shared so it is compiled into the app as well (needed for openAppWhenRun intents).
import AppIntents
import SwiftUI
import WidgetKit

@available(iOS 18.0, *)
struct OpenComposeIntent: AppIntent {
  static let title: LocalizedStringResource = "New mail"
  static let description = IntentDescription("Opens kaihuman Mail with a new message.")
  static let isDiscoverable = true
  static let openAppWhenRun = true

  @MainActor
  func perform() async throws -> some IntentResult & OpensIntent {
    .result(opensIntent: OpenURLIntent(URL(string: "kmail://compose")!))
  }
}

@available(iOS 18.0, *)
struct ComposeControl: ControlWidget {
  static let kind = "com.kaihuman.mail.compose"
  var body: some ControlWidgetConfiguration {
    StaticControlConfiguration(kind: Self.kind) {
      ControlWidgetButton(action: OpenComposeIntent()) {
        Label("New mail", systemImage: "square.and.pencil")
      }
    }
    .displayName("New mail")
    .description("Write a new email in kaihuman Mail.")
  }
}
