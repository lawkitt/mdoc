import SwiftUI
import UIKit

/// The Restore with mdoc sheet: the place the reply seems to come from,
/// for the user to confirm (#2032), then the reply restored with it, a
/// picker of Projects and Unfiled documents, and Copy, Share and Save.
struct RestoreExtensionView: View {
    let sheet: RestoreSheet
    let close: () -> Void

    @State private var share: ShareItems?

    var body: some View {
        NavigationStack {
            Group {
                switch sheet {
                case .ready(let model):
                    content(model)
                case .noText:
                    ContentUnavailableView(
                        "Nothing to restore",
                        systemImage: "text.badge.xmark",
                        description: Text("Share the AI's reply as text to restore it."))
                case .failed(let message):
                    notRestored(message)
                }
            }
            .navigationTitle("Restore with mdoc")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .confirmationAction) {
                    Button("Done", action: close)
                }
            }
        }
        .sheet(item: $share) { items in
            ActivityView(items: items.items)
        }
        // The app's theme, from the App Group (ADR 0099).
        .preferredColorScheme(Preferences.shared.theme.colorScheme)
    }

    @ViewBuilder
    private func content(_ model: RestoreViewModel) -> some View {
        VStack(spacing: 0) {
            if model.places.isEmpty {
                ContentUnavailableView(
                    "No documents yet",
                    systemImage: "folder",
                    description: Text(CoreError.noProject.errorDescription ?? ""))
            } else if let place = model.suggested {
                suggestion(model, place)
            } else {
                placePicker(model)
                Divider()
                if let result = model.result {
                    RestoredTextView(result: result)
                    Divider()
                    actions(model, result: result)
                } else if let message = model.errorMessage {
                    notRestored(message)
                }
            }
        }
    }

    private func notRestored(_ message: String) -> some View {
        ContentUnavailableView("Not restored", systemImage: "exclamationmark.triangle", description: Text(message))
    }

    /// The guessed place, before the one tap that restores with it: no
    /// name of the reply's shows yet, as nothing is restored.
    private func suggestion(_ model: RestoreViewModel, _ place: RestorePlace) -> some View {
        let isDocument = if case .document = place { true } else { false }
        return ScrollView {
            VStack(alignment: .leading, spacing: 24) {
                VStack(alignment: .leading, spacing: 8) {
                    Text("This text seems to come from")
                        .foregroundStyle(.secondary)
                    Label(model.places.name(of: place) ?? "", systemImage: isDocument ? "doc.text" : "folder")
                        .font(.title2.weight(.semibold))
                    Text(model.places.detail(of: place) ?? "")
                        .font(.subheadline)
                        .foregroundStyle(.secondary)
                }
                .accessibilityElement(children: .combine)
                .accessibilityIdentifier("restore-suggestion")
                VStack(spacing: 12) {
                    Button {
                        model.confirm()
                    } label: {
                        Text(isDocument ? "Restore with this document" : "Restore with this Project")
                            .frame(maxWidth: .infinity)
                    }
                    .primaryAction()
                    .accessibilityIdentifier("restore-confirm")
                    placeMenu(model) {
                        Text("Choose another place")
                            .frame(maxWidth: .infinity)
                            .bigButtonLabel(prominent: false)
                    }
                    .secondaryGlass()
                    .accessibilityIdentifier("restore-choose-place")
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding()
        }
    }

    /// Projects, then Unfiled documents (#1091, the maintainer's (a)), each
    /// with the line that tells it from another of its name.
    private func placeMenu(_ model: RestoreViewModel, @ViewBuilder label: () -> some View) -> some View {
        Menu {
            if !model.places.projects.isEmpty {
                Section("Projects") {
                    ForEach(model.places.projects) { item in
                        row(model, .project(item.id), name: item.name, systemImage: "folder")
                    }
                }
            }
            if !model.places.unfiled.isEmpty {
                Section("Unfiled") {
                    ForEach(model.places.unfiled) { item in
                        row(model, .document(item.id), name: item.title, systemImage: "doc.text")
                    }
                }
            }
        } label: {
            label()
        }
    }

    /// A toggle, not a `Picker`'s row, which drops the second line.
    private func row(
        _ model: RestoreViewModel, _ place: RestorePlace, name: String, systemImage: String
    ) -> some View {
        let detail = model.places.detail(of: place) ?? ""
        return Toggle(isOn: Binding(get: { model.selected == place }, set: { _ in model.select(place) })) {
            Text(name)
            Text(detail)
            Image(systemName: systemImage)
        }
        // Without it a menu's row reads as its name alone.
        .accessibilityLabel(Text(verbatim: "\(name), \(detail)"))
    }

    private func placePicker(_ model: RestoreViewModel) -> some View {
        VStack(alignment: .leading, spacing: 4) {
            placeMenu(model) {
                HStack {
                    Text(placeKind(model.selected))
                        .foregroundStyle(.secondary)
                    Text(model.selectedName ?? "")
                        .fontWeight(.semibold)
                    Image(systemName: "chevron.up.chevron.down")
                        .font(.caption)
                        .accessibilityHidden(true)
                }
            }
            .accessibilityLabel(Text("\(placeKind(model.selected)): \(model.selectedName ?? "")"))
            .accessibilityHint(Text("Restores the reply with another Project's or document's names."))
            .accessibilityIdentifier("restore-project-picker")
            if let result = model.result {
                RestoreSummary(result: result)
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding()
    }

    /// What the picker shows the place as: a Project, or an Unfiled document.
    private func placeKind(_ place: RestorePlace?) -> String {
        if case .document = place { String(localized: "Document") } else { String(localized: "Project") }
    }

    /// One row when the labels fit on one line each, else stacked.
    /// A Save that failed says why under them.
    private func actions(_ model: RestoreViewModel, result: RestoreResult) -> some View {
        VStack(spacing: 8) {
            ViewThatFits(in: .horizontal) {
                HStack(spacing: 12) { buttons(model, result: result) }
                VStack(spacing: 12) { buttons(model, result: result) }
            }
            .secondaryAction()
            .labelStyle(.titleAndIcon)
            .lineLimit(1)
            if let message = model.errorMessage {
                Text(message)
                    .font(.footnote)
                    .foregroundStyle(.red)
                    .frame(maxWidth: .infinity, alignment: .leading)
            }
        }
        .padding()
    }

    @ViewBuilder
    private func buttons(_ model: RestoreViewModel, result: RestoreResult) -> some View {
        // Copy is what most replies need (back into the chat or a document),
        // so it is the one prominent button.
        Button {
            model.copy()
        } label: {
            Label(model.copied ? "Copied" : "Copy", systemImage: model.copied ? "checkmark" : "doc.on.doc")
                .frame(maxWidth: .infinity)
        }
        .primaryAction()
        Button {
            share = ShareItems(items: [result.text])
        } label: {
            Label("Share", systemImage: "square.and.arrow.up")
                .frame(maxWidth: .infinity)
        }
        // Keeps the reply, in alias form, for the app to list restored.
        Button {
            model.save()
        } label: {
            Label(model.saved == nil ? "Save" : "Saved", systemImage: model.saved == nil ? "tray.and.arrow.down" : "checkmark")
                .frame(maxWidth: .infinity)
        }
        .disabled(model.saved != nil)
        .accessibilityHint(Text("Keeps the reply in mdoc with \(model.selectedName ?? "")."))
        .accessibilityIdentifier("restore-save")
    }
}

