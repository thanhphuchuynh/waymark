import Foundation

#if os(macOS)  // The iPhone has no import.
extension Library {
    /// Writes the notes of an open import one by one, then lets go of it. Each is whole or not
    /// made. Cancelling the task finishes the note being written and begins no other. `stopped`
    /// is why it had to end before the last note, `cancelled` that it did for that, `already` how
    /// many notes are here. All of it off the vault's queue: saving what is typed would wait there
    /// for every picture. What the scan itself couldn't read is in `scan.issues`, not here.
    func importNotes(_ scan: ScanRecord, options: ImportOptionsRecord, progress: (Int) -> Void = { _ in }) async
        -> (ids: [String], issues: [ImportIssue], already: Int, stopped: String?, cancelled: Bool) {
        let id = scan.scanId, drawings = Drawings()
        var ids: [String] = [], issues: [ImportIssue] = [], already = 0, stopped: String?, cancelled = false
        do {
            // What is in the trash comes after the rest.
            for i in 0..<scan.count + (options.includeTrashed ? scan.trashed : 0) {
                let files = try await runNetwork { try $0.scanAttachments(scanId: id, index: i) }
                // One after the other: a photo takes 50 MB and more while it is converted.
                for (n, file) in files.enumerated() where file.isImage {
                    let picture = try await unlessCancelled { [self] in
                        let (photo, drawing) = try await runNetwork { session in
                            try autoreleasepool { () -> (Data?, Data?) in
                                // No file: Inkdrop may have it. What the vault takes, the core has stored now.
                                let bytes = if let path = file.path { try? Data(contentsOf: URL(filePath: path), options: .mappedIfSafe) }
                                    else { try session.fetchImage(scanId: id, index: i, attachment: UInt32(n)) }
                                guard let bytes else { return (nil, nil) }
                                return isDrawing(bytes) ? (nil, bytes) : (jpegIfNeeded(bytes), nil)
                            }
                        }
                        return if let drawing { await drawings.png(drawing) } else { photo }
                    }
                    // Stored now: those of a note are never in memory together.
                    if let picture { try await runNetwork { try $0.giveImage(scanId: id, index: i, attachment: UInt32(n), bytes: picture) } }
                }
                try Task.checkCancellation()
                let written = try await runNetwork { try $0.importOne(scanId: id, index: i, opts: options) }
                switch written {
                case .created(let note, let more): ids.append(note); issues += more
                case .alreadyImported: already += 1
                case .failed(let issue): issues.append(issue)
                }
                progress(Int(i) + 1)
            }
        } catch is CancellationError {
            cancelled = true
        } catch {
            stopped = describe(error)
        }
        drawings.close()
        // In a task of its own: this one may be cancelled.
        await Task { [made = !ids.isEmpty] in
            try? await run { $0.dropScan(scanId: id) }
            if made { markStarted() }
            await refresh()
            // Imported images and recordings get their text now, not at the next launch; not waited for.
            if made { Task(priority: .utility) { await mediaText.backfill() } }
        }.value
        return (ids, issues, already, stopped, cancelled)
    }

    /// Before quitting: every import ends before its next note, and its log is written.
    public func stopImports() async {
        stopImport.values.forEach { $0() }
        while !stopImport.isEmpty, !Task.isCancelled { try? await Task.sleep(for: .milliseconds(20)) }
    }

    /// `work`, for as long as nobody cancels: it makes no note, so its late answer can go.
    private func unlessCancelled<T: Sendable>(_ work: @escaping @Sendable () async throws -> T) async throws -> T {
        try Task.checkCancellation()
        let (answer, say) = AsyncThrowingStream.makeStream(of: T.self)
        Task {
            do { say.yield(try await work()); say.finish() } catch { say.finish(throwing: error) }
        }
        for try await value in answer { return value }
        throw CancellationError()
    }
}

extension Library {
    /// The result of an import as a note; nil if it couldn't be written.
    public func saveImportLog(created: Int, issues: [ImportIssue]) async -> String? {
        do {
            let id = try await run { try $0.saveImportLog(created: UInt32(created), issues: issues) }
            await refresh()
            return id
        } catch {
            report(error)
            return nil
        }
    }
}

