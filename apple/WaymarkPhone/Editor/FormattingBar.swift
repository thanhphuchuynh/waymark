import UIKit
import WaymarkKit

/// What the formatting bar and the editor's ⌘ shortcuts ask the editor to do.
enum EditorAction: Equatable, Sendable {
    case heading(Int), bold, italic, list, checkbox, wikiLink, code, indent, outdent, hideKeyboard
    case link, newNote, find, record
}

/// The keyboard's accessory view: note-title suggestions (after `[[`) above a row of
/// formatting buttons; the suggestions row collapses when there are none.
final class FormattingBar: UIInputView {
    var onAction: (EditorAction) -> Void = { _ in }
    let suggestions = LinkSuggestions()
    private var record: UIButton!
    /// A locked note: Record looks disabled, says why, and its tap says it again.
    var recordLocked = false {
        didSet {
            guard recordLocked != oldValue else { return }
            record.configuration?.baseForegroundColor = recordLocked ? .tertiaryLabel : .label
            record.accessibilityHint = recordLocked ? lockedRecordMessage : nil
            record.accessibilityTraits = recordLocked ? [.button, .notEnabled] : .button
        }
    }

    init() {
        super.init(frame: CGRect(x: 0, y: 0, width: 0, height: 44), inputViewStyle: .keyboard)
        autoresizingMask = .flexibleHeight   // takes `intrinsicContentSize`
        let heading = button("Heading", "textformat.size")
        heading.menu = UIMenu(children: (1...3).map { n in
            UIAction(title: "Heading \(n)") { [weak self] _ in self?.onAction(.heading(n)) }
        })
        heading.showsMenuAsPrimaryAction = true
        record = button("Record", "mic", .record)
        let row = UIStackView(arrangedSubviews: [
            heading,
            button("Bold", "bold", .bold),
            button("Italic", "italic", .italic),
            button("List", "list.bullet", .list),
            button("Checkbox", "checkmark.square", .checkbox),
            button("Link to Note", nil, .wikiLink),
            button("Code", "chevron.left.forwardslash.chevron.right", .code),
            button("Indent", "increase.indent", .indent),
            button("Outdent", "decrease.indent", .outdent),
            record,
            button("Hide Keyboard", "keyboard.chevron.compact.down", .hideKeyboard),
        ])
        row.distribution = .fillEqually
        let stack = UIStackView(arrangedSubviews: [suggestions, row])
        stack.axis = .vertical
        stack.translatesAutoresizingMaskIntoConstraints = false
        addSubview(stack)
        NSLayoutConstraint.activate([
            stack.leadingAnchor.constraint(equalTo: safeAreaLayoutGuide.leadingAnchor, constant: 4),
            stack.trailingAnchor.constraint(equalTo: safeAreaLayoutGuide.trailingAnchor, constant: -4),
            stack.topAnchor.constraint(equalTo: topAnchor),
            row.heightAnchor.constraint(equalToConstant: 44),
        ])
    }

    required init?(coder: NSCoder) { fatalError() }

    override var intrinsicContentSize: CGSize {
        CGSize(width: UIView.noIntrinsicMetric, height: suggestions.isHidden ? 44 : 84)
    }

    func suggest(_ titles: [String]) {
        let was = suggestions.isHidden
        suggestions.show(titles)
        if suggestions.isHidden != was { invalidateIntrinsicContentSize() }
    }

    private func button(_ label: String, _ symbol: String?, _ action: EditorAction? = nil) -> UIButton {
        var config = UIButton.Configuration.plain()
        if let symbol { config.image = UIImage(systemName: symbol) } else { config.title = "[[" }
        config.baseForegroundColor = .label
        config.contentInsets = .zero
        let b = UIButton(configuration: config)
        b.accessibilityLabel = label
        if let action { b.addAction(UIAction { [weak self] _ in self?.onAction(action) }, for: .touchUpInside) }
        return b
    }
}
