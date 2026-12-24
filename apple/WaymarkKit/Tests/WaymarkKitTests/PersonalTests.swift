import Testing
@testable import WaymarkKit

@MainActor @Test func splitsPersonalAndWorkNotebooks() async throws {
    let lib = await openLibrary()
    let (home, work, health) = try await lib.run { s in
        let home = try s.createNotebook(name: "Home", parent: nil)
        _ = try s.createNotebook(name: "Bills", parent: home)
        let work = try s.createNotebook(name: "Work", parent: nil)
        let health = try s.createNotebook(name: "Health", parent: work)
        return (home, work, health)
    }
    await lib.setNotebookPersonal(home, true)
    await lib.setNotebookPersonal(health, true)   // personal, inside a work notebook
    let personal = personalNotebooks(lib.notebooks), rest = workNotebooks(lib.notebooks)
    #expect(Set(personal.map(\.id)) == [home, health])
    #expect(personal.first { $0.id == home }?.children.map(\.name) == ["Bills"])
    #expect(rest.map(\.id) == [work] && rest[0].children.isEmpty)
}

@MainActor @Test func agentsSettingRoundTrips() async throws {
    let dir = tempVault()
    let lib = await openLibrary(dir)
    #expect(!lib.agentsSeePersonal)
    await lib.setAgentsSeePersonal(true)
    #expect(lib.agentsSeePersonal)
    lib.shutdown()
    try await lib.reopen(options: SessionOptions(agentEndpoint: false, autoSync: false, deviceName: nil))
    #expect(lib.agentsSeePersonal)
}

@MainActor @Test func newPersonalNotebookIsInThePersonalSection() async throws {
    let lib = await openLibrary()
    await lib.createNotebook(name: "Health", parent: nil, personal: true)
    #expect(personalNotebooks(lib.notebooks).map(\.name) == ["Health"])
    #expect(workNotebooks(lib.notebooks).isEmpty)
}
