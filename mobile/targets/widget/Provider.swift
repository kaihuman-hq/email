// One timeline provider for every widget: the stored snapshot, refreshed from the server when it
// is older than 10 minutes; next reload asked for in 15 minutes (or when the next event starts).
import WidgetKit

struct MailEntry: TimelineEntry {
  let date: Date
  let snap: Snapshot
  let paired: Bool
}

struct MailProvider: TimelineProvider {
  func placeholder(in context: Context) -> MailEntry { MailEntry(date: .now, snap: .sample(), paired: true) }

  func getSnapshot(in context: Context, completion: @escaping (MailEntry) -> Void) {
    if context.isPreview, Snapshot.load() == nil {
      completion(placeholder(in: context)); return
    }
    completion(entry(Snapshot.load()))
  }

  func getTimeline(in context: Context, completion: @escaping (Timeline<MailEntry>) -> Void) {
    Task {
      var snap = Snapshot.load()
      if snap.map({ Date.now.timeIntervalSince($0.date) > 600 }) ?? true, let fresh = await Fetch.snapshot() {
        snap = fresh
      }
      let now = Date.now
      var next = now.addingTimeInterval(15 * 60)
      // Re-render when the next event starts or ends, so "Next" moves on.
      if let s = snap {
        let edges = s.agenda.flatMap { [$0.start, $0.end] }.map { Date(timeIntervalSince1970: TimeInterval($0)) }
        if let e = edges.filter({ $0 > now }).min(), e < next { next = e }
      }
      completion(Timeline(entries: [entry(snap, at: now)], policy: .after(next)))
    }
  }

  private func entry(_ s: Snapshot?, at d: Date = .now) -> MailEntry {
    let now = Int(d.timeIntervalSince1970)
    guard var s else { return MailEntry(date: d, snap: .empty, paired: false) }
    s.agenda = s.agenda.filter { $0.end > now }
    return MailEntry(date: d, snap: s, paired: true)
  }
}
