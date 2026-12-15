// "Ink & paper" for widgets: asset colors from expo-target.config.js, serif numbers.
import SwiftUI
import WidgetKit

enum Ink {
  static let ink = Color("ink")
  static let ink2 = Color("ink2")
  static let mut = Color("mut")
  static let line = Color("line")
  static let paper2 = Color("paper2")
  static let accSub = Color("accSub")
  static let acc = Color.accentColor
  static let paper = Color("paper")

  static func serif(_ size: CGFloat, _ weight: Font.Weight = .regular) -> Font {
    .system(size: size, weight: weight, design: .serif)
  }
  static func sans(_ size: CGFloat, _ weight: Font.Weight = .regular) -> Font {
    .system(size: size, weight: weight, design: .default)
  }
}

/// Small caps-like caption: "NEEDS ANSWER".
struct Caption: View {
  let text: String
  var body: some View {
    Text(text.uppercased()).font(Ink.sans(10, .semibold)).kerning(0.8).foregroundStyle(Ink.mut).lineLimit(1)
  }
}

/// Unread mark: the one accent dot.
struct Dot: View {
  var on: Bool
  var body: some View {
    Circle().fill(on ? Ink.acc : .clear).frame(width: 6, height: 6)
  }
}

extension View {
  /// Paper background on the Home Screen; none on the Lock Screen (the system draws it there).
  func paper(_ family: WidgetFamily) -> some View {
    containerBackground(for: .widget) { family.isAccessory ? Color.clear : Ink.paper }
  }
}
