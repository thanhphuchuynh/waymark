#if os(macOS)
import AppKit
#endif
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

// Who is asked first can still be slowest: the gate holds the older ask's answer back.
@MainActor @Test func templatesTheLastAskIsTheOneShown() async throws {
    let b = Browser(library: await openLibrary())
    let (gate, open) = AsyncStream.makeStream(of: Void.self)
    var shown: [String] = []
    let slow = Task { @MainActor in
        await b.make("blank") { for await _ in gate {}; return "older" } show: { shown.append($0) }
    }
    await Task.yield()
    _ = await b.make("today") { "newer" } show: { shown.append($0) }
    open.finish()
    #expect(await slow.value == nil)   // overtaken: nothing to show
    #expect(shown == ["newer"])
}

@MainActor @Test func templatesTwoQuickPressesMakeOneNote() async throws {
    let lib = await openLibrary(); let b = Browser(library: lib)
    let t = try await template(b, "T", "x")
    for press in [{ _ = await b.newNote(from: t) }, { await b.createNote() }] as [@MainActor () async -> Void] {
        await lib.refresh()
        let before = lib.allNotes.count
        let both = [Task { @MainActor in await press() }, Task { @MainActor in await press() }]
        for p in both { await p.value }
        await lib.refresh()
        #expect(lib.allNotes.count == before + 1)
        // And the next press, once it is done, makes another.
        await press()
        await lib.refresh()
        #expect(lib.allNotes.count == before + 2)
    }
}

