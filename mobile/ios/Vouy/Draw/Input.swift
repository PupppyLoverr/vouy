import UIKit

final class InputItem: ItemView, UITextFieldDelegate, UITextViewDelegate {
    var field: UITextField?
    var area: UITextView?
    let hint = UILabel()
    var said: [String] = []
    var typing = false
    var ret: Return = .line
    var lineHeight: CGFloat = 24
    var mentions = false
    static let mention = try? NSRegularExpression(pattern: "(?<!\\S)@[\\p{L}\\p{N}._/-]*")
    var attrs: [NSAttributedString.Key: Any] = [:]
    var asked = false
    var aim: Bool?
    var aiming = false

    override var sort: Sort { .input }
    override var catches: Bool { true }
    override var wantsTaps: Bool { true }

    var editor: UIView? { field ?? area }
    var current: String { field?.text ?? area?.text ?? "" }

    override func pressed() {
        editor?.becomeFirstResponder()
    }

    override func didMoveToWindow() {
        super.didMoveToWindow()
        if window != nil, let aim { steer(aim) }
    }

    func steer(_ on: Bool) {
        aim = on
        guard !aiming else { return }
        aiming = true
        DispatchQueue.main.async { [weak self] in
            guard let self else { return }
            self.aiming = false
            self.reach()
        }
    }

    func reach() {
        guard let on = aim, window != nil, item != nil, let editor else { return }
        aim = nil
        if on {
            if surface?.stage?.elsewhere != true, !editor.isFirstResponder { editor.becomeFirstResponder() }
        } else if editor.isFirstResponder {
            editor.resignFirstResponder()
        }
    }

    override func show(_ kind: Kind, was: Kind?) {
        guard case .input(let text, let hintText, let ink, let hintColor, let tint, let line, let multi, let secure, let center, let keys, let r, let focus, let dark) = kind else { return }
        ret = r
        lineHeight = cg(line)
        let font = Fonts.font(ink)
        let size = cg(ink.size)
        let para = NSMutableParagraphStyle()
        para.alignment = center ? .center : .natural
        para.minimumLineHeight = lineHeight
        para.maximumLineHeight = lineHeight
        let shift = (lineHeight - size * 1.3) / 2
        attrs = [.font: font, .foregroundColor: uiColor(ink.color), .kern: NSNumber(value: ink.track), .paragraphStyle: para]
        if multi { attrs[.baselineOffset] = NSNumber(value: Double(shift)) }

        if multi {
            if field != nil {
                field?.removeFromSuperview()
                field = nil
            }
            let a = area ?? makeArea()
            a.frame = bounds
            if a.markedTextRange == nil { a.typingAttributes = attrs }
            a.tintColor = uiColor(tint)
            a.keyboardAppearance = dark ? .dark : .light
            configure(a, keys: keys, ret: r)
            if text != a.text && text != said.last && a.markedTextRange == nil {
                a.attributedText = NSAttributedString(string: text, attributes: attrs)
                said.removeAll()
            } else if a.markedTextRange == nil && (was == nil || !sameInk(was, ink)) {
                let keep = a.selectedRange
                a.attributedText = NSAttributedString(string: a.text, attributes: attrs)
                a.selectedRange = keep
            }
            mentions = !Fonts.mono(ink.face)
            light(a)
            var hintAttrs = attrs
            hintAttrs[.foregroundColor] = uiColor(hintColor)
            hint.attributedText = NSAttributedString(string: hintText, attributes: hintAttrs)
            hint.numberOfLines = 0
            let fits = hint.sizeThatFits(CGSize(width: bounds.width, height: .greatestFiniteMagnitude))
            hint.frame = CGRect(x: 0, y: 0, width: bounds.width, height: min(fits.height, max(bounds.height, lineHeight)))
            hint.isHidden = !a.text.isEmpty
        } else {
            if area != nil {
                area?.removeFromSuperview()
                area = nil
            }
            let f = field ?? makeField()
            f.frame = CGRect(x: 0, y: max((min(bounds.height, lineHeight) - lineHeight) / 2, 0), width: bounds.width, height: max(lineHeight, min(bounds.height, lineHeight)))
            var plain = attrs
            plain[.paragraphStyle] = nil
            if f.markedTextRange == nil {
                if was == nil || !sameInk(was, ink) { f.defaultTextAttributes = plain }
                f.textAlignment = center ? .center : .natural
            }
            f.tintColor = uiColor(tint)
            f.keyboardAppearance = dark ? .dark : .light
            if f.isSecureTextEntry != secure { f.isSecureTextEntry = secure }
            var hintAttrs = plain
            hintAttrs[.foregroundColor] = uiColor(hintColor)
            if f.markedTextRange == nil { f.attributedPlaceholder = NSAttributedString(string: hintText, attributes: hintAttrs) }
            configure(f, keys: keys, ret: r)
            if text != (f.text ?? "") && text != said.last && f.markedTextRange == nil {
                f.text = text
                said.removeAll()
            }
        }
        let named = item?.label ?? ""
        editor?.accessibilityLabel = named.isEmpty ? (hintText.isEmpty ? nil : hintText) : named
        if focus && !asked {
            if !typing { steer(true) }
            typing = true
        } else if !focus && asked {
            typing = false
            steer(false)
        }
        asked = focus
    }

    func sameInk(_ was: Kind?, _ ink: Ink) -> Bool {
        if case .input(_, _, let old, _, _, _, _, _, _, _, _, _, _) = was { return old == ink }
        return false
    }

