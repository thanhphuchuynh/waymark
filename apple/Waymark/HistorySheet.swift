import AppKit
import SwiftUI
import WaymarkKit

/// A note's Version History (MacHistory): the versions by day, and the chosen one's text or
/// what changed from it to now. It shows only what the model holds, so a lock empties it.
struct HistorySheet: View {
    @Bindable var model: HistoryModel
    let title: String
    let browser: Browser
    @Environment(\.dismiss) private var dismiss
    /// A click on the list's empty part: the highlight goes back a moment later.
    @State private var blank = false
    @FocusState private var listFocused: Bool

    var body: some View {
        let days = versionDays(model.versions, now: .now, calendar: .current)
        VStack(spacing: 0) {
            HStack(spacing: 12) {
                Image(systemName: "clock.arrow.circlepath").foregroundStyle(.secondary).accessibilityHidden(true)
                VStack(alignment: .leading, spacing: 1) {
                    Text("Version History").font(.headline)
                    Text(subtitle).font(.caption).foregroundStyle(.secondary).lineLimit(1).truncationMode(.middle)
                }
                Spacer()
                Toggle("Highlight changes since this version", isOn: $model.highlight).toggleStyle(.checkbox)
            }
            .padding(.horizontal, 20).frame(height: 56)
            Divider()
            HStack(spacing: 0) {
                list(days).frame(width: 300)
                Divider()
                detail(days).frame(maxWidth: .infinity, maxHeight: .infinity)
            }
            Divider()
            HStack(spacing: 10) {
                Text("Restoring keeps today's text as a new version, so nothing is lost.")
                    .font(.callout).foregroundStyle(.secondary)
                Spacer()
                Button("Copy Text") {
                    NSPasteboard.general.clearContents()
                    NSPasteboard.general.setString(model.text, forType: .string)
                }
                .disabled(!model.isLoaded || model.error != nil)
                Button("Done") { dismiss() }.keyboardShortcut(.cancelAction)
                Button("Restore This Version") {
                    if let v = model.chosen?.version { Task { await browser.restoreVersion(v) } }
                }
                .buttonStyle(.borderedProminent)
                .disabled(!model.canRestore)
            }
            .padding(.horizontal, 20).frame(height: 60)
        }
        .frame(minWidth: 760, idealWidth: 1000, maxWidth: .infinity, minHeight: 480, idealHeight: 700, maxHeight: .infinity)
        .presentationSizing(.fitted)
        .defaultFocus($listFocused, true)
        // SwiftUI holds on to a closed sheet's item: a later lock must find nothing in it.
        .onDisappear { model.drop() }
    }

    private var subtitle: String {
        let name = title.isEmpty ? "Untitled" : title
        let n = model.versions.count
        if n == 0 { return name }
        return "\(name) · \(n)\(model.hasOlder ? "+" : "") version\(n == 1 && !model.hasOlder ? "" : "s")"
    }

    private func list(_ days: [(String, [NoteVersion])]) -> some View {
        List(selection: Binding(get: { blank ? nil : model.chosen?.version }, set: { id in
            if let v = model.versions.first(where: { $0.version == id }) { Task { await model.choose(v) } }
            else { blank = true; Task { blank = false } }
        })) {
            ForEach(days, id: \.0) { day, versions in
                Section(day) {
                    ForEach(versions, id: \.version) { v in row(v) }
                }
            }
            if model.hasOlder {
                Button("Show older versions") { Task { await model.showOlder() } }.buttonStyle(.link)
            }
        }
        .focused($listFocused)
        .accessibilityLabel("Versions")
    }

    private func row(_ v: NoteVersion) -> some View {
        HStack(alignment: .top, spacing: 10) {
            Group {
                if v.agent != nil { AgentMark() } else { Image(systemName: "person.fill").foregroundStyle(.secondary).accessibilityHidden(true) }
            }
            .frame(width: 22)
            VStack(alignment: .leading, spacing: 1) {
                HStack {
                    Text(time(v)).fontWeight(.semibold)
                    Spacer()
                    Text(versionSize(v, oldest: !model.hasOlder && v.version == model.versions.last?.version))
                        .font(.caption).foregroundStyle(.secondary)
                }
                Text(versionWho(v)).font(.callout).foregroundStyle(.secondary).lineLimit(1)
            }
        }
        .padding(.vertical, 3)
        .accessibilityElement(children: .combine)
    }

    private func time(_ v: NoteVersion) -> String {
        v.at.map { Date(timeIntervalSince1970: Double($0) / 1000).formatted(date: .omitted, time: .shortened) } ?? ""
    }

    @ViewBuilder private func detail(_ days: [(String, [NoteVersion])]) -> some View {
        if let error = model.error {
            Text(error).foregroundStyle(.secondary).textSelection(.enabled).padding(28)
        } else if let v = model.chosen, model.isLoaded {
            VStack(spacing: 0) {
                HStack(spacing: 10) {
                    let day = days.first { $0.1.contains { $0.version == v.version } }?.0 ?? ""
                    Text([[day, time(v)].filter { !$0.isEmpty }.joined(separator: " "), versionWho(v)].joined(separator: " · "))
                    Spacer()
                    if model.lines.contains(where: { $0.kind != .same }) {
                        let since = sinceLine(model.lines)
                        Text(since.added)
                        Text(since.removed)
                    }
                }
                .font(.callout).foregroundStyle(.secondary)
                .padding(.horizontal, 28).padding(.vertical, 12)
                Divider()
                ScrollView {
                    if model.highlight {
                        LazyVStack(alignment: .leading, spacing: 0) {
                            ForEach(Array(model.lines.enumerated()), id: \.offset) { _, line in DiffRow(line: line) }
                        }
                        .padding(.horizontal, 20).padding(.vertical, 16)
                    } else {
                        Text(model.text).font(.system(.body, design: .monospaced)).textSelection(.enabled)
                            .frame(maxWidth: .infinity, alignment: .leading)
                            .padding(.horizontal, 28).padding(.vertical, 16)
                    }
                }
                .id(v.version)   // another version starts at the top
            }
        } else if model.isListed && model.versions.isEmpty {
            Text("No versions yet").foregroundStyle(.secondary)
        } else {
            ProgressView()
        }
    }
}