// The notebook of the open note is no choice: only the one picked in the sidebar is.
@MainActor @Test func templatesAPersonalNoteStaysOutOfTheOpenNotesNotebook() async throws {
    let lib = await openLibrary(); let b = Browser(library: lib)
    await lib.createNotebook(name: "Work", parent: nil)
    await lib.createNotebook(name: "Diary", parent: nil, personal: true)
    func book(_ name: String) throws -> String { try #require(lib.notebooks.first { $0.name == name }).id }
    await b.select(.notebook(try book("Diary")))
    let t = try await template(b, "Mine")
    await b.select(.notebook(try book("Work")))
    await b.createNote()
    await b.select(.allNotes)
    let new = try #require(await b.newNote(from: t))
    #expect(try meta(lib, new).notebookId == book("Diary"))
}

@MainActor @Test func templatesMenuNumbersTheFirstNineByTitle() async throws {
    let lib = await openLibrary(); let b = Browser(library: lib)
    #expect(lib.templateEntries.isEmpty)
    var ids: [String] = []
    for t in ["j", "i", "h", "g", "f", "e", "d", "c", "B", ""] { ids.append(try await template(b, t)) }
    await lib.refresh()
    var e = lib.templateEntries
    #expect(e.map(\.title) == ["B", "c", "d", "e", "f", "g", "h", "i", "j", "Untitled"])
    #expect(e.map(\.number) == [1, 2, 3, 4, 5, 6, 7, 8, 9, nil])
    await b.setTitle("a", for: ids[0])   // "j"
    await lib.refresh()
    e = lib.templateEntries
    #expect(e.first == TemplateEntry(id: ids[0], title: "a", number: 1))
}

@MainActor @Test func templatesDailyChoicesSayWhenTheTemplateIsGone() async throws {
    let lib = await openLibrary(); let b = Browser(library: lib)
    let blank = DailyChoice(id: nil, title: "Blank")
    #expect(lib.dailyTemplateChoices == [blank])
    let t = try await template(b, "Day")
    await lib.setDailyTemplate(t)
    #expect(lib.dailyTemplateChoices == [blank, DailyChoice(id: t, title: "Day")])
    await b.trash()
    #expect(lib.dailyTemplateChoices == [blank, DailyChoice(id: t, title: "Blank (template missing)")])
}

@Test func templatesCountsAndTexts() {
    #expect(listSubtitle(0, in: .templates) == "0 templates")
    #expect(listSubtitle(1, in: .templates) == "1 template")
    #expect(listSubtitle(4, in: .templates) == "4 templates")
    #expect(listSubtitle(1, in: .allNotes) == "1 note" && listSubtitle(2, in: .inbox) == "2 notes")
    #expect(SidebarItem.templates.emptyText?.title == "No templates")
    #expect(SidebarItem.templates.emptyText?.message == "Make any note a template from Note › Make Template")
    #expect(SidebarItem.inbox.emptyText == nil)
    #expect(deleteNotebookMessage(notes: 1) == "Its 1 note moves to Trash.")
    #expect(deleteNotebookMessage(notes: 2) == "Its 2 notes move to Trash, including those in notebooks inside it.")
}

// The dialog counts templates, also when the notebook holds nothing else.
@MainActor @Test func templatesCountInTheDeleteDialog() async throws {
    let lib = await openLibrary(); let b = Browser(library: lib)
    await lib.createNotebook(name: "Work", parent: nil)
    let book = try #require(lib.notebooks.first).id
    await b.select(.notebook(book))
    _ = try await template(b, "T")
    await lib.refresh()
    #expect(noteCount(in: book, books: lib.notebooks, notes: lib.allNotes) == 1)
    await b.select(.notebook(book))
    await b.createNote()
    await lib.refresh()
    #expect(noteCount(in: book, books: lib.notebooks, notes: lib.allNotes) == 2)
}

// A click on another note while the new one is still being made: the click wins, and the new
// note's title doesn't take the keyboard whenever it is chosen later.
@MainActor @Test func templatesANoteChosenMeanwhileStays() async throws {
    let lib = await openLibrary(); let b = Browser(library: lib)
    let t = try await template(b, "T", "x {{cursor}}")
    await b.createNote(); let other = try #require(b.selectedNoteId)
    await b.select(.allNotes)
    for op in [{ await lib.newNote(from: t, in: nil) }, { await lib.todaysNote(in: nil) }] as [@MainActor () async -> String?] {
        await b.selectNote(t)
        // The note is made, and its answer held back until another note has been chosen.
        let (gate, open) = AsyncStream.makeStream(of: Void.self)
        let (made, tell) = AsyncStream.makeStream(of: String.self)
        let asked = Task { @MainActor in
            await b.make("entry") {
                let id = await op()
                tell.yield(id ?? "")
                for await _ in gate {}
                return id
            }
        }
        var answers = made.makeAsyncIterator()
        let id = try #require(await answers.next())
        #expect(lib.carets[id] != nil)
        await b.selectNote(other)
        open.finish()
        #expect(await asked.value == nil)
        #expect(b.selectedNoteId == other)
        #expect(lib.carets[id] == nil && !lib.titleFocus.contains(id))
    }
}

// What a person asked for says why it failed; a sync round has its own status.
@MainActor @Test func templatesAFailedActionSaysWhy() async throws {
    let lib = await openLibrary(); let b = Browser(library: lib)
    let t = try await template(b, "T")
    await lib.syncNow()
    #expect(lib.lastError != nil && lib.actionError == nil)
    await b.trash()
    await b.selectNote(t)
    await b.setTemplate(false)   // the core refuses it in the Trash
    let why = try #require(lib.actionError)
    #expect(why.first?.isUppercase == true && !why.contains("("))
    lib.actionError = nil
    await lib.renameNotebook(id: "nope", name: "x")
    #expect(lib.actionError != nil)
    lib.actionError = nil
    #expect(await b.newNote(from: "nope") == nil)
    #expect(lib.actionError != nil)
}

// A row's menu acts on its own note, also when another is chosen while the vault is busy.
@MainActor @Test func templatesARowActionKeepsToItsNote() async throws {
    let lib = await openLibrary(); let b = Browser(library: lib)
    await b.createNote(); let a = try #require(b.selectedNoteId)
    await b.createNote(); let c = try #require(b.selectedNoteId)
    await lib.refresh()
    let acts: [@MainActor () async -> Void] = [
        { await b.setTemplate(true, for: a) }, { await b.setPinned(true, for: a) },
        { await b.trash(a) }, { await b.restore(a) },
    ]
    let done: [(NoteMeta) -> Bool] = [{ $0.template }, { $0.pinned }, { $0.trashed }, { !$0.trashed }]
    for (act, isDone) in zip(acts, done) {
        await b.selectNote(nil)
        let free = DispatchSemaphore(value: 0)
        let busy = Task { try await lib.run { _ in free.wait() } }
        let acting = Task { @MainActor in await act() }
        let choosing = Task { @MainActor in await b.selectNote(c) }
        try await Task.sleep(for: .milliseconds(50))
        free.signal()
        await acting.value; await choosing.value; try await busy.value
        await lib.refresh()
        let (one, other) = (try meta(lib, a), try meta(lib, c))
        #expect(isDone(one))
        #expect(!other.template && !other.pinned && !other.trashed)
        #expect(b.selectedNoteId == c)
    }
    // The chosen note itself, sent to the Trash, is put away.
    await b.trash(c)
    #expect(b.selectedNoteId == nil)
}

#if os(macOS)
// Undo and redo in the title field, and the typing after them: what it shows is what's saved.
// A search field of the same window shares the field editor: its undo isn't the title's.
@MainActor @Test func templatesAnUndoneTitleIsSavedAsShown() async throws {
    let lib = await openLibrary(); let b = Browser(library: lib)
    await b.createNote(); let id = try #require(b.selectedNoteId)
    let window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 200, height: 80), styleMask: [.titled], backing: .buffered, defer: true)
    let title = NSTextField(frame: NSRect(x: 0, y: 0, width: 200, height: 30))
    title.placeholderString = titlePlaceholder
    let search = NSSearchField(frame: NSRect(x: 0, y: 40, width: 200, height: 30))
    let content = NSView()
    content.addSubview(title); content.addSubview(search)
    window.contentView = content

    func type(_ words: String, into field: NSTextField) throws -> NSTextView {
        #expect(window.makeFirstResponder(field))
        let editor = try #require(field.currentEditor() as? NSTextView)
        editor.allowsUndo = true
        editor.insertText(words, replacementRange: editor.selectedRange())
        editor.breakUndoCoalescing()
        return editor
    }
    let editor = try type("Typed", into: title)
    let undo = try #require(editor.undoManager)
    nonisolated(unsafe) var heard: [Notification] = []
    let watch = [Notification.Name.NSUndoManagerDidUndoChange, .NSUndoManagerDidRedoChange].map {
        NotificationCenter.default.addObserver(forName: $0, object: undo, queue: nil) { heard.append($0) }
    }
    defer { watch.forEach(NotificationCenter.default.removeObserver) }
    for (step, shown) in [({ undo.undo() }, ""), ({ undo.redo() }, "Typed")] {
        heard = []
        step()
        let n = try #require(heard.last)
        let text = try #require(titleFieldText(after: n, in: editor, undone: false))
        #expect(text == shown)
        b.queueTitle(text, for: id)
        await b.flush(); await lib.refresh()
        #expect(try meta(lib, id).title == shown)
    }
    let undid = try #require(heard.last)
    #expect(titleFieldText(after: Notification(name: undid.name, object: UndoManager()), in: editor, undone: false) == nil)
    // Typing is the binding's to save, except after an undo, when it may not notice.
    let typed = Notification(name: NSText.didChangeNotification, object: editor)
    #expect(titleFieldText(after: typed, in: editor, undone: false) == nil)
    #expect(titleFieldText(after: typed, in: editor, undone: true) == "Typed")
    #expect(titleFieldText(after: Notification(name: typed.name, object: NSTextView()), in: editor, undone: true) == nil)

    let other = try type("find me", into: search)
    for name in [undid.name, typed.name] {
        let n = Notification(name: name, object: name == typed.name ? other : other.undoManager)
        #expect(titleFieldText(after: n, in: other, undone: true) == nil)
    }
}
#endif

