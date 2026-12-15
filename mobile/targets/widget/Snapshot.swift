// Widget data: the snapshot the app writes into the App Group (src/widgets/snapshot-core.ts),
// or the same JSON from GET /api/v1/widget. A change here needs the same change in both.
import Foundation
import Security

enum Shared {
  static let group = "group.com.kaihuman.mail"
  static let snapshotKey = "kmail.widget.snapshot"
  static let baseKey = "kmail.widget.base"
  static let tokenKey = "kmail.widget.token"
  static var defaults: UserDefaults? { UserDefaults(suiteName: group) }
}

struct Snapshot: Codable {
  struct Count: Codable { var total: Int; var unread: Int }
  struct Total: Codable { var total: Int }
  struct Screener: Codable { var senders: Int }
  struct Zero: Codable { var streak: Int; var best: Int; var done_today: Bool }
  struct Event: Codable, Hashable {
    var start: Int; var end: Int; var all_day: Bool; var title: String; var `where`: String?
  }
  struct Top: Codable, Hashable { var id: String; var from: String; var subject: String; var at: Int; var unread: Bool }

  var v: Int
  var at: Int
  var open: Int
  var needs_you: Int
  var needs_answer: Count
  var screener: Screener
  var waiting: Total
  var todos: Total
  var zero: Zero
  var agenda: [Event]
  var top: [Top]

  var date: Date { Date(timeIntervalSince1970: TimeInterval(at)) }

  static func load() -> Snapshot? {
    guard let s = Shared.defaults?.string(forKey: Shared.snapshotKey), let d = s.data(using: .utf8) else { return nil }
    return try? JSONDecoder().decode(Snapshot.self, from: d)
  }

  func save() {
    guard let d = try? JSONEncoder().encode(self), let s = String(data: d, encoding: .utf8) else { return }
    Shared.defaults?.set(s, forKey: Shared.snapshotKey)
  }

  /// Preview / placeholder data (matches fixtureSnapshot in snapshot-core.ts).
  static func sample(_ now: Date = .now) -> Snapshot {
    let t = Int(now.timeIntervalSince1970)
    return Snapshot(
      v: 1, at: t - 240, open: 7, needs_you: 2,
      needs_answer: Count(total: 4, unread: 2), screener: Screener(senders: 3),
      waiting: Total(total: 5), todos: Total(total: 2),
      zero: Zero(streak: 6, best: 11, done_today: false),
      agenda: [
        Event(start: t + 1800, end: t + 4500, all_day: false, title: "Design review", where: "Room 2"),
        Event(start: t + 5 * 3600, end: t + 6 * 3600, all_day: false, title: "Call with Mara", where: nil),
        Event(start: t + 26 * 3600, end: t + 27 * 3600, all_day: false, title: "Dentist", where: nil),
      ],
      top: [
        Top(id: "1001", from: "Mara Lindqvist", subject: "Contract draft, version 3", at: t - 1500, unread: true),
        Top(id: "1002", from: "Jonas Weber", subject: "Dinner on Friday?", at: t - 3 * 3600, unread: true),
        Top(id: "1003", from: "Acme Billing", subject: "Your invoice for December", at: t - 26 * 3600, unread: false),
      ])
  }

  /// Not paired yet: zeros, nothing listed.
  static let empty = Snapshot(
    v: 1, at: 0, open: 0, needs_you: 0, needs_answer: Count(total: 0, unread: 0),
    screener: Screener(senders: 0), waiting: Total(total: 0), todos: Total(total: 0),
    zero: Zero(streak: 0, best: 0, done_today: false), agenda: [], top: [])
}

/// The widget's own fetch: GET <base>/api/v1/widget?tzo= with the device Bearer token the app
/// shared through the Keychain group. Returns nil (keep the stored snapshot) on any failure.
enum Fetch {
  static func token() -> String? {
    // No kSecAttrAccessGroup: the query searches every group in the extension's
    // keychain-access-groups entitlement, which is only $(AppIdentifierPrefix)com.kaihuman.mail.shared.
    let q: [String: Any] = [
      kSecClass as String: kSecClassGenericPassword,
      kSecAttrAccount as String: Data(Shared.tokenKey.utf8),
      kSecReturnData as String: true,
      kSecMatchLimit as String: kSecMatchLimitOne,
    ]
    var out: CFTypeRef?
    guard SecItemCopyMatching(q as CFDictionary, &out) == errSecSuccess, let d = out as? Data else { return nil }
    return String(data: d, encoding: .utf8)
  }

  static func snapshot() async -> Snapshot? {
    guard let base = Shared.defaults?.string(forKey: Shared.baseKey), let tok = token() else { return nil }
    let tzo = -TimeZone.current.secondsFromGMT() / 60
    guard let url = URL(string: "\(base)/api/v1/widget?tzo=\(tzo)") else { return nil }
    var req = URLRequest(url: url, timeoutInterval: 8)
    req.setValue("Bearer \(tok)", forHTTPHeaderField: "Authorization")
    req.setValue("application/json", forHTTPHeaderField: "Accept")
    guard let (data, resp) = try? await URLSession.shared.data(for: req),
          (resp as? HTTPURLResponse)?.statusCode == 200,
          let s = try? JSONDecoder().decode(Snapshot.self, from: data) else { return nil }
    s.save()
    return s
  }
}
