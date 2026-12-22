import MdocFFI
import SwiftUI

/// The card under review (ADR 0098), in two parts (#1070). The name part
/// swipes in the strip (`ReviewPager`): the category icon, the name (tap to
/// scroll back to it), its state and a mentions chip when the identity has
/// more than one. The controls part stays put under the strip, for the
/// card under review: the category, alias and scope chips (the alias
/// chip's menu: Rename…, Adjust Words, Same as…, New alias) and a merge
/// hint while the core sees one.
struct ReviewCard: View {
    enum Part {
        /// The swiping card: its icon, name, state and mentions chip.
        case name
        /// The fixed row under the strip: the chips, the rename field and
        /// the merge hint.
        case controls
    }

    @Bindable var model: DocumentViewModel
    let candidate: Candidate
    var part = Part.name
    /// False for a neighbor peeking in beside the card under review
    /// (`ReviewPager`): drawn the same, but its controls take no taps, keys
    /// or focus, and carry no test identifiers.
    var isCurrent = true

    @Environment(\.dynamicTypeSize) private var dynamicTypeSize
    @State private var renaming = false
    @State private var draft = ""
    @State private var renameProblem: DocumentViewModel.RenameOutcome?
    @State private var showsSameAsList = false
    @FocusState private var aliasFocused: Bool

    private var identity: Identity? { model.snapshot.identities.first { $0.id == candidate.identityID } }

