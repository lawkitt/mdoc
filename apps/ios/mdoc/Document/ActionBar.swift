import MdocFFI
import SwiftUI
import UIKit

/// The primary action, as on desktop: Recognize, Find names, running with
/// Cancel, Replace N, then Share, Copy and Paste (a reply).
struct ActionBar: View {
    @Bindable var model: DocumentViewModel
    @Environment(\.preferences) private var preferences
    @Environment(\.dynamicTypeSize) private var dynamicTypeSize

    var body: some View {
        if model.barActsOnReply {
            replyButtons
        } else {
            documentButtons
        }
    }

    @ViewBuilder
    private var documentButtons: some View {
        switch model.primaryAction {
        case .recognize(let resume):
            primary(resume ? "Resume recognition" : "Recognize text", systemImage: "text.viewfinder") {
                Task { await model.recognize() }
            }
        case .finishImport:
            primary("Finish import", systemImage: "doc.badge.arrow.up") {
                Task { await model.recognize() }
            }
        case .findNames:
            primary("Find names", systemImage: "text.magnifyingglass") {
                Task { await model.findNames() }
            }
        case .running(let kind, let progress):
            HStack(spacing: 12) {
                Group {
                    // The core reports stages; a fraction only when it knows one.
                    if let fraction = progress?.fraction {
                        ProgressView(value: fraction) {
                            Text(Self.progressLabel(kind, progress))
                                .font(.footnote)
                        }
                    } else {
                        HStack(spacing: 8) {
                            ProgressView()
                            Text(Self.progressLabel(kind, progress))
                                .font(.footnote)
                            Spacer(minLength: 0)
                        }
                        .accessibilityElement(children: .combine)
                    }
                }
                .accessibilityIdentifier("job-progress")
                Button("Cancel", role: .cancel) {
                    model.cancelJob()
                }
                .secondaryAction()
            }
        case .waiting:
            Text("Waiting for another document to finish.")
                .font(.footnote)
                .foregroundStyle(.secondary)
                .frame(maxWidth: .infinity)
        case .replaceAll(let count):
            layout {
                Button {
                    model.beginReview()
                } label: {
                    Label("Review", systemImage: "list.bullet.rectangle")
                        .frame(maxWidth: .infinity)
                }
                .secondaryAction()
                primary("Replace \(count)", systemImage: "eye.slash") {
                    model.replaceAllPending()
                }
                .accessibilityLabel(Text("Replace all \(count) proposals"))
                .accessibilityHint(Text("Each gets its alias. You can still keep any of them."))
            }
        case .review(let count):
            primary(LocalizedStringKey(Self.review(count)), systemImage: "list.bullet.rectangle") {
                model.beginReview()
            }
        case .handOff:
            if let refusal = model.handOffRefusal {
                refused(refusal)
            } else {
                handOff
            }
        }
    }

    /// Every name decided: Share, Copy and Paste.
    private var handOff: some View {
        VStack(spacing: Space.xs) {
            HStack(alignment: .center, spacing: Space.xs) {
                if !model.snapshot.candidates.isEmpty {
                    AllReviewedLine(candidates: model.snapshot.candidates)
                } else {
                    Spacer(minLength: 0)
                }
                typeReply
            }
            handOffButtons
        }
    }

    /// Every name decided, but the Vault refuses the text as saved: a
    /// known name written out, changed since its review, excluded from AI.
    /// Why, and its step in Share's place; Type a reply and Paste still
    /// restore a reply (#1209).
    private func refused(_ refusal: HandOffRefusal) -> some View {
        // At accessibility sizes the whole text pushes the step off the
        // screen, and Show document says it again.
        let short = if case .showDamaged = model.step(for: refusal) { dynamicTypeSize.isAccessibilitySize } else { false }
        return VStack(spacing: Space.xs) {
            ActionNote(
                text: short ? "\(refusal.reason)." : "\(refusal.reason). \(refusal.detail)",
                identifier: "hand-off-refusal")
            HStack {
                Spacer(minLength: 0)
                typeReply
            }
            layout {
                if let step = model.step(for: refusal) {
                    primary(LocalizedStringKey(step.title), systemImage: step.systemImage) {
                        model.take(step)
                    }
                }
                pasteReply(accessibilityLabel: "Paste reply")
            }
        }
    }

