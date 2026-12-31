import CryptoKit
import Foundation
import Security

enum Seal {
    static let name = "push-key"
    static let fields = ["v", "epk", "n", "box"]
    private static let service = "uy.vo.mobile.shared"
    private static let group = "group.uy.vo.mobile"

    static func share(_ key: Data) {
        let base = [kSecClass: kSecClassGenericPassword, kSecAttrService: service, kSecAttrAccount: name, kSecAttrAccessGroup: group] as [CFString: Any]
        let value = [kSecValueData: key, kSecAttrAccessible: kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly] as [CFString: Any]
        if SecItemUpdate(base as CFDictionary, value as CFDictionary) == errSecItemNotFound {
            SecItemAdd(base.merging(value) { $1 } as CFDictionary, nil)
        }
    }

    private static func key() -> Data? {
        let ask = [kSecClass: kSecClassGenericPassword, kSecAttrService: service, kSecAttrAccount: name, kSecAttrAccessGroup: group, kSecReturnData: true, kSecMatchLimit: kSecMatchLimitOne] as [CFString: Any]
        var out: CFTypeRef?
        guard SecItemCopyMatching(ask as CFDictionary, &out) == errSecSuccess, let data = out as? Data else { return nil }
        return Data(base64Encoded: data)
    }

    static func open(epk: String, nonce: String, box: String) -> [String: Any]? {
        guard let key = key() else { return nil }
        return open(epk: epk, nonce: nonce, box: box, with: key)
    }

    static func open(epk: String, nonce: String, box: String, with key: Data) -> [String: Any]? {
        guard let epk = Data(base64Encoded: epk), let nonce = Data(base64Encoded: nonce), let box = Data(base64Encoded: box), box.count > 16,
              let mine = try? Curve25519.KeyAgreement.PrivateKey(rawRepresentation: key),
              let theirs = try? Curve25519.KeyAgreement.PublicKey(rawRepresentation: epk),
              let shared = try? mine.sharedSecretFromKeyAgreement(with: theirs) else { return nil }
        let salt = epk + mine.publicKey.rawRepresentation
        let secret = shared.hkdfDerivedSymmetricKey(using: SHA256.self, salt: salt, sharedInfo: Data("vouy push v1".utf8), outputByteCount: 32)
        guard let at = try? AES.GCM.Nonce(data: nonce),
              let sealed = try? AES.GCM.SealedBox(nonce: at, ciphertext: box.dropLast(16), tag: box.suffix(16)),
              let plain = try? AES.GCM.open(sealed, using: secret) else { return nil }
        return (try? JSONSerialization.jsonObject(with: plain)) as? [String: Any]
    }

    static func open(_ info: [AnyHashable: Any]) -> [String: Any]? {
        guard let epk = info["epk"] as? String, let nonce = info["n"] as? String, let box = info["box"] as? String else { return nil }
        return open(epk: epk, nonce: nonce, box: box)
    }
}