// A title that can't be saved is said once, not at every letter.
@MainActor @Test func templatesAnUnsavableTitleIsSaidOnce() async throws {
    let lib = await openLibrary(); let b = Browser(library: lib)
    await b.createNote(); let id = try #require(b.selectedNoteId)
    await b.trash(); await lib.emptyTrash()
    lib.actionError = nil
    b.queueTitle("a", for: id); await b.flush()
    #expect(lib.actionError == "That note is no longer here.")
    lib.actionError = nil
    b.queueTitle("ab", for: id); b.queueTitle("abc", for: id); await b.flush()
    #expect(lib.actionError == nil)
}

@MainActor @Test func templatesADeletedNotebookLeavesAllNotes() async throws {
    let lib = await openLibrary(); let b = Browser(library: lib)
    await lib.createNotebook(name: "Work", parent: nil)
    let book = try #require(lib.notebooks.first).id
    await b.select(.notebook(book))
    await lib.deleteNotebook(id: book)
    #expect(b.selection == .allNotes)
    #expect(describe(WaymarkError.NotFound(message: "notebook 0@1")) == "That notebook is no longer here.")
    #expect(describe(WaymarkError.Invalid(message: "unknown notebook 0@1")) == "That notebook is no longer here.")
}

@MainActor @Test func templatesNotesAreMadeOnceTheVaultIsOpen() async throws {
    let lib = Library(defaults: UserDefaults(suiteName: "waymark-test-\(UUID().uuidString)")!)
    #expect(!lib.canMakeNotes)
    await lib.open(dataDir: tempVault(), keychain: false)
    #expect(lib.canMakeNotes)
}