    /// On the Reply pane the bar acts on the reply (ADR 0087), also in
    /// place of Review and Replace N where the reply covers the text
    /// (ADR 0111). Short labels keep three buttons in one row on a phone;
    /// VoiceOver says what each acts on.
    private var replyButtons: some View {
        VStack(alignment: .trailing, spacing: Space.xs) {
            typeReply
            replyButtonRow
        }
    }

    private var replyButtonRow: some View {
        layout {
            Button {
                model.shareReply()
            } label: {
                Label("Share", systemImage: "square.and.arrow.up")
                    .frame(maxWidth: .infinity)
            }
            .primaryAction()
            .accessibilityLabel(Text("Share reply"))
            .accessibilityIdentifier("share-reply")
            Button {
                model.copyReply { RestoredPasteboard.copy($0) }
            } label: {
                Label("Copy", systemImage: "doc.on.doc")
                    .frame(maxWidth: .infinity)
            }
            .secondaryAction()
            .accessibilityLabel(Text("Copy reply"))
            .accessibilityIdentifier("copy-reply")
            pasteReply(accessibilityLabel: "Paste another reply")
        }
    }

    /// Share, Copy and Paste once every name is decided; with the AI
    /// connector preview, Ask AI in Share's place, and Share a long press
    /// away (#1164).
    private var handOffButtons: some View {
            layout {
                if preferences.aiConnectorPreview {
                    askAI
                } else {
                    share
                }
                Button {
                    model.copyForAI { UIPasteboard.general.string = $0 }
                } label: {
                    Label("Copy", systemImage: "doc.on.doc")
                        .frame(maxWidth: .infinity)
                }
                .secondaryAction()
                .accessibilityHint(Text("Copies the text for an AI app, with the note about aliases."))
                .accessibilityIdentifier("copy-for-ai")
                pasteReply(accessibilityLabel: "Paste reply")
            }
    }

    /// Ask AI: the text to an AI app through the share sheet; back in
    /// mdoc, "Paste reply?" offers to restore its answer.
    private var askAI: some View {
        Button {
            model.askAI()
        } label: {
            Label("Ask AI", systemImage: "sparkles")
                .frame(maxWidth: .infinity)
        }
        .primaryAction()
        .contextMenu {
            Button {
                model.share(asFile: false)
            } label: {
                Label("Share", systemImage: "square.and.arrow.up")
            }
            Button {
                model.share(asFile: true)
            } label: {
                Label("Share as Markdown file", systemImage: "doc")
            }
        }
        .accessibilityHint(Text("Shares the text, names replaced, with an AI app. Back in mdoc, paste its answer."))
        .accessibilityAction(named: Text("Share")) {
            model.share(asFile: false)
        }
        .accessibilityAction(named: Text("Share as Markdown file")) {
            model.share(asFile: true)
        }
        .accessibilityIdentifier("ask-ai")
    }

    /// One tap shares the text; the file is a long press away.
    private var share: some View {
        Button {
            model.share(asFile: false)
        } label: {
            Label("Share", systemImage: "square.and.arrow.up")
                .frame(maxWidth: .infinity)
        }
        .primaryAction()
        .contextMenu {
            Button {
                model.share(asFile: true)
            } label: {
                Label("Share as Markdown file", systemImage: "doc")
            }
        }
        .accessibilityAction(named: Text("Share as Markdown file")) {
            model.share(asFile: true)
        }
        .accessibilityIdentifier("primary-action")
    }

