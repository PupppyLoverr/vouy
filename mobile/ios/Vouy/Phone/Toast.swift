import UIKit

extension Phone {
    func toast(_ text: String, bad: Bool) {
        toastView?.removeFromSuperview()
        let glass = UIVisualEffectView(effect: UIGlassEffect(style: .regular))
        glass.layer.cornerCurve = .continuous
        glass.clipsToBounds = true
        let label = UILabel()
        label.text = text
        label.numberOfLines = 2
        label.textAlignment = .center
        label.font = UIFont(name: "Geist-Medium", size: 15) ?? .systemFont(ofSize: 15, weight: .medium)
        label.textColor = bad ? UIColor(red: 1, green: 0x8d / 255, blue: 0x86 / 255, alpha: 1) : .label
        glass.contentView.addSubview(label)
        let room = window.bounds.width - 48
        let fit = label.sizeThatFits(CGSize(width: room - 36, height: 60))
        let size = CGSize(width: min(room, ceil(fit.width) + 36), height: max(44, ceil(fit.height) + 22))
        glass.frame = CGRect(x: (window.bounds.width - size.width) / 2, y: window.safeAreaInsets.top + 8, width: size.width, height: size.height)
        glass.layer.cornerRadius = min(22, size.height / 2)
        label.frame = glass.bounds.insetBy(dx: 18, dy: 11)
        glass.isAccessibilityElement = true
        glass.accessibilityLabel = text
        glass.alpha = 0
        glass.transform = CGAffineTransform(translationX: 0, y: -12)
        window.addSubview(glass)
        toastView = glass
        UIAccessibility.post(notification: .announcement, argument: text)
        UIView.animate(withDuration: 0.28, delay: 0, usingSpringWithDamping: 0.9, initialSpringVelocity: 0) {
            glass.alpha = 1
            glass.transform = .identity
        }
        UIView.animate(withDuration: 0.25, delay: bad ? 3.2 : 2.2, options: [.allowUserInteraction]) {
            glass.alpha = 0
            glass.transform = CGAffineTransform(translationX: 0, y: -8)
        } completion: { _ in
            glass.removeFromSuperview()
        }
    }
}
