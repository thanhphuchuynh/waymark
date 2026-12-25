import SwiftUI
import UIKit
import WaymarkKit

/// The full-screen image viewer: the picture (pinch to zoom) and the text found in it.
struct ImageViewer: View {
    let browser: Browser
    @State private var model: ImageViewerModel
    @State private var loaded = false
    @Environment(\.dismiss) private var dismiss

    init(browser: Browser, noteId: String, hash: String) {
        self.browser = browser
        _model = State(initialValue: ImageViewerModel(library: browser.library, noteId: noteId, hash: hash))
    }

    private var locked: Bool { !browser.openNotePreviewAllowed }

    var body: some View {
        NavigationStack {
            VStack(spacing: 0) {
                if let image = model.image {
                    ZoomableImage(image: image).containerRelativeFrame(.vertical) { h, _ in h * 0.55 }
                } else {
                    Spacer()
                }
                List {
                    Section {
                        if let lines = model.lines, !lines.isEmpty {
                            ForEach(Array(lines.enumerated()), id: \.offset) { _, line in
                                // A locked note's: no selection, whose menu has Share. Copy Text stays.
                                if locked { Text(line.text) } else { Text(line.text).textSelection(.enabled) }
                            }
                        } else {
                            Text(loaded ? "No text found" : "Reading text…").foregroundStyle(.secondary)
                        }
                    } header: {
                        Text("Text in this image").textCase(nil)
                    }
                }
                Button { copyToPasteboard(model.copyText, locked: locked) } label: {
                    Text("Copy Text").frame(maxWidth: .infinity, minHeight: 44)
                }
                .buttonStyle(.borderedProminent)
                .disabled(model.copyText.isEmpty)
                .padding()
            }
            .navigationTitle(imageAlt(model.hash, in: browser.openNote?.body ?? "") ?? "Image")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button { dismiss() } label: {
                        Image(systemName: "xmark").frame(minWidth: 44, minHeight: 44).contentShape(.rect)
                    }
                    .accessibilityLabel("Close")
                }
            }
        }
        .task {
            await model.load()
            loaded = true
        }
    }
}

/// Pinch and pan are UIScrollView's.
private struct ZoomableImage: UIViewRepresentable {
    let image: CGImage

    func makeCoordinator() -> Coordinator { Coordinator(image) }

    func makeUIView(context: Context) -> UIScrollView {
        let scroll = UIScrollView()
        scroll.delegate = context.coordinator
        scroll.maximumZoomScale = 8
        let view = context.coordinator.view
        view.contentMode = .scaleAspectFit
        view.isAccessibilityElement = true
        view.accessibilityLabel = "Image"
        view.translatesAutoresizingMaskIntoConstraints = false
        scroll.addSubview(view)
        NSLayoutConstraint.activate([
            view.leadingAnchor.constraint(equalTo: scroll.contentLayoutGuide.leadingAnchor),
            view.trailingAnchor.constraint(equalTo: scroll.contentLayoutGuide.trailingAnchor),
            view.topAnchor.constraint(equalTo: scroll.contentLayoutGuide.topAnchor),
            view.bottomAnchor.constraint(equalTo: scroll.contentLayoutGuide.bottomAnchor),
            view.widthAnchor.constraint(equalTo: scroll.frameLayoutGuide.widthAnchor),
            view.heightAnchor.constraint(equalTo: scroll.frameLayoutGuide.heightAnchor),
        ])
        return scroll
    }

    func updateUIView(_ scroll: UIScrollView, context: Context) {}

    @MainActor
    final class Coordinator: NSObject, UIScrollViewDelegate {
        let view: UIImageView
        init(_ image: CGImage) { view = UIImageView(image: UIImage(cgImage: image)) }
        func viewForZooming(in scrollView: UIScrollView) -> UIView? { view }
    }
}