    /// Type a reply: small, above Paste, for a reply that is not on the
    /// clipboard or needs editing first; Paste stays the way in.
    private var typeReply: some View {
        Button("Type a reply") {
            model.showsReplySheet = true
        }
        .font(Typography.caption)
        .textAction()
        .frame(minHeight: Size.target)
        .dynamicTypeSize(...DynamicTypeSize.accessibility2)
        .accessibilityIdentifier("type-reply")
    }

    /// Paste: one tap restores the reply on the clipboard. HTML first, so
    /// a table copied from the ChatGPT app stays one.
    private func pasteReply(accessibilityLabel: LocalizedStringKey) -> some View {
        PasteControl(look: .bar, types: [.html, .plainText]) { providers in
            Task { @MainActor in
                if let text = await PastedReply.text(from: providers) { model.restore(reply: text) }
            }
        }
        .accessibilityLabel(Text(accessibilityLabel))
        .accessibilityIdentifier("paste-reply")
    }

    /// The buttons side by side when every label fits on one line, stacked
    /// otherwise: a label never wraps inside its button (ADR 0087). Like the
    /// system's own bars, the bar's text stops growing at the second
    /// accessibility size, where the primary button keeps a row and the
    /// others share one, so the text keeps most of the screen; a long press
    /// shows a label in the large content viewer.
    private func layout<Content: View>(@ViewBuilder _ content: () -> Content) -> some View {
        ButtonRow {
            Group { content() }
                .accessibilityShowsLargeContentViewer()
        }
        .lineLimit(1)
        .dynamicTypeSize(...DynamicTypeSize.accessibility2)
    }

    private func primary(_ title: LocalizedStringKey, systemImage: String, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Label(title, systemImage: systemImage)
                .frame(maxWidth: .infinity)
        }
        .primaryAction()
        .accessibilityIdentifier("primary-action")
    }

    /// Names whose question is all that is left, in the desktop's words.
    static func review(_ names: Int) -> String {
        names == 1 ? String(localized: "Review 1 name") : String(localized: "Review \(names) names")
    }

    static func progressLabel(_ kind: JobKind, _ progress: JobUpdate?) -> String {
        if let page = progress?.page, let count = progress?.pageCount, count > 0 {
            return String(localized: "Recognizing page \(min(page + 1, count)) of \(count)")
        }
        switch progress?.stage {
        case .reading: return String(localized: "Reading the file")
        case .converting: return String(localized: "Converting")
        case .recognizing: return String(localized: "Recognizing text")
        case .scanning:
            guard let seconds = progress?.secondsLeft else { return String(localized: "Finding names") }
            return String(localized: "Finding names · \(ScanTime.left(seconds: seconds))")
        case .coolingDown: return String(localized: "Paused to cool down")
        case nil:
            switch kind {
            case .recognize: return String(localized: "Reading the file")
            case .scan: return String(localized: "Finding names")
            case .install: return String(localized: "Installing")
            }
        }
    }
}

/// A footnote where Find names would be, or above it.
struct ActionNote: View {
    let text: String
    let identifier: String

    var body: some View {
        Label(text, systemImage: "info.circle")
            .font(.footnote)
            .foregroundStyle(.secondary)
            .frame(maxWidth: .infinity, alignment: .leading)
            .fixedSize(horizontal: false, vertical: true)
            .accessibilityElement(children: .combine)
            .accessibilityIdentifier(identifier)
    }
}

/// What a document the rules alone marked says above Find names, after Not
/// now on the name finder's download (#1153). It names what the rules mark,
/// whether or not they found any.
enum RulesOnly {
    static let note = String(
        localized: "Only email addresses, links and ID numbers are marked. Names need the name finder: Find names downloads it.")
}

/// Below the detector floor, where Find names would be (ADR 0088).
struct BelowFloorNote: View {
    let reason: FloorReason?

    var body: some View {
        ActionNote(text: BelowFloor.note(reason), identifier: "below-floor-note")
    }
}