@MainActor @Test func templatesSearchingAllNotebooksSpeaksOfNotes() async throws {
    let lib = await openLibrary(); let b = Browser(library: lib)
    await b.select(.templates); await b.setQuery("zz")
    #expect(listSubtitle(2, in: b.listed) == "2 templates")
    #expect(b.noMatchTitle(in: "Templates") == "No templates match “zz”")
    await b.searchEverywhere()
    #expect(listSubtitle(2, in: b.listed) == "2 notes")
    #expect(b.noMatchTitle(in: "Templates") == "No notes match “zz”")
    await b.setQuery("")
    #expect(listSubtitle(2, in: b.listed) == "2 templates")
    await b.select(.inbox); b.searchAll = false; await b.setQuery("zz")
    #expect(b.noMatchTitle(in: "Inbox") == "No notes in Inbox match “zz”")
}

/// Work and the Personal Diary, each with a template; returns their ids.
@MainActor private func workAndDiary(_ lib: Library, _ b: Browser) async throws -> (work: String, diary: String, mine: String, ours: String) {
    await lib.createNotebook(name: "Work", parent: nil)
    await lib.createNotebook(name: "Diary", parent: nil, personal: true)
    let work = try #require(lib.notebooks.first { $0.name == "Work" }).id
    let diary = try #require(lib.notebooks.first { $0.name == "Diary" }).id
    await b.select(.notebook(diary))
    let mine = try await template(b, "Mine")
    await b.select(.notebook(work))
    let ours = try await template(b, "Ours")
    return (work, diary, mine, ours)
}

// The banner is on a note's page, where the list under it can't be seen.
@MainActor @Test func templatesTheBannerKeepsAPersonalNoteOutOfAWorkList() async throws {
    let lib = await openLibrary(); let b = Browser(library: lib)
    let v = try await workAndDiary(lib, b)
    func book(_ template: String, in list: SidebarItem, banner: Bool) async throws -> String? {
        await b.select(list)
        let id = try #require(await b.newNote(from: template, fromBanner: banner))
        #expect(b.selectedNoteId == id)
        return try meta(lib, id).notebookId
    }
    #expect(try await book(v.mine, in: .notebook(v.work), banner: true) == v.diary)
    // A Personal list open is a choice, and so is any list in the menu.
    await lib.createNotebook(name: "Home", parent: nil, personal: true)
    let home = try #require(lib.notebooks.first { $0.name == "Home" }).id
    #expect(try await book(v.mine, in: .notebook(home), banner: true) == home)
    #expect(try await book(v.mine, in: .notebook(v.work), banner: false) == v.work)
    #expect(try await book(v.ours, in: .notebook(v.work), banner: true) == v.work)
    #expect(try await book(v.mine, in: .templates, banner: true) == v.diary)
    // A notebook inside a Personal one is Personal too.
    await lib.createNotebook(name: "Dreams", parent: v.diary)
    let dreams = try #require(lib.notebooks.first { $0.name == "Diary" }?.children.first).id
    await b.select(.notebook(dreams))
    let inner = try await template(b, "Inner")
    #expect(try await book(inner, in: .notebook(v.work), banner: true) == dreams)
    // One not received yet may be Personal.
    #expect(b.isPersonal("0@9") && b.isPersonal(dreams) && !b.isPersonal(v.work) && !b.isPersonal(nil))
}