    func configure(_ t: UIView, keys: Keys, ret: Return) {
        var kb: UIKeyboardType = .default
        var correct: UITextAutocorrectionType = .default
        var caps: UITextAutocapitalizationType = .sentences
        var content: UITextContentType?
        switch keys {
        case .text: break
        case .plain:
            correct = .no
            caps = .none
        case .url:
            kb = .URL
            correct = .no
            caps = .none
            content = .URL
        case .email:
            kb = .emailAddress
            correct = .no
            caps = .none
            content = .emailAddress
        case .number:
            kb = .decimalPad
            correct = .no
        case .search:
            kb = .default
            caps = .none
        }
        var key: UIReturnKeyType = .default
        switch ret {
        case .line: key = .default
        case .send: key = .send
        case .done: key = .done
        case .next: key = .next
        case .search: key = .search
        }
        if let f = t as? UITextField {
            if f.keyboardType != kb { f.keyboardType = kb }
            f.autocorrectionType = correct
            f.autocapitalizationType = caps
            f.spellCheckingType = correct == .no ? .no : .default
            f.smartQuotesType = keys == .plain || keys == .url ? .no : .default
            f.textContentType = content
            f.returnKeyType = key
        } else if let a = t as? UITextView {
            if a.keyboardType != kb { a.keyboardType = kb }
            a.autocorrectionType = correct
            a.autocapitalizationType = caps
            a.spellCheckingType = correct == .no ? .no : .default
            a.smartQuotesType = keys == .plain || keys == .url ? .no : .default
            a.textContentType = content
            a.returnKeyType = key
        }
    }

    func makeField() -> UITextField {
        let f = UITextField()
        f.delegate = self
        f.borderStyle = .none
        f.backgroundColor = .clear
        f.addTarget(self, action: #selector(changed), for: .editingChanged)
        slot(3, f)
        f.autoresizingMask = []
        field = f
        return f
    }

    func makeArea() -> UITextView {
        let a = UITextView()
        a.delegate = self
        a.backgroundColor = .clear
        a.textContainerInset = .zero
        a.textContainer.lineFragmentPadding = 0
        a.isScrollEnabled = true
        a.showsVerticalScrollIndicator = false
        a.contentInsetAdjustmentBehavior = .never
        a.scrollsToTop = false
        hint.isUserInteractionEnabled = false
        a.addSubview(hint)
        slot(3, a)
        area = a
        return a
    }

    func light(_ a: UITextView) {
        guard mentions, a.markedTextRange == nil, let ink = attrs[.foregroundColor], let tint = a.tintColor else { return }
        let all = NSRange(location: 0, length: a.textStorage.length)
        let found = InputItem.mention?.matches(in: a.text, range: all).map(\.range) ?? []
        a.textStorage.beginEditing()
        a.textStorage.addAttribute(.foregroundColor, value: ink, range: all)
        for r in found { a.textStorage.addAttribute(.foregroundColor, value: tint, range: r) }
        a.textStorage.endEditing()
        a.typingAttributes = attrs
    }

    @objc func changed() {
        guard let n = item else { return }
        let t = current
        said.append(t)
        if said.count > 8 { said.removeFirst(said.count - 8) }
        hint.isHidden = !t.isEmpty
        surface?.did(n.id, .text(text: t))
    }

    func textViewDidChange(_ textView: UITextView) {
        light(textView)
        changed()
    }

    func textFieldShouldReturn(_ textField: UITextField) -> Bool {
        let key = ret
        if let n = item { surface?.did(n.id, .submit) }
        guard textField.isFirstResponder, key == .done || key == .next else { return false }
        if key == .next, let next = below() {
            next.becomeFirstResponder()
        } else {
            textField.resignFirstResponder()
        }
        return false
    }

    func below() -> UIView? {
        guard let surface else { return nil }
        let mine = convert(bounds, to: surface.view).minY + 1
        return surface.items.values
            .compactMap { $0 as? InputItem }
            .map { ($0.editor, $0.convert($0.bounds, to: surface.view).minY) }
            .filter { $0.1 > mine }
            .min { $0.1 < $1.1 }?.0
    }

    func textView(_ textView: UITextView, shouldChangeTextIn range: NSRange, replacementText text: String) -> Bool {
        if text == "\n" && ret != .line {
            if let n = item { surface?.did(n.id, .submit) }
            return false
        }
        return true
    }

    func began() {
        typing = true
        turned(true)
    }

    func ended() {
        typing = false
        turned(false)
    }

    func turned(_ on: Bool) {
        guard let id = item?.id, let surface else { return }
        DispatchQueue.main.async { [weak surface] in surface?.did(id, .focus(on: on)) }
    }

    func textFieldDidBeginEditing(_ textField: UITextField) {
        began()
    }

    func textFieldDidEndEditing(_ textField: UITextField) {
        ended()
    }

    func textViewDidBeginEditing(_ textView: UITextView) {
        began()
    }

    func textViewDidEndEditing(_ textView: UITextView) {
        ended()
    }

    override func speak(_ n: Item) {
        super.speak(n)
        wordless = false
        isAccessibilityElement = false
    }

    override func layoutSubviews() {
        super.layoutSubviews()
        area?.frame = bounds
    }

    override func recycle() {
        if editor?.isFirstResponder == true { editor?.resignFirstResponder() }
        super.recycle()
        said.removeAll()
        typing = false
        asked = false
        aim = nil
        field?.text = ""
        area?.text = ""
    }
}