    var body: some View {
        switch part {
        case .name:
            header
                .frame(maxWidth: .infinity, alignment: .leading)
                .card(padding: Space.s)
                .accessibilityElement(children: .contain)
                .accessibilityIdentifier(id("review-card"))
                .disabled(!isCurrent)
        case .controls:
            // Its own view per card (`.id` where it's placed), so a rename
            // begun on one card ends when another takes its place.
            VStack(alignment: .leading, spacing: Space.xs) {
                if let doubt = candidate.doubt {
                    question(doubt)
                } else if renaming {
                    renameField
                } else {
                    chips
                }
                if let hint = model.mergeHint(for: candidate), !renaming, candidate.doubt == nil {
                    hintLine(hint)
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .sheet(isPresented: $showsSameAsList) {
                SameAsPicker(
                    source: candidate.shownName, targets: model.sameAsTargets(for: candidate),
                    categoryLabel: candidate.category.label) { model.sameAs($0) }
            }
            .accessibilityElement(children: .contain)
            .accessibilityIdentifier("review-controls")
        }
    }

    /// A test identifier, on the card under review only: XCUITest also
    /// lists the neighbors, which VoiceOver doesn't.
    private func id(_ identifier: String) -> String {
        isCurrent ? identifier : ""
    }

    // MARK: Line 1

    /// One height whether the name takes one line or two and whether or not
    /// the mentions chip shows: a hidden chip and two hidden lines of the
    /// name's font, no wider than nothing, hold the row at the taller of
    /// them at every text size, so the compact bar (and the text above it)
    /// keeps its height from card to card (ADR 0098, 0114). A one-line name
    /// sits in the middle.
    private var header: some View {
        ZStack(alignment: .leading) {
            Chip(Text(verbatim: "1 of 2"), systemImage: "arrow.down")
                .fixedSize()
                .frame(width: 0)
                .hidden()
            Self.title("1\n2")
                .fixedSize()
                .frame(width: 0)
                .hidden()
            headerRow
        }
    }

    /// The name: wrapped at words without hyphens, two lines at most, the
    /// second ending in "…" when it needs more (ADR 0114).
    private static func title(_ text: String) -> UnhyphenatedText {
        UnhyphenatedText(text, style: .headline, weight: .semibold, lines: 2)
    }

    private var headerRow: some View {
        HStack(spacing: Space.xs) {
            Image(systemName: candidate.category.symbol)
                .foregroundStyle(candidate.category.color)
                .accessibilityHidden(true)
            Button {
                model.revealReviewed()
            } label: {
                Self.title(candidate.shownName)
            }
            .buttonStyle(.plain)
            .accessibilityLabel(Text(verbatim: candidate.shownName))
            .accessibilityHint(Text("Scrolls the text to it."))
            Spacer(minLength: 0)
            stateBadge
            let mentions = model.mentionPosition(of: candidate)
            if mentions.count > 1 {
                Button {
                    model.nextMention()
                } label: {
                    Chip(Text("\(mentions.index) of \(mentions.count)"), systemImage: "arrow.down")
                }
                .buttonStyle(.plain)
                .accessibilityLabel(Text("Mention \(mentions.index) of \(mentions.count)"))
                .accessibilityHint(Text("Scrolls to this name's next mention."))
                .accessibilityIdentifier(id("review-mentions"))
            }
        }
    }

    /// Replaced or kept, in the mention rows' round marks; nothing while
    /// proposed.
    @ViewBuilder
    private var stateBadge: some View {
        if candidate.state != .proposed {
            StateMark(state: candidate.state, tint: candidate.category.color)
                .accessibilityLabel(Text(ReviewDetails.stateName(candidate.state)))
        }
    }

    // MARK: Line 2

    /// Whose name a mention in doubt is, in the chips' place: the buttons
    /// answer it, and the menu holds what else can be done to it alone.
    private func question(_ doubt: Doubt) -> some View {
        let layout = dynamicTypeSize.isAccessibilitySize
            ? AnyLayout(VStackLayout(alignment: .leading, spacing: Space.xs)) : AnyLayout(HStackLayout(spacing: Space.xs))
        return layout {
            Text("Is \(doubt.name) the same person as \(doubt.known)?")
                .font(Typography.chip)
                .fixedSize(horizontal: false, vertical: true)
                .frame(maxWidth: .infinity, alignment: .leading)
                .accessibilityIdentifier("review-question")
            Menu {
                ForEach(model.doubtActions, id: \.self) { action in
                    let (title, image) = CandidateMenu.label(of: action)
                    Button { model.perform(action) } label: { Label(title, systemImage: image) }
                }
            } label: {
                Chip(Text("More"), opensMenu: true)
            }
            .accessibilityIdentifier("review-doubt-more")
        }
        .frame(minHeight: Size.chip)
    }

    /// The category, alias and scope chips. A row too long for the bar
    /// scrolls under a short fade at its edges and is clipped there
    /// (ADR 0115).
    private var chips: some View {
        ScrollView(.horizontal) {
            HStack(spacing: Space.xs) {
                categoryMenu
                aliasMenu
                // One mention leaves nothing to choose (#1036).
                if (identity?.mentionCount ?? 1) > 1 {
                    scopeMenu
                }
            }
        }
        .scrollIndicators(.hidden)
        // Out to the card's edges, its padding the fade.
        .contentMargins(.horizontal, Space.s, for: .scrollContent)
        .padding(.horizontal, -Space.s)
        .mask {
            HStack(spacing: 0) {
                LinearGradient(colors: [.clear, .black], startPoint: .leading, endPoint: .trailing)
                    .frame(width: Space.s)
                Rectangle()
                LinearGradient(colors: [.black, .clear], startPoint: .leading, endPoint: .trailing)
                    .frame(width: Space.s)
            }
        }
    }

    private var categoryMenu: some View {
        Menu {
            ForEach(model.categoryChoices(for: candidate), id: \.category) { choice in
                Button {
                    model.setCategory(choice.category)
                } label: {
                    Label {
                        // "Organization → ORG_3", the outcome before the
                        // tap. A menu's title takes no colour: the icon
                        // has the category's, and the alias stays whole.
                        if let alias = choice.alias {
                            Text(verbatim: "\(choice.category.label) → \(alias.unbrokenAlias)")
                        } else {
                            Text(verbatim: choice.category.label)
                        }
                    } icon: {
                        MenuIcon(category: choice.category)
                    }
                }
                .disabled(choice.current)
                .accessibilityLabel(Text(verbatim: choice.alias.map { "\(choice.category.label) → \($0)" } ?? choice.category.label))
            }
            // Belongs to… for contacts and identifiers, or once an owner is
            // set (ADR 0032).
            if candidate.category.hasOwner || identity?.owner != nil {
                let owners = model.snapshot.identities.filter { ($0.category == .person || $0.category == .organization) && $0.id != candidate.identityID }
                Menu {
                    Button {
                        model.setOwner(nil)
                    } label: {
                        if identity?.owner == nil { Label("Nobody", systemImage: "checkmark") } else { Text("Nobody") }
                    }
                    ForEach(owners) { owner in
                        Button {
                            model.setOwner(owner.id)
                        } label: {
                            if identity?.owner == owner.id {
                                Label("\(owner.primaryWording) · \(owner.alias)", systemImage: "checkmark")
                            } else {
                                Text(verbatim: "\(owner.primaryWording) · \(owner.alias)")
                            }
                        }
                    }
                } label: {
                    Label(ownerTitle, systemImage: "person.crop.circle.badge.questionmark")
                }
            }
            // Not a name (ADR 0122): no category at all, so it ends this
            // menu. Undo takes it back, so it isn't destructive.
            Divider()
            Button {
                model.notAName()
            } label: {
                Label("Not a name", systemImage: "tag.slash")
            }
            .accessibilityIdentifier(id("review-not-a-name"))
        } label: {
            Chip(candidate.category.label, systemImage: candidate.category.symbol, tint: candidate.category.color, opensMenu: true)
        }
        .accessibilityLabel(Text("Category, \(candidate.category.label)"))
        .accessibilityIdentifier(id("review-category"))
    }

    private var ownerTitle: String {
        if let owner = identity?.owner, let name = model.snapshot.identities.first(where: { $0.id == owner }) {
            return String(localized: "Belongs to \(name.alias)")
        }
        return String(localized: "Belongs to…")
    }

    private var aliasMenu: some View {
        Menu {
            Button {
                draft = candidate.alias
                renameProblem = nil
                renaming = true
                aliasFocused = true
            } label: {
                Label("Rename…", systemImage: "pencil")
            }
            // Adjust Words (ADR 0114, 0115): handles on the name in the
            // text; none for a forgotten name, as in its long-press menu
            // (#1740).
            if !candidate.isForgotten {
                Button {
                    model.beginFixWords(candidate.id)
                } label: {
                    Label("Adjust Words", systemImage: "character.cursor.ibeam")
                }
                .accessibilityHint(Text("Puts handles on the name's words in the text."))
                .accessibilityIdentifier(id("review-fix-words"))
            }
            sameAsMenu
            Button {
                model.newAlias()
            } label: {
                Label("New alias", systemImage: "plus.square.on.square")
            }
            .disabled((identity?.mentionCount ?? 0) < 2)
        } label: {
            Chip(candidate.alias, opensMenu: true, monospaced: true)
        }
        .accessibilityLabel(Text("Alias, \(candidate.alias)"))
        .accessibilityIdentifier(id("review-alias"))
    }

    /// Hinted identities first, then the same category, then the others; a
    /// long list opens a searchable sheet instead (ADR 0098).
    @ViewBuilder
    private var sameAsMenu: some View {
        let targets = model.sameAsTargets(for: candidate)
        if targets.all.count > DocumentViewModel.sameAsListLimit {
            Button {
                showsSameAsList = true
            } label: {
                Label("Same as…", systemImage: "link")
            }
        } else if !targets.all.isEmpty {
            Menu {
                if !targets.hinted.isEmpty {
                    Section("Looks like") {
                        ForEach(targets.hinted) { target in sameAsButton(target) }
                    }
                }
                Section {
                    ForEach(targets.sameCategory) { target in sameAsButton(target) }
                }
                if !targets.otherCategories.isEmpty {
                    Menu("Other categories") {
                        ForEach(targets.otherCategories) { target in sameAsButton(target) }
                    }
                }
            } label: {
                Label("Same as…", systemImage: "link")
            }
        }
    }

    private func sameAsButton(_ target: Identity) -> some View {
        Button {
            model.sameAs(target.id)
        } label: {
            Label {
                Text(verbatim: "\(target.primaryWording) · \(target.alias.unbrokenAlias) · \(target.mentionCount)")
            } icon: {
                MenuIcon(category: target.category)
            }
        }
        .accessibilityLabel(Text(verbatim: "\(target.primaryWording), \(target.alias), \(target.mentionCount)"))
    }

    private var scopeMenu: some View {
        let count = identity?.mentionCount ?? 2
        return Menu {
            Picker("Scope", selection: Binding(get: { model.reviewScope }, set: { model.setScope($0) })) {
                Text("All \(count)").tag(Scope.all)
                Text("This one").tag(Scope.this)
            }
        } label: {
            Chip(model.reviewScope == .all ? Text("All \(count)") : Text("This one"), opensMenu: true)
        }
        .accessibilityLabel(Text(model.reviewScope == .all ? "Scope, all \(count) mentions" : "Scope, this one"))
        .accessibilityIdentifier(id("review-scope"))
    }

    // MARK: Rename

    private var renameField: some View {
        VStack(alignment: .leading, spacing: Space.xxs) {
            HStack(spacing: Space.xs) {
                TextField("Alias", text: $draft)
                    .font(Typography.alias)
                    .textInputAutocapitalization(.characters)
                    .autocorrectionDisabled()
                    .focused($aliasFocused)
                    .submitLabel(.done)
                    .onSubmit(commitRename)
                    .padding(.horizontal, Space.s)
                    .frame(minHeight: Size.chip)
                    .background(Palette.chipFill, in: Capsule())
                    .accessibilityIdentifier(id("review-rename-field"))
                Button("Cancel") { renaming = false }
                    .frame(minHeight: Size.target)
                Button("Rename", action: commitRename)
                    .fontWeight(.semibold)
                    .frame(minHeight: Size.target)
                    .disabled(draft.trimmingCharacters(in: .whitespaces).isEmpty)
            }
            switch renameProblem {
            case .taken(let other):
                HStack(spacing: Space.xs) {
                    Text("\(other.alias) is \(other.primaryWording)")
                        .font(Typography.caption)
                        .foregroundStyle(.secondary)
                    Button {
                        renaming = false
                        model.sameAs(other.id)
                    } label: {
                        Chip("Same as", systemImage: "link", tint: Palette.accent)
                    }
                    .buttonStyle(.plain)
                }
            case .invalid(let message):
                Text(message)
                    .font(Typography.caption)
                    .foregroundStyle(.red)
            case .done, nil:
                EmptyView()
            }
        }
    }

    private func commitRename() {
        guard isCurrent else { return }
        let outcome = model.rename(to: draft.trimmingCharacters(in: .whitespaces))
        if case .done = outcome {
            renaming = false
            renameProblem = nil
        } else {
            renameProblem = outcome
        }
    }

    // MARK: Merge hint

    private func hintLine(_ hint: LinkHint) -> some View {
        HStack(spacing: Space.xs) {
            Image(systemName: "sparkles")
                .foregroundStyle(.secondary)
                .accessibilityHidden(true)
            Text("Looks like \(hint.wording)")
                .font(Typography.caption)
                .foregroundStyle(.secondary)
                .lineLimit(1)
            Spacer(minLength: 0)
            Button {
                model.sameAs(model.hintTarget(hint, for: candidate))
            } label: {
                Chip("Same as", systemImage: "link", tint: Palette.accent)
            }
            .buttonStyle(.plain)
            .accessibilityIdentifier(id("review-hint-same-as"))
            Button {
                model.dismissHint(hint)
            } label: {
                Image(systemName: "xmark")
                    .font(.caption.weight(.semibold))
                    .foregroundStyle(.secondary)
                    .frame(width: Size.target, height: Size.chip)
            }
            .accessibilityLabel(Text("Dismiss hint"))
        }
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier(id("review-hint"))
    }
}

/// Same as… with a long list of identities: a searchable list, hints
/// first (ADR 0098). The card, the long press and Identities share it.
struct SameAsPicker: View {
    let source: String
    let targets: DocumentViewModel.SameAsTargets
    let categoryLabel: String
    let onPick: (IdentityID) -> Void
    @Environment(\.dismiss) private var dismiss
    @State private var query = ""

    var body: some View {
        NavigationStack {
            List {
                section(String(localized: "Looks like"), targets.hinted)
                section(categoryLabel, targets.sameCategory)
                section(String(localized: "Other categories"), targets.otherCategories)
            }
            .searchable(text: $query)
            .navigationTitle("Same as…")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Cancel") { dismiss() }
                }
                ToolbarItem(placement: .principal) {
                    VStack(spacing: 0) {
                        Text("Same as…").font(.headline)
                        Text(source).font(Typography.caption).foregroundStyle(.secondary).lineLimit(1)
                    }
                }
            }
        }
        .presentationDetents([.medium, .large])
        .accessibilityIdentifier("same-as-picker")
    }

