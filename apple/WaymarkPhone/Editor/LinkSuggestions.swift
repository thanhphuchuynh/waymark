import UIKit

/// Up to five note titles matching what's typed after `[[` (case ignored), as the Mac completes them.
func linkSuggestions(_ titles: [String], typed: String) -> [String] {
    Array(titles.filter { typed.isEmpty || $0.localizedCaseInsensitiveContains(typed) }.prefix(5))
}

/// A row of note titles above the formatting bar; hidden while there are none.
final class LinkSuggestions: UIScrollView {
    var onPick: (String) -> Void = { _ in }
    private let row = UIStackView()
    private var shown: [String] = []

    init() {
        super.init(frame: .zero)
        isHidden = true
        showsHorizontalScrollIndicator = false
        row.spacing = 8
        row.translatesAutoresizingMaskIntoConstraints = false
        addSubview(row)
        NSLayoutConstraint.activate([
            row.leadingAnchor.constraint(equalTo: contentLayoutGuide.leadingAnchor, constant: 8),
            row.trailingAnchor.constraint(equalTo: contentLayoutGuide.trailingAnchor, constant: -8),
            row.topAnchor.constraint(equalTo: contentLayoutGuide.topAnchor),
            row.bottomAnchor.constraint(equalTo: contentLayoutGuide.bottomAnchor),
            row.heightAnchor.constraint(equalTo: frameLayoutGuide.heightAnchor),
            frameLayoutGuide.heightAnchor.constraint(equalToConstant: 40),
        ])
    }

    required init?(coder: NSCoder) { fatalError() }

    func show(_ titles: [String]) {
        guard titles != shown else { return }
        shown = titles
        row.arrangedSubviews.forEach { $0.removeFromSuperview() }
        for t in titles {
            var config = UIButton.Configuration.gray()
            config.title = t
            config.cornerStyle = .capsule
            row.addArrangedSubview(UIButton(configuration: config, primaryAction: UIAction { [weak self] _ in self?.onPick(t) }))
        }
        isHidden = titles.isEmpty
        contentOffset = .zero
    }
}
