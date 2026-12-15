// Deep links into the app (expo-router paths under the kmail scheme; snapshot-core.ts `link`).
import Foundation

enum Links {
  static let needsAnswer = URL(string: "kmail://list?view=needs-answer")!
  static let screener = URL(string: "kmail://screener")!
  static let today = URL(string: "kmail://today")!
  static let zero = URL(string: "kmail://zero")!
  static let calendar = URL(string: "kmail://calendar")!
  static let compose = URL(string: "kmail://compose")!
  static let pair = URL(string: "kmail://pair")!
  static func thread(_ id: String) -> URL {
    URL(string: "kmail://thread/\(id.addingPercentEncoding(withAllowedCharacters: .urlPathAllowed) ?? id)")!
  }
}