    @ViewBuilder
    private func section(_ title: String, _ identities: [Identity]) -> some View {
        let shown = identities.filter { identity in
            query.isEmpty || identity.alias.localizedStandardContains(query)
                || identity.variants.contains { $0.localizedStandardContains(query) }
        }
        if !shown.isEmpty {
            Section(title) {
                ForEach(shown) { target in
                    Button {
                        dismiss()
                        onPick(target.id)
                    } label: {
                        LabeledContent {
                            Text("\(target.mentionCount)")
                        } label: {
                            VStack(alignment: .leading, spacing: Space.xxs) {
                                Text(target.primaryWording)
                                AliasTag(alias: target.alias, category: target.category)
                            }
                        }
                    }
                    .foregroundStyle(.primary)
                }
            }
        }
    }
}

/// Pulled up: one row per mention of the identity under review, in
/// document order. Each shows the words around the name, the name in its
/// original wording, and the heading above it; a tap scrolls the text there,
/// and the state pill changes that one mention (docs/specs/mobile.md).
struct ReviewDetails: View {
    @Bindable var model: DocumentViewModel
    let candidate: Candidate

    var body: some View {
        let mentions = model.sortedMentions(of: candidate.identityID)
        VStack(alignment: .leading, spacing: 0) {
            ForEach(Array(mentions.enumerated()), id: \.element.id) { offset, mention in
                MentionRow(
                    snippet: model.snippet(of: mention), state: mention.state,
                    isCurrent: mention.id == candidate.id, tint: candidate.category.color,
                    onOpen: { model.openMention(mention.id) }, asks: mention.doubt != nil, onToggle: toggle(mention))
                if offset < mentions.count - 1 {
                    Divider().padding(.leading, Space.s)
                }
            }
        }
        .padding(.vertical, Space.xxs)
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("review-details")
    }

