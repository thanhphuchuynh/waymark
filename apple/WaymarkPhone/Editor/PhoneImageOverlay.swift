import UIKit
import VisionKit
import WaymarkKit

/// Sits over one image the fragment draws, showing the same pixels: the system's Live Text for
/// selecting (Copy, Look Up, Translate), a tap to open the viewer and a long press for a menu.
final class PhoneImageOverlay: UIImageView, ImageAnalysisInteractionDelegate,
                               UIContextMenuInteractionDelegate, UIGestureRecognizerDelegate {
    let imageHash: String
    private let live = ImageAnalysisInteraction()
    private let claim = UILongPressGestureRecognizer()
    private let open: () -> Void
    private let copyAll: () -> Void

    /// A locked note's image: no Live Text selection, whose menu has Share. Copy All Text stays.
    var locked = false {
        didSet { if locked != oldValue { live.preferredInteractionTypes = locked ? [] : .textSelection } }
    }

    var analysis: ImageAnalysis? {
        get { live.analysis }
        set { if live.analysis !== newValue { live.analysis = newValue } }
    }

    init(imageHash: String, image: UIImage, open: @escaping () -> Void, copyAll: @escaping () -> Void) {
        self.imageHash = imageHash
        self.open = open
        self.copyAll = copyAll
        super.init(image: image)
        isUserInteractionEnabled = true
        live.delegate = self
        live.preferredInteractionTypes = .textSelection
        live.isSupplementaryInterfaceHidden = true
        addInteraction(live)
        addInteraction(UIContextMenuInteraction(delegate: self))
        let tap = UITapGestureRecognizer(target: self, action: #selector(tapped))
        tap.delegate = self
        addGestureRecognizer(tap)
        // Recognises as the finger lands, only so the text view's gestures fail (see the delegate).
        claim.minimumPressDuration = 0
        claim.cancelsTouchesInView = false
        claim.delegate = self
        addGestureRecognizer(claim)
        // A held finger is no tap: it was selecting text or opening the menu.
        let hold = UILongPressGestureRecognizer()
        hold.cancelsTouchesInView = false
        hold.delegate = self
        addGestureRecognizer(hold)
        tap.require(toFail: hold)
        isAccessibilityElement = true
        accessibilityIdentifier = "noteImage"
        accessibilityLabel = "Image"
        accessibilityTraits = [.image, .button]
        accessibilityCustomActions = [UIAccessibilityCustomAction(name: "Copy All Text") { [weak self] _ in self?.copyAll(); return true }]
    }

    required init?(coder: NSCoder) { fatalError() }

    /// The text view's taps and presses would move its caret and raise the keyboard: a touch on
    /// the picture is ours. Scrolling stays the text view's.
    override func gestureRecognizerShouldBegin(_ g: UIGestureRecognizer) -> Bool {
        g.view?.isDescendant(of: self) == true || g === (superview as? UIScrollView)?.panGestureRecognizer
    }

    /// The text view's taps and presses would move its caret and raise the keyboard: a touch on
    /// the picture is ours, so theirs wait for `claim` to fail, which it never does. Scrolling
    /// stays the text view's.
    func gestureRecognizer(_ g: UIGestureRecognizer, shouldBeRequiredToFailBy other: UIGestureRecognizer) -> Bool {
        g === claim && other.view?.isDescendant(of: self) != true && other !== (superview as? UIScrollView)?.panGestureRecognizer
    }

    /// Our tap and `claim` run alongside Live Text's recognizers, which would otherwise cancel them.
    func gestureRecognizer(_ g: UIGestureRecognizer, shouldRecognizeSimultaneouslyWith other: UIGestureRecognizer) -> Bool { true }

    /// Live Text's view takes focus inside the text view. Skipping the text view here keeps its
    /// formatting bar, ⌘ shortcuts and Paste from editing the note at a caret the user can't see.
    override var next: UIResponder? { superview?.next }

    /// Nothing may type at a caret the user can't see while they're in the picture.
    private func leaveText() { (superview as? UITextView)?.resignFirstResponder() }

    @objc private func tapped() {
        if live.hasActiveTextSelection { live.resetTextSelection(); return }
        leaveText()
        open()
    }

    override func accessibilityActivate() -> Bool { leaveText(); open(); return true }

    func textSelectionDidChange(_ interaction: ImageAnalysisInteraction) {
        if interaction.hasActiveTextSelection { leaveText() }
    }

    /// A long press on text selects it (Live Text); elsewhere it's our menu.
    func contextMenuInteraction(_ interaction: UIContextMenuInteraction,
                                configurationForMenuAtLocation location: CGPoint) -> UIContextMenuConfiguration? {
        guard !live.hasInteractiveItem(at: location) else { return nil }
        leaveText()
        return UIContextMenuConfiguration(actionProvider: { [weak self] _ in
            UIMenu(children: [
                UIAction(title: "Copy All Text", image: UIImage(systemName: "doc.on.doc")) { _ in self?.copyAll() },
                UIAction(title: "Open Image", image: UIImage(systemName: "arrow.up.left.and.arrow.down.right")) { _ in self?.open() },
            ])
        })
    }
}
