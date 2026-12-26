import SwiftUI
import WaymarkKit

/// The banner above a template's title.
struct TemplateBar: View {
    let browser: Browser
    let id: String

    var body: some View {
        // In a narrow column the button goes under the text.
        ViewThatFits(in: .horizontal) {
            HStack(alignment: .top, spacing: 10) { icon; text; button }
            VStack(alignment: .leading, spacing: 8) {
                HStack(alignment: .top, spacing: 10) { icon; text }
                button
            }
        }
        .padding(.horizontal, 12).padding(.vertical, 10)
        .background(Color(light: 0xeaf1fd, dark: 0x2a3a52), in: RoundedRectangle(cornerRadius: 8))
    }

    private var icon: some View {
        Image(systemName: "doc.text")
            .foregroundStyle(Color(light: 0x2f63d9, dark: 0x8fb4ff))
            .accessibilityHidden(true)
    }

    private var text: some View {
        Text("**This is a template.** New notes made from it copy its text, tags and status, and fill in `{{date}}`, `{{time}}`, `{{title}}` and `{{cursor}}`.")
            .font(.system(size: 12.5))
            // The ideal width is what `ViewThatFits` asks for: beside the button from here up.
            .frame(minWidth: 0, idealWidth: 240, maxWidth: .infinity, alignment: .leading)
            // VoiceOver would spell out the braces.
            .accessibilityLabel("This is a template. New notes made from it copy its text, tags and status, and fill in date, time, title and cursor.")
    }

    private var button: some View {
        Button("New Note from This") { Task { await browser.newNote(from: id, fromBanner: true) } }.fixedSize()
    }
}