    /// What a mention's pill does. A Project offers no Keep (#1914): its
    /// replaced mention's state shows, and does nothing.
    private func toggle(_ mention: Candidate) -> (() -> Void)? {
        if mention.doubt != nil { return { model.openMention(mention.id) } }
        guard mention.state != .replaced || model.offersKeep else { return nil }
        return { model.decideMention(mention.id, mention.state == .replaced ? .keep : .replace) }
    }

    static func stateName(_ state: MentionState) -> String {
        switch state {
        case .proposed: String(localized: "Proposed")
        case .replaced: String(localized: "Replaced")
        case .kept: String(localized: "Kept")
        }
    }

    static func symbol(_ state: MentionState) -> String {
        switch state {
        case .proposed: "circle.dashed"
        case .replaced: "eye.slash"
        case .kept: "eye"
        }
    }
}

/// One mention: its heading and words, the name highlighted as in the
/// text, and a pill with its state.
struct MentionRow: View {
    let snippet: MentionSnippet
    let state: MentionState
    let isCurrent: Bool
    let tint: Color
    let onOpen: () -> Void
    /// It is open whose name this is: the pill opens the question.
    var asks = false
    /// None where the flip is a Keep a Project does not offer.
    let onToggle: (() -> Void)?

    var body: some View {
        HStack(alignment: .center, spacing: Space.s) {
            Button(action: onOpen) {
                VStack(alignment: .leading, spacing: 2) {
                    if let heading = snippet.heading {
                        Text(heading)
                            .font(Typography.caption.weight(.semibold))
                            .foregroundStyle(.secondary)
                            .lineLimit(1)
                    }
                    Text(words)
                        .font(Typography.caption)
                        .foregroundStyle(.primary)
                        .lineLimit(3)
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .accessibilityLabel(Text(spoken))
            .accessibilityHint(Text("Scrolls the text to it."))
            Button(action: { onToggle?() }) {
                StateButtonLabel(state: state, tint: tint)
            }
            .buttonStyle(.plain)
            .disabled(onToggle == nil)
            .accessibilityLabel(Text(ReviewDetails.stateName(state)))
            .accessibilityHint(
                Text(asks ? "Opens its question." : onToggle == nil ? "" : state == .replaced
                    ? "Keeps this one." : "Replaces this one."))
            .accessibilityIdentifier("mention-state")
        }
        .padding(.horizontal, Space.s)
        .padding(.vertical, Space.xxs)
        .background(
            isCurrent ? Palette.accent.opacity(0.08) : .clear,
            in: RoundedRectangle(cornerRadius: Radius.control, style: .continuous))
        .accessibilityElement(children: .contain)
        .accessibilityAddTraits(isCurrent ? .isSelected : [])
        .accessibilityIdentifier("mention-row")
    }

    /// The words, with the name bold on its category's highlight.
    private var words: AttributedString {
        var name = AttributedString(snippet.name)
        name.inlinePresentationIntent = .stronglyEmphasized
        name.backgroundColor = tint.opacity(0.18)
        return AttributedString(snippet.before) + name + AttributedString(snippet.after)
    }

    private var spoken: String {
        [snippet.heading, snippet.before + snippet.name + snippet.after]
            .compactMap { $0 }
            .joined(separator: ", ")
            .replacingOccurrences(of: "…", with: "")
    }
}

/// A mention's or an identity's state as a round button, like Reminders'
/// checkbox: a dashed ring while proposed, the name's category tint once
/// replaced, an eye once kept. The words are for VoiceOver.
struct StateButtonLabel: View {
    let state: MentionState
    /// The name's category colour (`Category.color`).
    let tint: Color

    var body: some View {
        StateMark(state: state, tint: tint)
            // The whole 44-point square is the target.
            .frame(width: Size.target, height: Size.target)
            .contentShape(Rectangle())
    }
}

/// The round mark itself, 26 points (docs/specs/mobile.md, Components).
/// Replaced is the glyph on its category's tint, the one the text puts
/// behind a replaced name, never an ink disc: a list of replaced names
/// would read as a column of buttons in dark mode (ADR 0114). The glyph is
/// the text's colour: a category colour fails contrast as a glyph in light
/// mode (yellow, mint), as it does as text.
struct StateMark: View {
    let state: MentionState
    /// The name's category colour (`Category.color`).
    let tint: Color
    @Environment(\.colorScheme) private var colorScheme
    @Environment(\.colorSchemeContrast) private var contrast

    var body: some View {
        ZStack {
            switch state {
            case .proposed:
                Circle()
                    .strokeBorder(Color.secondary, style: StrokeStyle(lineWidth: 1.5, dash: [3, 3]))
            case .replaced:
                Circle().fill(tint.opacity(MarkdownStyler.fill(dark: colorScheme == .dark).replaced))
                if contrast == .increased {
                    Circle().strokeBorder(tint, lineWidth: 1.5)
                }
                Image(systemName: "eye.slash.fill")
                    .font(.caption2.weight(.bold))
                    .foregroundStyle(.primary)
            case .kept:
                Circle().fill(Palette.chipFill)
                Image(systemName: "eye")
                    .font(.caption2.weight(.bold))
                    .foregroundStyle(.primary)
            }
        }
        .frame(width: 26, height: 26)
    }
}
