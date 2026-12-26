#if os(macOS)  // Apple Notes import is Mac only.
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

    private enum Source { case appleNotes(includeTrashed: Bool), folder(URL) }
    private let library: Library
    private let container: URL
    private var source = Source.appleNotes(includeTrashed: false)
    private var scan: ScanRecord?
    private var locked: [String] = []
    private var cancelled = false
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

    /// Back to the start, letting go of what was scanned. Not while importing.
    public func reset() async {
        if case .running = step { return }
        await drop()
        error = nil
        step = .connect
    }

    public func connectAppleNotes() async { await load(.appleNotes(includeTrashed: false)) }

    public func chooseMarkdownFolder(_ url: URL) async { await load(.folder(url)) }

    private func load(_ source: Source) async {
        if case .running = step { return }
        step = .connect
        do {
            let id = try await read(source).scanId
            if step != .unsupported { step = .preview(try await library.run { try $0.importPreview(scanId: id) }) }
        } catch { fail(error) }
    }

    /// Scans `source`, replacing the scan held so far. Off the vault's queue: it can take a while.
    private func read(_ source: Source) async throws -> ScanRecord {
        await drop()
        error = nil
        self.source = source
        let found: ScanRecord
        switch source {
        case .appleNotes(let trashed):
            let path = container.path
            let r = try await library.runNetwork { try $0.scanAppleNotes(container: path, includeTrashed: trashed) }
            (found, accounts, locked) = (r.scan, r.accounts, r.locked)
            if r.unsupportedVersion { step = .unsupported }
        case .folder(let url):
            found = try await library.runNetwork { try $0.scanMarkdownFolder(path: url.path) }
            (accounts, locked) = ([], [])
        }
        scan = found
        return found
    }

    private func drop() async {
        guard let id = scan?.scanId else { return }
        scan = nil
        try? await library.run { $0.dropScan(scanId: id) }
    }

    private func fail(_ e: Error) {
        // Full Disk Access is only the way in for Apple Notes; a chosen folder just shows the error.
        if case WaymarkError.PermissionDenied = e, case .appleNotes = source { step = .permissionNeeded; return }
        step = .connect
        error = describe(e)
    }

    /// Imports what was previewed. Notes already imported are passed over.
    public func run(options: ImportOptionsRecord) async {
        guard case .preview(let preview) = step, var scan else { return }
        cancelled = false
        logId = nil
        step = .running(done: 0, total: Int(preview.notes))
        // Recently Deleted is only read when asked for.
        if options.includeTrashed, preview.trashedAvailable > 0, case .appleNotes(false) = source {
            do { scan = try await read(.appleNotes(includeTrashed: true)) } catch { return fail(error) }
            if step == .unsupported { return }
        }
        // What is in the trash comes after the rest.
        let total = Int(scan.count) + (options.includeTrashed ? Int(scan.trashed) : 0), id = scan.scanId
        var created = 0
        var issues = scan.issues + locked.map { ImportIssue(noteTitle: $0, message: "Locked note skipped", noteId: nil) }
        step = .running(done: 0, total: total)
        for i in 0..<total {
            if cancelled { break }
            do {
                let index = UInt32(i)
                let files = try await library.run { try $0.scanAttachments(scanId: id, index: index) }
                // Decoding photos stays off both the main thread and the vault's queue.
                let bytes = await Task.detached {
                    files.map { f in f.isImage ? f.path.flatMap(jpegIfNeeded) : nil }
                }.value
                switch try await library.run({ try $0.importOne(scanId: id, index: index, opts: options, attachmentBytes: bytes) }) {
                case .created(_, let more): created += 1; issues += more
                case .alreadyImported: break
                case .failed(let issue): issues.append(issue)
                }
            } catch {
                // The scan or the vault is gone: the remaining notes would fail the same way.
                issues.append(ImportIssue(noteTitle: "Import stopped", message: describe(error), noteId: nil))
                break
            }
            step = .running(done: i + 1, total: total)
        }
        await drop()
        if created > 0 { library.markStarted() }
        await library.refresh()
        // Imported images and recordings get their text now, not at the next launch; not waited for.
        if created > 0 { Task(priority: .utility) { [library] in await library.mediaText.backfill() } }
        // Saved before Done shows: opening one issue closes the sheet, and the list must survive that.
        if !issues.isEmpty { logId = await writeLog(created: created, issues: issues) }
        step = .done(created: created, issues: issues)
    }

    /// Stops before the next note; the ones written stay.
    public func cancel() { cancelled = true }

    /// The id of the note in Inbox holding the result, writing it if there is none yet ("" if it couldn't).
    public func saveLog() async -> String {
        guard case .done(let created, let issues) = step else { return "" }
        if logId == nil { logId = await writeLog(created: created, issues: issues) }
        return logId ?? ""
    }

    private func writeLog(created: Int, issues: [ImportIssue]) async -> String? {
        let title = "Import log " + Date().formatted(Date.ISO8601FormatStyle(timeZone: .current).year().month().day())
        var text = "Imported \(created) note\(created == 1 ? "" : "s")\n"
        if !issues.isEmpty {
            text += "\n## Things to check\n\n" + issues.map { "- \($0.noteTitle): \($0.message)\n" }.joined()
        }
        do {
            let id = try await library.run { [text] s in
                let id = try s.createNote(notebookId: nil).id
                _ = try s.setTitle(id: id, title: title)
                _ = try s.applyEdit(id: id, edits: [TextEdit(from: 0, to: 0, insert: text)], baseVersion: nil)
                return id
            }
            await library.refresh()
            return id
        } catch {
            library.report(error)
            return nil
        }
    }
}
#endif
