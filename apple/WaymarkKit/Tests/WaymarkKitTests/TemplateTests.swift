import Foundation
import Testing
@testable import WaymarkKit

/// A note with this title and text, open in `b`, then made a template.
@MainActor
private func template(_ b: Browser, _ title: String, _ text: String = "") async throws -> String {
    await b.createNote(); let id = try #require(b.selectedNoteId)
    await b.setTitle(title); await b.edit(text: text)
    await b.setTemplate(true)
    return id
}

@MainActor private func meta(_ lib: Library, _ id: String) throws -> NoteMeta {
    try #require(lib.allNotes.first { $0.meta.id == id }).meta
}

@MainActor @Test func templatesAreOnlyInTheirOwnList() async throws {
    let dir = tempVault(); let lib = await openLibrary(dir); let b = Browser(library: lib)
    await lib.createNotebook(name: "Work", parent: nil)
    let book = try #require(lib.notebooks.first).id
    await b.select(.notebook(book))
    await b.createNote(); let id = try #require(b.selectedNoteId)
    await b.setTitle("Meeting"); await b.setTags(["x"]); await b.setStatus(.active)
    _ = try await agentCall(dir, agent: "Claude Code", tool: "update_note", args: ["id": id, "body": "agenda"])
    await lib.refresh()
    await b.setTemplate(true)
    let m = try meta(lib, id)
    #expect(m.template && m.agent)
    let lists: [SidebarItem] = [.allNotes, .inbox, .agents, .reminders, .notebook(book), .status(.active), .tag("x"), .trash, .templates]
    #expect(lists.filter { matches(m, $0, descendants: [book]) } == [.templates])
    #expect(lib.count(.allNotes) == 0 && lib.count(.templates) == 1)
    #expect(noteCount(in: book, books: lib.notebooks, notes: lib.allNotes) == 1)
    #expect(lib.noteTitles.isEmpty && lib.recentNotes(3).isEmpty)
    #expect(await b.openNote(titled: "Meeting") == false)
    await b.trash()
    let gone = try meta(lib, id)
    #expect(lists.filter { matches(gone, $0, descendants: [book]) } == [.trash])
    #expect(lib.templates.isEmpty)
    await b.show(id)
    #expect(b.selection == .trash && b.selectedNoteId == id)
}

@MainActor @Test func templatesAreNotLinkedFromNorMentioned() async throws {
    let lib = await openLibrary(); let b = Browser(library: lib)
    _ = try await template(b, "Links", "see [[Beta]]")
    _ = try await template(b, "Says", "ask Beta today")
    await b.createNote(); let beta = try #require(b.selectedNoteId)
    await b.setTitle("Beta")
    await lib.refresh()
    await b.selectNote(beta)
    await linksSettled(b)
    #expect(b.links.linked.isEmpty && b.links.mentions.isEmpty)
    #expect(lib.noteTitles == ["Beta"])   // what `[[` offers
}

@MainActor @Test func templatesAreSortedByTitle() async throws {
    let lib = await openLibrary(); let b = Browser(library: lib)
    let beta = try await template(b, "beta")
    let same = [try await template(b, "Same"), try await template(b, "Same")].sorted()
    let untitled = try await template(b, "")
    let alpha = try await template(b, "Alpha")
    let order = [alpha, beta] + same + [untitled]
    #expect(lib.templates.map(\.meta.id) == order)
    await b.selectNote(untitled); await b.setPinned(true)
    await lib.refresh()
    await b.select(.templates)
    b.sort = .created
    #expect(b.visibleNotes.map(\.meta.id) == order)
}

@MainActor @Test func templatesSearchStaysInsideTemplates() async throws {
    let lib = await openLibrary(); let b = Browser(library: lib)
    let t = try await template(b, "Apple pie")
    await b.createNote(); await b.setTitle("Apple tart"); let n = try #require(b.selectedNoteId)
    await lib.refresh()
    await b.select(.templates); await b.setQuery("apple")
    #expect(b.visibleNotes.map(\.meta.id) == [t])
    await b.select(.allNotes); await b.setQuery("apple")
    #expect(b.visibleNotes.map(\.meta.id) == [n])
}

