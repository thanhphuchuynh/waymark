#if os(macOS)  // Import is Mac only.
import Combine
import Foundation

/// The import window's state: connect to a source, preview it, then write one note at a time.
@MainActor
public final class ImportModel: ObservableObject {
    public enum Step: Equatable {
        case connect, permissionNeeded, unsupported
        case preview(ImportPreview)
        case running(done: Int, total: Int)
        case done(created: Int, issues: [ImportIssue])
    }

    @Published public private(set) var step: Step = .connect
    /// Why the last connect (or re-read) failed; shown on the Connect step.
    @Published public private(set) var error: String?
    @Published public private(set) var accounts: [AccountRecord] = []
    /// What was read: its notebook's name, and Inkdrop's version.
    @Published public private(set) var source: ScanRecord?

    private enum Kind {
        case appleNotes(includeTrashed: Bool), folder(URL)
        case inkdrop(address: String, user: String, password: String)
    }
    private typealias Found = (scan: ScanRecord, accounts: [AccountRecord], locked: [String], unsupported: Bool)

    /// While importing: Cancel was pressed, and the note at hand is still being finished.
    /// When done: so the rest wasn't imported.
    @Published public private(set) var cancelled = false
    /// When done: how many notes were passed over, because they are here.
    @Published public private(set) var already = 0
    /// Nobody will see Done: the log is all that tells.
    private var unseen = false

    private let library: Library
    private let container: URL
    private var isAppleNotes = false
    private var locked: [String] = []
    /// Goes up when what was read, or is being read, isn't wanted any more.
    private var drops = 0
    /// Ends the running import before its next note.
    private var stop: (() -> Void)?
    /// The log note of the last run, once written.
    private var logId: String?
    /// Notes' own "Export as Markdown", offered as the other way in, arrived with macOS 26.
    public let offersMarkdownExport: Bool

    public init(library: Library, container: URL = FileManager.default.homeDirectoryForCurrentUser
        .appending(path: "Library/Group Containers/group.com.apple.notes"),
        osMajor: Int = ProcessInfo.processInfo.operatingSystemVersion.majorVersion) {
        self.library = library
        self.container = container
        offersMarkdownExport = osMajor >= 26
    }

    /// Back to the start, letting go of what was read or still is. Not while importing.
    public func reset() async {
        if case .running = step { return }
        await drop()
        error = nil
        step = .connect
    }

    public func connectAppleNotes() async { await load(.appleNotes(includeTrashed: false)) }

    /// An Obsidian vault too: the core knows one.
    public func chooseMarkdownFolder(_ url: URL) async { await load(.folder(url)) }

    /// The password isn't kept here. The core has it for as long as this import is open.
    public func connectInkdrop(address: String, user: String, password: String) async {
        await load(.inkdrop(address: address, user: user, password: password))
    }

    private func load(_ kind: Kind) async {
        if case .running = step { return }
        step = .connect
        await drop()
        error = nil
        isAppleNotes = if case .appleNotes = kind { true } else { false }
        let mine = drops
        do {
            let found = try await read(kind)
            // The sheet was closed meanwhile: nothing of it stays in memory.
            guard mine == drops else { return await close(found.scan) }
            take(found)
            if found.unsupported { return }
            let preview = try await library.run { try $0.importPreview(scanId: found.scan.scanId) }
            if mine == drops { step = .preview(preview) }
        } catch {
            guard mine == drops else { return }
            fail(error)
            await drop()
        }
    }

    /// Off the vault's queue: it can take a while.
    private func read(_ kind: Kind) async throws -> Found {
        switch kind {
        case .appleNotes(let trashed):
            let path = container.path
            let r = try await library.runNetwork { try $0.scanAppleNotes(container: path, includeTrashed: trashed) }
            return (r.scan, r.accounts, r.locked, r.unsupportedVersion)
        case .folder(let url):
            return (try await library.runNetwork { try $0.scanMarkdownFolder(path: url.path) }, [], [], false)
        case .inkdrop(let address, let user, let password):
            let scan = try await library.runNetwork { try $0.scanInkdrop(address: address, user: user, password: password) }
            return (scan, [], [], false)
        }
    }

    private func take(_ found: Found) {
        (source, accounts, locked) = (found.scan, found.accounts, found.locked)
        if found.unsupported { step = .unsupported }
    }

    private func drop() async {
        drops += 1
        guard let scan = source else { return }
        source = nil
        await close(scan)
    }

    private func close(_ scan: ScanRecord) async {
        try? await library.run { $0.dropScan(scanId: scan.scanId) }
    }

    private func fail(_ e: Error) {
        guard case WaymarkError.PermissionDenied = e else { return (step, error) = (.connect, isAppleNotes ? describe(e) : plain(describe(e), choosing: true)) }
        // Full Disk Access is only the way in for Apple Notes.
        if isAppleNotes { return step = .permissionNeeded }
        (step, error) = (.connect, "Waymark may not read this folder. Allow it in System Settings › Privacy & Security › Files and Folders, then choose the folder again.")
    }

    /// Imports what was previewed. Notes already imported are passed over.
    public func run(options: ImportOptionsRecord) async {
        guard case .preview(let preview) = step, var scan = source else { return }
        (cancelled, unseen, logId) = (false, false, nil)
        let key = UUID()
        library.stopImport[key] = { self.cancel(unseen: true) }
        defer { library.stopImport[key] = nil }
        step = .running(done: 0, total: Int(preview.notes) + (options.includeTrashed ? Int(preview.trashedAvailable) : 0))
        // Apple Notes' Recently Deleted is only read when asked for.
        if options.includeTrashed, preview.trashedAvailable > scan.trashed {
            await drop()
            do {
                let found = try await read(.appleNotes(includeTrashed: true))
                take(found)
                if found.unsupported { return }
                scan = found.scan
            } catch { return fail(error) }
        }
        let total = Int(scan.count) + (options.includeTrashed ? Int(scan.trashed) : 0)
        step = .running(done: 0, total: total)
        let loop = Task { [scan] in
            await library.importNotes(scan, options: options) { step = .running(done: $0, total: total) }
        }
        stop = loop.cancel
        if cancelled { loop.cancel() }
        let (ids, found, here, stopped, cut) = await loop.value
        (stop, source) = (nil, nil)
        var issues = scan.issues + locked.map { ImportIssue(noteTitle: $0, message: "Locked note skipped", noteId: nil) } + found
        if let stopped { issues.insert(.stop(stopped, goOn: "Import again to go on: notes already here are skipped."), at: 0) }
        // Saved before Done shows: opening one issue closes the sheet, and the list must survive that.
        if !issues.isEmpty || (cut && unseen) { await writeLog(ids.count, issues, cut: cut) }
        // Cancel may have been pressed since, and cancelled nothing.
        (cancelled, already, step) = (cut, here, .done(created: ids.count, issues: issues))
    }

    private func writeLog(_ created: Int, _ issues: [ImportIssue], cut: Bool) async {
        logId = await library.saveImportLog(created: created, issues: (cut ? [.cancelled()] : []) + issues)
    }

    /// Stops before the next note; the ones written stay. Doesn't wait for a picture.
    /// `unseen`: the window is gone, or Waymark quits.
    public func cancel(unseen: Bool = false) {
        guard case .running = step else { return }
        self.unseen = self.unseen || unseen
        cancelled = true
        stop?()
    }

    /// The id of the note holding the result, writing it if there is none yet ("" if it couldn't).
    public func saveLog() async -> String {
        guard case .done(let created, let issues) = step else { return "" }
        if logId == nil { await writeLog(created, issues, cut: cancelled) }
        return logId ?? ""
    }
}
#endif
