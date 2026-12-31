import SwiftUI

enum Ink {
    static let card = Color(red: 0x15 / 255, green: 0x15 / 255, blue: 0x16 / 255)
    static let muted = Color(red: 0xa3 / 255, green: 0xa3 / 255, blue: 0xa8 / 255)
    static let line = Color.white.opacity(0.09)
    static let wait = Color(red: 1, green: 0xc7 / 255, blue: 0x66 / 255)
    static let info = Color(red: 0x7a / 255, green: 0xa2 / 255, blue: 1)
    static let good = Color(red: 0x7f / 255, green: 0xe0 / 255, blue: 0xa0 / 255)
    static let bad = Color(red: 1, green: 0x8d / 255, blue: 0x86 / 255)
    static let pupil = Color(red: 0x1a / 255, green: 0x14 / 255, blue: 0x05 / 255)

    static func mood(_ mood: String) -> Color {
        switch mood {
        case "need": wait
        case "done": good
        case "fail": bad
        case "idle": muted
        default: info
        }
    }

    static func font(_ size: CGFloat, _ weight: Font.Weight = .regular, mono: Bool = false) -> Font {
        let name = switch (mono, weight) {
        case (true, .medium), (true, .semibold), (true, .bold): "GeistMono-Medium"
        case (true, _): "GeistMono-Regular"
        case (false, .medium): "Geist-Medium"
        case (false, .semibold): "Geist-SemiBold"
        case (false, .bold): "Geist-Bold"
        default: "Geist-Regular"
        }
        return .custom(name, fixedSize: size)
    }

    static func hex(_ text: String) -> Color? {
        let clean = text.trimmingCharacters(in: CharacterSet(charactersIn: "#"))
        guard clean.count == 6, let value = UInt32(clean, radix: 16) else { return nil }
        return Color(red: Double(value >> 16 & 0xff) / 255, green: Double(value >> 8 & 0xff) / 255, blue: Double(value & 0xff) / 255)
    }
}

struct Eyes: View {
    var mood: String
    var color: Color?

    var body: some View {
        Canvas { context, size in
            let s = min(size.width / 80, size.height / 32)
            context.translateBy(x: (size.width - 80 * s) / 2, y: (size.height - 32 * s) / 2)
            context.scaleBy(x: s, y: s)
            let ink = color ?? Ink.mood(mood)
            let round = StrokeStyle(lineWidth: 5.5, lineCap: .round)
            switch mood {
            case "need":
                var face = Path()
                face.addEllipse(in: CGRect(x: 5.5, y: 0.5, width: 27, height: 27))
                face.addEllipse(in: CGRect(x: 47.5, y: 0.5, width: 27, height: 27))
                face.addEllipse(in: CGRect(x: 36, y: 22.5, width: 8, height: 7))
                context.fill(face, with: .color(ink))
                var pupils = Path()
                pupils.addEllipse(in: CGRect(x: 17.5, y: 7.5, width: 9, height: 9))
                pupils.addEllipse(in: CGRect(x: 53.5, y: 7.5, width: 9, height: 9))
                context.fill(pupils, with: .color(color == nil ? Ink.pupil : Ink.card))
            case "done":
                var lids = Path()
                lids.move(to: CGPoint(x: 6, y: 15))
                lids.addQuadCurve(to: CGPoint(x: 30, y: 15), control: CGPoint(x: 18, y: 1))
                lids.move(to: CGPoint(x: 50, y: 15))
                lids.addQuadCurve(to: CGPoint(x: 74, y: 15), control: CGPoint(x: 62, y: 1))
                context.stroke(lids, with: .color(ink), style: round)
                var mouth = Path()
                mouth.move(to: CGPoint(x: 31, y: 19))
                mouth.addQuadCurve(to: CGPoint(x: 49, y: 19), control: CGPoint(x: 40, y: 27))
                mouth.addCurve(to: CGPoint(x: 31, y: 19), control1: CGPoint(x: 49, y: 32), control2: CGPoint(x: 31, y: 32))
                context.fill(mouth, with: .color(ink))
            case "fail":
                var eyes = Path()
                eyes.move(to: CGPoint(x: 3, y: 13))
                eyes.addQuadCurve(to: CGPoint(x: 6, y: 9), control: CGPoint(x: 3, y: 10))
                eyes.addLine(to: CGPoint(x: 31, y: 3))
                eyes.addCurve(to: CGPoint(x: 3, y: 13), control1: CGPoint(x: 38, y: 20), control2: CGPoint(x: 8, y: 28))
                eyes.move(to: CGPoint(x: 77, y: 13))
                eyes.addQuadCurve(to: CGPoint(x: 74, y: 9), control: CGPoint(x: 77, y: 10))
                eyes.addLine(to: CGPoint(x: 49, y: 3))
                eyes.addCurve(to: CGPoint(x: 77, y: 13), control1: CGPoint(x: 42, y: 20), control2: CGPoint(x: 72, y: 28))
                context.fill(eyes, with: .color(ink))
                var mouth = Path()
                mouth.move(to: CGPoint(x: 33, y: 27))
                mouth.addQuadCurve(to: CGPoint(x: 47, y: 27), control: CGPoint(x: 40, y: 20))
                context.stroke(mouth, with: .color(ink), style: round)
            case "idle":
                var lids = Path()
                lids.move(to: CGPoint(x: 6, y: 11))
                lids.addQuadCurve(to: CGPoint(x: 30, y: 11), control: CGPoint(x: 18, y: 19))
                lids.move(to: CGPoint(x: 50, y: 11))
                lids.addQuadCurve(to: CGPoint(x: 74, y: 11), control: CGPoint(x: 62, y: 19))
                context.stroke(lids, with: .color(ink), style: round)
            default:
                context.fill(Self.work, with: .color(ink))
            }
        }
        .accessibilityLabel(Self.label(mood))
    }

