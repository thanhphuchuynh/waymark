import SwiftUI

struct EditorSettings: View {
    @AppStorage("editorFontSize") private var fontSize = 17.0
    @AppStorage("spellcheck") private var spellcheck = true
    var body: some View {
        Form {
            Stepper("Font size: \(Int(fontSize)) pt", value: $fontSize, in: 12...24)
            Toggle("Check spelling while typing", isOn: $spellcheck)
        }
        .navigationTitle("Editor")
    }
}