extension ImportIssue {
    /// Why the import had to end early, and how to go on. It goes first: a long list hides its end.
    static func stop(_ reason: String, goOn: String) -> ImportIssue {
        // Inkdrop's stops say that themselves.
        let rest = reason.contains("import again ") ? "" : " " + goOn
        return ImportIssue(noteTitle: "Import stopped", message: reason + (reason.hasSuffix(".") ? "" : ".") + rest, noteId: nil)
    }
    static func cancelled(_ rest: String = "The rest wasn't imported.") -> ImportIssue {
        ImportIssue(noteTitle: "Cancelled", message: rest, noteId: nil)
    }
    public var isStop: Bool { noteTitle == "Import stopped" && noteId == nil }
    /// The title for the screen. Inkdrop allows an empty one.
    public var title: String { noteTitle.isEmpty ? "Untitled" : noteTitle }
    /// The message for the screen.
    public var words: String { plain(message) }
}

/// Without the system's own words for what went wrong: those are for the log. The same as on
/// Windows and Linux. `choosing`: a folder to import from.
func plain(_ text: String, choosing: Bool = false) -> String {
    text.replacing(/^(?:(File|Folder) not read: |Io: )?[^:(]*\(os error (\d+)\)\.?/) { found in
        if found.2 == "28" { return "The disk is full." }
        guard let what = choosing ? "folder" : found.1?.lowercased() else { return "The note can't be saved." }
        return "The \(what) " + (found.2 == "2" ? "isn't there any more." : "can't be read.")
    }
    .replacing("(invalid: ", with: "(")
}

extension Browser {
    /// New notes from .md / .txt files, in the selected notebook (Inbox otherwise).
    public func importFiles(_ urls: [URL]) async -> (ids: [String], issues: [ImportIssue]) {
        let book: String? = if case .notebook(let b) = selection { b } else { nil }
        let options = ImportOptionsRecord(rootName: nil, notebookId: book)
        do {
            let scan = try await library.runNetwork { try $0.scanMarkdownFiles(paths: urls.map(\.path)) }
            let loop = Task { await library.importNotes(scan, options: options) }
            let key = UUID()
            library.stopImport[key] = loop.cancel
            defer { library.stopImport[key] = nil }
            let (ids, found, _, stopped, cancelled) = await loop.value
            var issues = scan.issues + found
            if cancelled {
                // Only quitting does that, and an alert would hold it up: the log tells.
                issues.insert(.cancelled("The rest of these files weren't imported."), at: 0)
                _ = await library.saveImportLog(created: ids.count, issues: issues)
                return (ids, [])
            }
            // Not "import again": loose files aren't recognised, the first ones would come twice.
            if let stopped { issues.insert(.stop(stopped, goOn: "The rest of these files weren't imported."), at: 0) }
            return (ids, issues)
        } catch {
            return ([], [ImportIssue(noteTitle: "Import stopped", message: describe(error), noteId: nil)])
        }
    }
}
#endif

extension Browser {
    /// A note dropped on a sidebar item: a notebook (or Inbox = none) moves it, a status sets it,
    /// Trash trashes it. Unknown notes and other targets do nothing.
    @discardableResult
    public func move(note id: String, to target: SidebarItem) async -> Bool {
        guard library.allNotes.contains(where: { $0.meta.id == id }) else { return false }
        let change: (@Sendable (Session) throws -> NoteMeta)
        switch target {
        case .notebook(let b): change = { try $0.setNotebook(id: id, notebookId: b) }
        case .inbox: change = { try $0.setNotebook(id: id, notebookId: nil) }
        case .status(let s): change = { try $0.setStatus(id: id, status: s) }
        case .trash: change = { try $0.trashNote(id: id) }
        default: return false
        }
        do { _ = try await library.run(change) } catch { library.report(error); return false }
        if target == .trash, selectedNoteId == id { await selectNote(nil) }
        await library.refresh()
        return true
    }
}