@MainActor @Test func templatesTypedQualifierWorksInAllNotes() async throws {
    let lib = await openLibrary(); let b = Browser(library: lib)
    let t = try await template(b, "Apple pie")
    await b.select(.allNotes); await b.setQuery("template:yes apple")
    #expect(b.visibleNotes.map(\.meta.id) == [t])
    await b.select(.inbox); await b.searchEverywhere()
    #expect(b.visibleNotes.map(\.meta.id) == [t])
}

@MainActor @Test func templatesNewNoteHasTheWordsJustTyped() async throws {
    let lib = await openLibrary(); let b = Browser(library: lib); let other = Browser(library: lib)
    let t = try await template(b, "T", "old")
    await other.selectNote(t)
    other.type(text: "last words", in: t)   // not waited for
    await b.newNote(from: t)
    let new = try #require(b.selectedNoteId)
    #expect(new != t)
    #expect(try await body(lib, t) == "last words")
    #expect(try await body(lib, new) == "last words")
}

@MainActor @Test func templatesNewNoteStartsWithTitleAndCursor() async throws {
    let lib = await openLibrary(); let b = Browser(library: lib)
    let t = try await template(b, "T", "👋 {{cursor}} x")
    await b.newNote(from: t)
    let new = try #require(b.selectedNoteId)
    #expect(lib.takeTitleFocus(new))
    #expect(!lib.takeTitleFocus(new))
    #expect(lib.takeCaret(new) == CaretStart(at: 3, focus: false))
    #expect(lib.takeCaret(new) == nil)
    let plain = try await template(b, "P", "no mark")
    await b.newNote(from: plain)
    #expect(lib.takeCaret(try #require(b.selectedNoteId)) == CaretStart(at: nil, focus: false))
}

@MainActor @Test func templatesLockHidesTheCaret() async throws {
    let lib = await openLibrary(); let b = Browser(library: lib)
    let t = try await template(b, "T", "secret {{cursor}}")
    await b.newNote(from: t)
    let new = try #require(b.selectedNoteId)
    _ = try await lib.setUpLock(password: "correct horse battery", hint: nil, vaultRecoveryKey: nil)
    try await lib.lockNote(new)
    #expect(lib.takeCaret(new) == nil && !lib.takeTitleFocus(new))
}

@MainActor @Test func templatesNewNoteGoesToTheSelectedNotebook() async throws {
    let lib = await openLibrary(); let b = Browser(library: lib)
    await lib.createNotebook(name: "Work", parent: nil)
    let book = try #require(lib.notebooks.first).id
    let t = try await template(b, "T")
    await b.select(.notebook(book))
    await b.newNote(from: t)
    #expect(try meta(lib, try #require(b.selectedNoteId)).notebookId == book)
    #expect(b.selection == .notebook(book))
    await b.select(.templates)
    await b.newNote(from: t)
    let new = try #require(b.selectedNoteId)
    #expect(try meta(lib, new).notebookId == nil)
    #expect(b.selection == .allNotes && b.visibleNotes.contains { $0.meta.id == new })
}

