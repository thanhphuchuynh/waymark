import AppKit
import UniformTypeIdentifiers
import WaymarkKit

/// Imports files into the browser's notebook, opens the first new note, and says what to check.
@MainActor
func runImport(_ urls: [URL], into browser: Browser) async {
    let r = await browser.importFiles(urls)
    if let first = r.ids.first { await browser.selectNote(first) }
    guard !r.issues.isEmpty else { return }
    let shown = r.issues.prefix(10), more = r.issues.count - shown.count
    var lines = shown.map { "\($0.noteTitle): \($0.message)" }
    if more > 0, await library.saveImportLog(created: r.ids.count, issues: r.issues) != nil {
        lines.append("and \(more) more in the import log")
    }
    let a = NSAlert()
    a.messageText = r.ids.isEmpty ? "Nothing was imported." : "Imported \(r.ids.count) note\(r.ids.count == 1 ? "" : "s"), with something to check."
    a.informativeText = lines.joined(separator: "\n")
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