    static func label(_ mood: String) -> String {
        switch mood {
        case "need": "Needs you"
        case "done": "Done"
        case "fail": "Failed"
        case "idle": "Resting"
        default: "Working"
        }
    }

    static let work: Path = {
        var p = Path()
        p.move(to: CGPoint(x: 2, y: 7))
        p.addQuadCurve(to: CGPoint(x: 7, y: 5), control: CGPoint(x: 1, y: 3))
        p.addLine(to: CGPoint(x: 33, y: 11))
        p.addCurve(to: CGPoint(x: 2, y: 7), control1: CGPoint(x: 36, y: 24), control2: CGPoint(x: 4, y: 23))
        p.move(to: CGPoint(x: 78, y: 7))
        p.addQuadCurve(to: CGPoint(x: 73, y: 5), control: CGPoint(x: 79, y: 3))
        p.addLine(to: CGPoint(x: 47, y: 11))
        p.addCurve(to: CGPoint(x: 78, y: 7), control1: CGPoint(x: 44, y: 24), control2: CGPoint(x: 76, y: 23))
        p.move(to: CGPoint(x: 31, y: 20))
        p.addQuadCurve(to: CGPoint(x: 49, y: 20), control: CGPoint(x: 40, y: 28))
        p.addCurve(to: CGPoint(x: 31, y: 20), control1: CGPoint(x: 49, y: 32), control2: CGPoint(x: 31, y: 32))
        return p
    }()
}

struct Mic: Shape {
    func path(in rect: CGRect) -> Path {
        let s = min(rect.width, rect.height) / 24
        var p = Path()
        p.addRoundedRect(in: CGRect(x: 7, y: 2, width: 9, height: 14), cornerSize: CGSize(width: 4.5, height: 4.5))
        p.move(to: CGPoint(x: 4, y: 13))
        p.addCurve(to: CGPoint(x: 11.5, y: 19), control1: CGPoint(x: 4, y: 16.6), control2: CGPoint(x: 7.5, y: 19))
        p.addCurve(to: CGPoint(x: 19, y: 13), control1: CGPoint(x: 15.5, y: 19), control2: CGPoint(x: 19, y: 16.6))
        p.move(to: CGPoint(x: 11.5, y: 19))
        p.addLine(to: CGPoint(x: 11.5, y: 22))
        return p.applying(CGAffineTransform(scaleX: s, y: s).translatedBy(x: rect.minX / s, y: rect.minY / s))
    }
}