@MainActor @Test func templatesBlankInTheirListIsATemplate() async throws {
    let lib = await openLibrary(); let b = Browser(library: lib)
    await b.select(.templates)
    await b.createNote()
    let m = try meta(lib, try #require(b.selectedNoteId))
    #expect(m.template && m.notebookId == nil && b.selection == .templates)
}

@MainActor @Test func templatesTodaysNoteIsMadeOnce() async throws {
    let lib = await openLibrary(); let b = Browser(library: lib)
    let cal = Calendar.current   // the device's zone, as the note's date is
    let day = cal.startOfDay(for: .now)
    let late = try #require(cal.date(bySettingHour: 23, minute: 59, second: 0, of: day))
    let next = late.addingTimeInterval(120)
    let first = try #require(await lib.todaysNote(in: nil, now: late))
    #expect(lib.takeCaret(first) == CaretStart(at: nil, focus: true))
    #expect(!lib.takeTitleFocus(first))
    let second = try #require(await lib.todaysNote(in: nil, now: next))
    #expect(try meta(lib, first).title != meta(lib, second).title)
    _ = lib.takeCaret(second)
    #expect(await lib.todaysNote(in: nil, now: late) == first)
    #expect(lib.takeCaret(first) == nil)
    await b.select(.templates)
    await b.openTodaysNote()
    let today = try #require(b.selectedNoteId)
    #expect(b.selection == .allNotes && b.visibleNotes.contains { $0.meta.id == today })
}

@MainActor @Test func templatesDailySettingShowsWhenMissing() async throws {
    let lib = await openLibrary(); let b = Browser(library: lib)
    let t = try await template(b, "Day", "plan")
    await lib.setDailyTemplate(t)
    #expect(lib.dailyTemplate == t && !lib.dailyTemplateMissing)
    await b.trash()
    #expect(lib.dailyTemplateMissing)
    let id = try #require(await lib.todaysNote(in: nil))
    #expect(try await body(lib, id) == "")
    await b.selectNote(t); await b.restore()
    #expect(!lib.dailyTemplateMissing)
}

@MainActor @Test func templatesLeaveSpotlightAndComeBack() async throws {
    let lib = await openLibrary(); let b = Browser(library: lib); let idx = FakeIndex()
    let s = SpotlightSync(library: lib, index: idx, defaults: suite())
    await b.createNote(); let id = try #require(b.selectedNoteId); await lib.refresh(); await s.sync()
    let edited = try meta(lib, id).updatedAt
    #expect(idx.items[id] != nil)
    await b.setTemplate(true); await s.sync()
    #expect(idx.items[id] == nil)
    await b.setTemplate(false); await s.sync()
    #expect(idx.items[id] != nil)
    #expect(try meta(lib, id).updatedAt == edited)
}

@MainActor @Test func templatesNeverScheduleAReminder() async throws {
    let center = FakeNotificationCenter(auth: .allowed)
    let lib = Library(defaults: suite(), notifications: center)
    lib.reminders.start()
    await lib.open(dataDir: tempVault(), keychain: false)
    let b = Browser(library: lib)
    await b.createNote(); let id = try #require(b.selectedNoteId)
    await lib.setReminder(id: id, at: .now.addingTimeInterval(3600), repeat: .none, message: nil)
    #expect(center.requests.values.contains { $0.noteId == id })
    await b.setTemplate(true)
    #expect(!center.requests.values.contains { $0.noteId == id })
}

@Test func placeholdersAreFoundInsideCodeToo() {
    let text = "👋 {{title}} `{{date}}`\n```\n{{time}} {{cursor}} {{date:X}} {{ title }}\n```"
    let ns = text as NSString
    let runs = placeholderRuns(text, in: NSRange(location: 0, length: ns.length))
    #expect(runs.map { ns.substring(with: $0.range) } == ["{{title}}", "{{date}}", "{{time}}", "{{cursor}}"])
    #expect(runs.allSatisfy { $0.style == .placeholder })
    #expect(placeholderRuns(text, in: ns.lineRange(for: NSRange(location: 0, length: 0))).count == 2)
}

// The lists change below with no new `setQuery`, as a click in the Mac's sidebar does.
@MainActor @Test func templatesStayOutOfAllNotesAfterASearchInTemplates() async throws {
    let lib = await openLibrary(); let b = Browser(library: lib)
    let t = try await template(b, "Apple pie")
    await b.createNote(); await b.setTitle("Apple tart"); let n = try #require(b.selectedNoteId)
    await lib.refresh()
    await b.select(.templates); await b.setQuery("apple")
    await b.select(.allNotes); await b.searchTask?.value
    #expect(b.visibleNotes.map(\.meta.id) == [n])
    await b.select(.templates); await b.searchTask?.value
    #expect(b.visibleNotes.map(\.meta.id) == [t])
}

@MainActor @Test func templatesSearchFollowsTheNotebook() async throws {
    let lib = await openLibrary(); let b = Browser(library: lib)
    var books: [String] = [], notes: [String] = []
    for name in ["One", "Two"] {
        await lib.createNotebook(name: name, parent: nil)
        let book = try #require(lib.notebooks.first { $0.name == name }).id
        await b.select(.notebook(book))
        await b.createNote(); await b.setTitle("Apple \(name)")
        books.append(book); notes.append(try #require(b.selectedNoteId))
    }
    await lib.refresh()
    await b.select(.notebook(books[0])); await b.setQuery("apple")
    await b.searchEverywhere()
    b.selection = .notebook(books[1])
    #expect(b.visibleNotes.isEmpty)   // not the old list's results meanwhile
    await b.searchTask?.value
    #expect(b.visibleNotes.map(\.meta.id) == [notes[1]] && !b.searchAll)
}

@MainActor @Test func templatesTypedQualifierSurvivesAChangeOfList() async throws {
    let lib = await openLibrary(); let b = Browser(library: lib)
    let t = try await template(b, "Apple pie")
    await b.select(.inbox); await b.setQuery("template:yes apple")
    await b.select(.allNotes); await b.searchTask?.value
    #expect(b.visibleNotes.map(\.meta.id) == [t])
}

@MainActor @Test func templatesCaretIsThereWhenTheListShowsTheNote() async throws {
    let lib = await openLibrary(); let b = Browser(library: lib)
    let t = try await template(b, "T", "x")
    var early: [Bool] = []
    lib.onRefresh = { [unowned lib] in
        for n in lib.allNotes where !n.meta.template {
            early.append(lib.carets[n.meta.id] != nil && lib.titleFocus.contains(n.meta.id))
        }
    }
    let made = await b.newNote(from: t)
    #expect(early.first == true)
    #expect(made == b.selectedNoteId && made != t)
    #expect(await b.newNote(from: "nope") == nil)
    #expect(await b.openTodaysNote() == b.selectedNoteId)
}

@MainActor @Test func templatesShowKeepsASearchThatHasTheNote() async throws {
    let lib = await openLibrary(); let b = Browser(library: lib)
    let t = try await template(b, "Pear")
    await b.createNote(); await b.setTitle("Apple"); let n = try #require(b.selectedNoteId)
    await lib.refresh()
    await b.setQuery("apple"); b.searchText = "apple"
    await b.show(n)
    #expect(b.searchText == "apple" && b.selection == .allNotes && b.selectedNoteId == n)
    await b.show(t)
    #expect(b.searchText == "" && b.selection == .templates && b.selectedNoteId == t)
}

@MainActor @Test func templatesTodaysNoteHasTheWordsJustTyped() async throws {
    let lib = await openLibrary(); let b = Browser(library: lib)
    let t = try await template(b, "Day", "old")
    await lib.setDailyTemplate(t)
    b.type(text: "last words", in: t)   // not waited for
    let id = try #require(await lib.todaysNote(in: nil))
    #expect(try await body(lib, id) == "last words")
}

/// The iPhone chooses the list and sets the query in one task, at every key press.
@MainActor @Test func templatesSearchAsTypedOnThePhone() async throws {
    let lib = await openLibrary(); let b = Browser(library: lib)
    var ids: [String] = []
    for title in ["bug", "bus", "bee"] {
        await b.createNote(); await b.setTitle(title); ids.append(try #require(b.selectedNoteId))
    }
    await lib.refresh()
    func type(_ list: SidebarItem, _ q: String) -> Task<Void, Never> {
        Task { await b.select(list); await b.setQuery(q) }
    }
    for t in ["b", "bu", "bug"].map({ type(.allNotes, $0) }) { await t.value }
    #expect(b.visibleNotes.map(\.meta.id) == [ids[0]])
    #expect(b.searches == 1)
    // A screen for another list opens while the last one's query is still held.
    await type(.inbox, "bee").value
    #expect(b.visibleNotes.map(\.meta.id) == [ids[2]])
    #expect(b.searches == 2)
}

@Test func templatesCaretStaysInTheTextAndBetweenCharacters() {
    #expect(caretLocation(nil, in: "ab") == 2)
    #expect(caretLocation(1, in: "ab") == 1)
    #expect(caretLocation(9, in: "ab") == 2)          // the text shrank since
    #expect(caretLocation(2, in: "a👍🏽b") == 1)        // inside a character of four units
    #expect(caretLocation(5, in: "a👍🏽b") == 5)
    #expect(caretLocation(0, in: "") == 0)
}
