import AppKit
import SwiftUI
import WaymarkKit

/// The right panel in image mode: the picture (zoomable) and the text found in it.
struct ImageViewerPanel: View {
    let browser: Browser
    let editor: EditorController
    @State private var model: ImageViewerModel
    @State private var zoom = 1.0
    @State private var pinch = 1.0
    @State private var hovered: Int?

    init(browser: Browser, editor: EditorController, noteId: String, hash: String) {
        self.browser = browser
        self.editor = editor
        _model = State(initialValue: ImageViewerModel(library: browser.library, noteId: noteId, hash: hash))
    }

    var body: some View {
        let image = model.image
        VStack(alignment: .leading, spacing: 10) {
            HStack(alignment: .top) {
                VStack(alignment: .leading, spacing: 2) {
                    Text(imageAlt(model.hash, in: browser.openNote?.body ?? "") ?? "Image").font(.headline).lineLimit(2)
                    Text(details(image)).font(.caption).foregroundStyle(.secondary)
                }
                Spacer()
                Button("Close", systemImage: "xmark") { browser.panel = nil }
                    .labelStyle(.iconOnly).buttonStyle(.borderless)
            }
            if let image { picture(image) }
            Text("Text in this image").font(.caption.weight(.semibold)).foregroundStyle(.secondary)
            ScrollView {
                VStack(alignment: .leading, spacing: 4) {
                    ForEach(Array((model.lines ?? []).enumerated()), id: \.offset) { i, line in
                        Text(line.text)
                            .textSelection(.enabled)
                            .padding(.horizontal, 6).padding(.vertical, 2)
                            .frame(maxWidth: .infinity, alignment: .leading)
                            .background(hovered == i ? Color.accentColor.opacity(0.18) : .clear, in: .rect(cornerRadius: 4))
                            .onHover { if $0 { hovered = i } else if hovered == i { hovered = nil } }
                    }
                }
            }
            Divider()
            HStack(spacing: 14) {
                Button("Copy Text") {
                    NSPasteboard.general.clearContents()
                    NSPasteboard.general.setString(model.copyText, forType: .string)
                }
                .disabled(model.copyText.isEmpty)
                Button("Insert into Note") {
                    guard let tv = editor.textView, tv.isEditable, !tv.hasMarkedText(),
                          let c = textInsertion(model.copyText, afterImage: model.hash, in: tv.string) else { NSSound.beep(); return }
                    applyCommand(c, in: tv)
                }
                .disabled(model.copyText.isEmpty)
                if browser.openNotePreviewAllowed {   // a plain copy on disk: not for a locked note
                    Button("Open in Preview") { openInPreview() }
                        .disabled(model.data == nil)
                }
            }
            .buttonStyle(.link).font(.callout)
        }
        .padding(14)
        .task(id: browser.openNote?.version) { await model.load() }
    }

    private func details(_ image: CGImage?) -> String {
        var parts: [String] = []
        if let image { parts.append("\(image.width) × \(image.height)") }
        if let lines = model.lines { parts.append(lines.isEmpty ? "No text found" : "Text found") }
        else if image != nil { parts.append("Reading text…") }
        return parts.joined(separator: " · ")
    }

    /// Fits the panel at 100%; the hovered line is outlined on it.
    private func picture(_ image: CGImage) -> some View {
        GeometryReader { geo in
            let k = min(geo.size.width / CGFloat(max(1, image.width)), geo.size.height / CGFloat(max(1, image.height))) * zoom * pinch
            let size = CGSize(width: CGFloat(image.width) * k, height: CGFloat(image.height) * k)
            ScrollView([.horizontal, .vertical]) {
                Image(decorative: image, scale: 1).resizable()
                    .frame(width: size.width, height: size.height)
                    .overlay(alignment: .topLeading) {
                        if let i = hovered, let lines = model.lines, lines.indices.contains(i) {
                            let l = lines[i]
                            Rectangle().stroke(Color.accentColor, lineWidth: 2)
                                .frame(width: CGFloat(l.w) * size.width, height: CGFloat(l.h) * size.height)
                                .offset(x: CGFloat(l.x) * size.width, y: CGFloat(l.y) * size.height)
                        }
                    }
                    .frame(minWidth: geo.size.width, minHeight: geo.size.height)
                    .accessibilityLabel("Image")
            }
            .gesture(MagnifyGesture()
                .onChanged { pinch = $0.magnification }
                .onEnded { zoom = clamped(zoom * $0.magnification); pinch = 1 })
        }
        .frame(height: 220)
        .background(.quaternary, in: .rect(cornerRadius: 8))
        .clipShape(.rect(cornerRadius: 8))
        .overlay(alignment: .bottomTrailing) {
            HStack(spacing: 6) {
                Button("Zoom Out", systemImage: "minus") { zoom = clamped(zoom / 1.5) }
                Text("\(Int((zoom * 100).rounded()))%").monospacedDigit()
                Button("Zoom In", systemImage: "plus") { zoom = clamped(zoom * 1.5) }
            }
            .labelStyle(.iconOnly).buttonStyle(.borderless).font(.caption)
            .padding(.horizontal, 8).padding(.vertical, 4)
            .background(.regularMaterial, in: .rect(cornerRadius: 6))
            .padding(6)
        }
    }

    private func clamped(_ z: Double) -> Double { min(8, max(1, z)) }

    private func openInPreview() {
        guard browser.openNotePreviewAllowed, let data = model.data, let url = PreviewFile.write(data, hash: model.hash),
              let preview = NSWorkspace.shared.urlForApplication(withBundleIdentifier: "com.apple.Preview") else { NSSound.beep(); return }
        NSWorkspace.shared.open([url], withApplicationAt: preview, configuration: NSWorkspace.OpenConfiguration())
    }
}
