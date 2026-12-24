import AppKit
import UniformTypeIdentifiers
import WaymarkKit

/// Imports files into the browser's notebook, opens the first new note, and reports skipped files.
@MainActor
func runImport(_ urls: [URL], into browser: Browser) async {
    let r = await browser.importFiles(urls)
    if let first = r.ids.first { await browser.selectNote(first) }
    guard !r.errors.isEmpty else { return }
    let a = NSAlert()
    a.messageText = r.ids.isEmpty ? "Nothing was imported." : "Some files weren't imported."
    a.informativeText = r.errors.map(\.message).joined(separator: "\n")
    a.runModal()
}

/// False if the panel was cancelled.
@MainActor @discardableResult
func chooseAndImport(into browser: Browser) -> Bool {
    let p = NSOpenPanel()
    p.allowsMultipleSelection = true
    p.allowedContentTypes = importTypes
    p.prompt = "Import"
    guard p.runModal() == .OK else { return false }
    Task { await runImport(p.urls, into: browser) }
    return true
}

@MainActor
func chooseFolder() -> URL? {
    let p = NSOpenPanel()
    p.canChooseFiles = false
    p.canChooseDirectories = true
    p.prompt = "Choose"
    return p.runModal() == .OK ? p.url : nil
}

let importTypes: [UTType] = [.plainText, UTType(filenameExtension: "md") ?? .plainText, UTType(filenameExtension: "markdown") ?? .plainText]
let importExtensions: Set<String> = ["md", "markdown", "txt"]
