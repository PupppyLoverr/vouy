import CoreText
import Foundation
import Security

final class Bridge: Host, @unchecked Sendable {
    private let lock = NSLock()
    private var fonts: [String: CTFont] = [:]
    private var waking = false
    private let service = "uy.vo.mobile"
    var onWake: (@MainActor () -> Void)?

    func wake() {
        lock.lock()
        let first = !waking
        waking = true
        lock.unlock()
        guard first else { return }
        DispatchQueue.main.async { [self] in
            lock.lock()
            waking = false
            lock.unlock()
            MainActor.assumeIsolated { onWake?() }
        }
    }

    func measure(text: String, mono: Bool, size: Float) -> Float {
        let font = font(mono: mono, size: CGFloat(size))
        let string = NSAttributedString(string: text, attributes: [.init(kCTFontAttributeName as String): font])
        let line = CTLineCreateWithAttributedString(string)
        return Float(CTLineGetTypographicBounds(line, nil, nil, nil))
    }

    private func font(mono: Bool, size: CGFloat) -> CTFont {
        let name = mono ? "GeistMono-Regular" : "Geist-Regular"
        let key = "\(name)/\(size)"
        lock.lock()
        defer { lock.unlock() }
        if let font = fonts[key] { return font }
        let font = CTFontCreateWithName(name as CFString, size, nil)
        fonts[key] = font
        return font
    }

    func keyGet(name: String) -> String? {
        var query = base(name)
        query[kSecReturnData as String] = true
        query[kSecMatchLimit as String] = kSecMatchLimitOne
        var out: CFTypeRef?
        guard SecItemCopyMatching(query as CFDictionary, &out) == errSecSuccess, let data = out as? Data else { return nil }
        return String(data: data, encoding: .utf8)
    }

    func keySet(name: String, value: String) -> Bool {
        let data = Data(value.utf8)
        let change = [kSecValueData as String: data, kSecAttrAccessible as String: kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly] as [String: Any]
        let status = SecItemUpdate(base(name) as CFDictionary, change as CFDictionary)
        if status == errSecSuccess { return true }
        guard status == errSecItemNotFound else { return false }
        let add = base(name).merging(change) { $1 }
        return SecItemAdd(add as CFDictionary, nil) == errSecSuccess
    }

    func keyRemove(name: String) {
        SecItemDelete(base(name) as CFDictionary)
    }

    private func base(_ name: String) -> [String: Any] {
        [kSecClass as String: kSecClassGenericPassword, kSecAttrService as String: service, kSecAttrAccount as String: name]
    }

    static func register(_ files: [Data]) {
        for data in files {
            guard let descriptors = CTFontManagerCreateFontDescriptorsFromData(data as CFData) as? [CTFontDescriptor] else { continue }
            for descriptor in descriptors {
                let name = CTFontDescriptorCopyAttribute(descriptor, kCTFontNameAttribute) as? String ?? ""
                if CTFontCopyPostScriptName(CTFontCreateWithName(name as CFString, 12, nil)) as String == name { continue }
                CTFontManagerRegisterFontDescriptors([descriptor] as CFArray, .process, true, nil)
            }
        }
    }
}
