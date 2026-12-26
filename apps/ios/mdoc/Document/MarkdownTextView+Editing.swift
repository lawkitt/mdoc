import MdocFFI
import UIKit

/// What edit mode does with the text view's changes (ADR 0109): the model's
/// typing path, its undo and the core's text.
@MainActor
struct EditActions {
    /// One committed edit; nil when the core refused it.
    var typed: (SourceRange, String, UInt64) -> Typed?
    /// One editor command's edits, one "Formatting" step; nil when the core
    /// refused them.
    var formatted: ([EditorEdit], UInt64) -> Typed? = { _, _ in nil }
    /// The link sheet, for the Link key, ⌘K or the link chip's Edit.
    var editLink: (LinkDraft) -> Void = { _ in }
    /// The caret moved away from where typing left it.
    var caretMoved: () -> Void
    /// The core's text now, when the view's has drifted from it.
    var coreText: () -> (text: String, revision: UInt64)
    var undo: () -> Void
    var redo: () -> Void
    var canUndo: () -> Bool
    var canRedo: () -> Bool
    /// The text revision the latest typed edit left: a snapshot of another
    /// revision is older than the view's text.
    var revision: () -> UInt64?
    /// Hands the model what commits marked text and syncs the view, for
    /// Done to run before it reads the core's text.
    var setFlush: (@escaping @MainActor () -> Void) -> Void
    /// Hands the model what leaves edit mode in the view, for Done.
    var setLeave: (@escaping @MainActor () -> Void) -> Void = { _ in }
    /// The model these reach: the text view wires its typing path again
    /// for another one, not for each new copy of the same actions.
    weak var model: DocumentViewModel?
}

extension EditActions {
    init(_ model: DocumentViewModel) {
        self.init(
            typed: { [weak model] in model?.typed($0, $1, $2) },
            formatted: { [weak model] in model?.formatted($0, $1) },
            editLink: { [weak model] in model?.linkDraft = $0 },
            caretMoved: { [weak model] in model?.caretMoved() },
            coreText: { [weak model] in model?.coreText() ?? ("", 0) },
            undo: { [weak model] in model?.undoTapped() },
            redo: { [weak model] in model?.redoTapped() },
            canUndo: { [weak model] in model?.canUndo ?? false },
            canRedo: { [weak model] in model?.canRedo ?? false },
            revision: { [weak model] in model?.typing.revision },
            setFlush: { [weak model] in model?.typing.flush = $0 },
            setLeave: { [weak model] in model?.typing.leave = $0 })
        self.model = model
    }
}

/// The text view's undo manager in edit mode: ⌘Z, ⇧⌘Z, shake and the
/// three-finger swipe reach the core's one undo line (ADR 0109), and
/// UIKit's own typing undo is never recorded, since the core holds typing.
final class CoreUndoManager: UndoManager {
    var actions: EditActions?

    override init() {
        super.init()
        disableUndoRegistration()
    }

    override var canUndo: Bool { MainActor.assumeIsolated { actions?.canUndo() ?? false } }
    override var canRedo: Bool { MainActor.assumeIsolated { actions?.canRedo() ?? false } }

    override func undo() {
        MainActor.assumeIsolated { actions?.undo() }
    }

    override func redo() {
        MainActor.assumeIsolated { actions?.redo() }
    }
}

extension MarkdownTextView.Coordinator {
    /// Points the typing path at this update's edit actions. Its closures
    /// read the edit actions and the look when they run, so they are wired
    /// again (`rewire`) only when the mode or the model changes; that also
    /// hands the model what Done runs in the view.
    func connectEditing(_ view: CandidateTextView, rewire: Bool) {
        let actions = parent.edit
        view.editActions = actions
        view.coreUndo.actions = actions
        if rewire { wireTyping(view) }
        connectToolbar(view, rewire: rewire)
        view.hidesMarkers = parent.rendered
    }

    private func wireTyping(_ view: CandidateTextView) {
        view.onEdited = { [weak self, weak view] in
            guard let self, let view else { return }
            self.bridge.didChange(view)
        }
        view.onStorageEdit = { [weak self, weak view] storage in
            guard let self, let view else { return }
            self.bridge.storageEdited(storage, in: view)
        }
        bridge.send = { [weak self] range, text, revision in self?.parent.edit?.typed(range, text, revision) }
        bridge.sendCommand = { [weak self] edits, revision in self?.parent.edit?.formatted(edits, revision) }
        bridge.endTyping = { [weak self] in self?.parent.edit?.caretMoved() }
        parent.edit?.setFlush { [weak self, weak view] in
            guard let self, let view else { return }
            // Marked text is committed as typed, then sent.
            if view.markedTextRange != nil { view.unmarkText() }
            self.bridge.didChange(view)
        }
        parent.edit?.setLeave { [weak view] in view?.setEditMode(false) }
        bridge.onTyped = { [weak self] typed in self?.shownTextChanged(to: typed.textRevision) }
        bridge.onResync = { [weak self, weak view] in
            guard let self, let view, let actions = self.parent.edit else { return }
            self.resync(view, core: actions.coreText())
        }
        bridge.onApplied = { [weak self, weak view] edits in
            guard let self, let view else { return }
            self.restyle(after: edits, in: view)
        }
        bridge.onMoved = { [weak self, weak view] in
            guard let self, let view else { return }
            self.followSelection(view)
        }
        bridge.structural = { [weak self, weak view] key, range, selection in
            guard let self, let view else { return .native }
            let rendered = self.parent.rendered
            // In a cell the core keeps the key inside it (ADR 0109).
            let inCell = view.cell(at: NSMaxRange(selection))?.table
            return StructuralKeys.outcome(
                key, text: view.textStorage.string as NSString, selection: selection, native: range, rendered: rendered,
                // A table and the line breaks around it: joining a line to
                // a row would change the table.
                protected: rendered
                    ? view.tableViews.filter { $0 !== inCell }.map { Self.protected($0.table.range, in: view.textStorage.length) }
                    : [])
        }
    }

    /// A table's range and the line breaks either side of it, within the
    /// text: a deletion there would join a line to a row.
    static func protected(_ table: NSRange, in length: Int) -> NSRange {
        let start = max(table.location - 1, 0)
        let end = min(NSMaxRange(table) + 1, length)
        return NSRange(location: start, length: max(end - start, 0))
    }

    /// What the styler needs from the view now.
    func look(_ view: CandidateTextView) -> LivePreview.Look {
        LivePreview.Look(traits: view.traitCollection, rendered: parent.rendered, width: view.textWidth > 0 ? view.textWidth : nil)
    }

    /// The core took typed edits: the block around them restyles in place,
    /// or the whole text when more than a block changed.
    func restyle(after edits: [AppliedEdit], in view: CandidateTextView) {
        // Marked text reaches the core only once committed, and restyles then.
        guard view.markedTextRange == nil else { return }
        // Typing moved on from where the mode changed.
        reveal.placeMoved()
        if !livePreview.edited(edits, in: view, look: look(view)) {
            restyleWhole(view)
        }
        lastSelection = view.selectedRange
        view.invalidateSpoken()
        updateTypingAttributes(view)
        keyboard.changed(view)
        // A cell typed into was laid out again: its caret moves with it.
        view.redrawCaret()
    }

    /// Restyles the whole text as the view has it, with the candidates as
    /// edits left them: a fence typed or removed, a Replace All.
    func restyleWhole(_ view: CandidateTextView) {
        let text = view.textStorage.string
        var styler = MarkdownStyler(
            traits: view.traitCollection, selected: nil, scoped: [], rendered: parent.rendered,
            width: view.textWidth > 0 ? view.textWidth : nil)
        styler.editing = true
        let document = styler.document(markdown: text, styling: MarkdownStyling(markdown: text), candidates: livePreview.candidates)
        showEditing(document.text, tables: parent.rendered ? document.tables : [], in: view)
        livePreview.selectionChanged(in: view, look: look(view), force: true)
    }

    /// Shows `styled` while editing: when the view's string is the same,
    /// only the attributes that differ change; when the core changed the
    /// text (undo, redo, a Project rejoined), the stretch that differs is
    /// replaced and the caret kept beside it. Waits while text is marked.
    func showEditing(
        _ styled: NSAttributedString, revision: UInt64? = nil, tables: [RenderedTable]? = nil, in view: CandidateTextView
    ) {
        guard view.markedTextRange == nil else {
            restyleAfterComposing = true
            return
        }
        restyleAfterComposing = false
        let storage = view.textStorage
        var selection = view.selectedRange
        storage.beginEditing()
        if let change = TypingBridge.difference(from: storage.string as NSString, to: styled.string as NSString) {
            storage.replaceCharacters(in: change.range, with: change.text)
            let delta = (change.text as NSString).length - change.range.length
            if selection.location >= NSMaxRange(change.range) {
                selection.location += delta
            } else if NSMaxRange(selection) > change.range.location {
                // The change ran into the selection: the caret goes after it.
                selection = NSRange(location: change.range.location + (change.text as NSString).length, length: 0)
            }
        }
        storage.endEditing()
        LivePreview.apply(styled, at: 0, in: storage)
        if let tables { view.setTables(tables) }
        let location = min(selection.location, storage.length)
        view.selectedRange = NSRange(location: location, length: min(selection.length, storage.length - location))
        lastSelection = view.selectedRange
        bridge.reset(to: styled.string, revision: revision)
        view.invalidateSpoken()
        updateTypingAttributes(view)
    }

    /// Typed text takes the look of the text before the caret, without a
    /// candidate's: until the pause restyles it, a new word is no name. A
    /// hidden marker's look is never taken: the shown character nearest
    /// the caret on its line gives it.
    func updateTypingAttributes(_ view: UITextView) {
        let storage = view.textStorage
        guard storage.length > 0 else { return }
        let caret = min(view.selectedRange.location, storage.length)
        let line = (storage.string as NSString).lineRange(for: NSRange(location: caret, length: 0))
        func shown(_ index: Int) -> Bool {
            index >= 0 && index < storage.length && storage.attribute(.mdocHidden, at: index, effectiveRange: nil) == nil
        }
        var location = max(0, caret - 1)
        if !shown(location) {
            location = (line.location..<caret).reversed().first(where: shown)
                ?? (caret..<NSMaxRange(line)).first(where: shown)
                ?? location
        }
        if let view = view as? CandidateTextView, view.caretCell != nil {
            // Typed into a cell's hidden source: the grid shows it.
            view.typingAttributes = MarkdownStyler.hiddenAttributes
            return
        }
        let body: [NSAttributedString.Key: Any] = [
            .font: MarkdownStyler.font(.body, traits: view.traitCollection),
            .foregroundColor: UIColor.label,
            .paragraphStyle: MarkdownStyler.paragraph(),
        ]
        // An empty line (after Return, after a heading, between paragraphs)
        // types body text, and its caret is a body line tall (ADR 0110).
        let content = (storage.string as NSString).substring(with: line).trimmingCharacters(in: .newlines)
        if content.isEmpty {
            view.typingAttributes = body
            return
        }
        var attributes = storage.attributes(at: location, effectiveRange: nil)
        for key in MarkdownStyler.candidateKeys { attributes[key] = nil }
        if attributes[.mdocHidden] != nil {
            attributes = body
        }
        view.typingAttributes = attributes
    }

    /// The view's text drifted from the core's: the one edit between them
    /// goes to the core, or the view shows the text the core has then.
    func resync(_ view: CandidateTextView, core: (text: String, revision: UInt64)) {
        if !bridge.resync(core: core.text, revision: core.revision, view: view.textStorage.string) {
            let restored = NSMutableAttributedString(attributedString: view.textStorage)
            let now = parent.edit?.coreText() ?? core
            restored.replaceCharacters(in: NSRange(location: 0, length: restored.length), with: now.text)
            showEditing(restored, revision: now.revision, in: view)
        }
        // Where the text changed is not known: all of it restyles.
        restyleWhole(view)
    }

    // MARK: Text view delegate, while editing

    func textView(_ textView: UITextView, shouldChangeTextIn range: NSRange, replacementText text: String) -> Bool {
        guard textView.isEditable, !(textView is CellTextView) else { return false }
        // A pipe, backslash or line break typed in a table cell, or a word
        // delete there, stays the cell's own bytes.
        if let view = textView as? CandidateTextView, typedInCell(view, range: range, text: text) {
            return false
        }
        // Typing right after a table (at the text's end, where a tap on it
        // puts the caret) starts a paragraph below it rather than adding to
        // its last row: tables are not edited in this slice.
        if parent.rendered, !bridge.isCommanding, range.length == 0, !text.isEmpty, text != "\n",
           textView.markedTextRange == nil,
           let view = textView as? CandidateTextView,
           view.tableViews.contains(where: { NSMaxRange($0.table.range) == range.location }) {
            let typed = "\n\n" + text
            bridge.replace(
                range, with: typed, selection: NSRange(location: range.location + (typed as NSString).length, length: 0),
                in: textView)
            return false
        }
        return bridge.willChange(textView, range: range, text: text)
    }

    func textViewDidChange(_ textView: UITextView) {
        guard textView.isEditable, let view = textView as? CandidateTextView else { return }
        bridge.didChange(view)
        if restyleAfterComposing, view.markedTextRange == nil, let content {
            // A restyle that waited for the marked text.
            restyleAfterComposing = false
            rebuild(content, view)
        }
    }

    /// A caret moved by the reader: out of a hidden marker run (live
    /// preview), the typing step ends, and the reveal follows it.
    func textViewDidChangeSelection(_ textView: UITextView) {
        if !textView.isEditable {
            fixSelection.selectionChanged(textView)
            if textView.selectedRange.length == 0 { selectionChecks.forget() }
            if let unsnapped, unsnapped.original(of: textView) == nil { self.unsnapped = nil }
        }
        guard textView.isEditable, let view = textView as? CandidateTextView else { return }
        let moved = !bridge.isChanging && view.markedTextRange == nil
        // The reader moved the caret (⌘↓ scrolls to it): Done keeps the
        // place they are at now, not where the mode changed.
        if moved, view.selectedRange != lastSelection { reveal.placeMoved() }
        if moved, parent.rendered, !snapping {
            // In a drawn table the caret stays in a cell (ADR 0109), and
            // a selection in a cell in that cell (ADR 0110).
            let snapped = view.keptInSelectedCell(from: lastSelection) ?? keptInCell(view)
                ?? CaretSnap.snap(view.selectedRange, from: lastSelection, in: view.textStorage)
            if snapped != view.selectedRange {
                snapping = true
                view.selectedRange = snapped
                snapping = false
            }
        }
        bridge.selectionChanged(textView)
        if moved {
            followSelection(view)
        } else {
            updateTypingAttributes(textView)
        }
    }

    /// On iPhone the Original covers the text in edit mode: the keyboard
    /// goes, and comes back with the text, the caret where it was
    /// (ADR 0110).
    func followShown(_ view: CandidateTextView) {
        guard parent.editing else {
            focusOnReturn = false
            return
        }
        if !parent.shown {
            if view.isFirstResponder {
                focusOnReturn = true
                view.resignFirstResponder()
            }
        } else if focusOnReturn {
            focusOnReturn = false
            view.becomeFirstResponder()
        }
    }

    /// The caret moved: the reveal, the toolbar and the typing look follow.
    func followSelection(_ view: CandidateTextView) {
        lastSelection = view.selectedRange
        livePreview.selectionChanged(in: view, look: look(view))
        view.invalidateSpoken()
        keyboard.changed(view)
        updateTypingAttributes(view)
        view.redrawCaret()
        view.revealCaretCell()
    }
}

extension CandidateTextView {
    /// The find bar's own actions, in both modes.
    static let findActions: Set<Selector> = [
        #selector(UIResponder.find(_:)),
        #selector(UIResponder.findNext(_:)),
        #selector(UIResponder.findPrevious(_:)),
        #selector(UIResponder.useSelectionForFind(_:)),
    ]

    /// What edit mode's edit menu and keys offer (ADR 0109): Cut, Copy,
    /// Paste, Select All and find, Replace included. No Look Up, Translate,
    /// Search Web, Share, Writing Tools or text styles.
    func canPerformEditAction(_ action: Selector, withSender sender: Any?) -> Bool {
        switch action {
        case #selector(UIResponderStandardEditActions.cut(_:)), #selector(UIResponderStandardEditActions.copy(_:)):
            return selectedRange.length > 0
        case #selector(UIResponderStandardEditActions.paste(_:)):
            return EditClipboard.shared.hasText
        case #selector(UIResponderStandardEditActions.selectAll(_:)), #selector(UIResponderStandardEditActions.select(_:)):
            return textStorage.length > 0
        case #selector(UIResponder.findAndReplace(_:)):
            return super.canPerformAction(action, withSender: sender)
        case #selector(UIResponderStandardEditActions.toggleBoldface(_:)),
             #selector(UIResponderStandardEditActions.toggleItalics(_:)):
            // ⌘B and ⌘I through the system's menu: the editor core's
            // toggles (`toggleBoldface`), never UIKit's text styles; the
            // edit menu leaves them out.
            return true
        case #selector(linkKey):
            // ⌘K (the app's menu sends it here first).
            return true
        default:
            return Self.findActions.contains(action) && super.canPerformAction(action, withSender: sender)
        }
    }

    /// Edit mode's edit menu: the suggested Cut, Copy, Paste and Select All,
    /// in the system's words and order, and nothing else.
    static func editMenu(from suggested: [UIMenuElement]) -> UIMenu {
        let allowed: Set<Selector> = [
            #selector(UIResponderStandardEditActions.cut(_:)),
            #selector(UIResponderStandardEditActions.copy(_:)),
            #selector(UIResponderStandardEditActions.paste(_:)),
            #selector(UIResponderStandardEditActions.selectAll(_:)),
        ]
        func kept(_ element: UIMenuElement) -> UIMenuElement? {
            if let command = element as? UICommand { return allowed.contains(command.action) ? command : nil }
            if let menu = element as? UIMenu {
                let children = menu.children.compactMap(kept)
                return children.isEmpty ? nil : menu.replacingChildren(children)
            }
            return nil
        }
        return UIMenu(children: suggested.compactMap(kept))
    }

    /// Switches edit mode on or off: editable, spellcheck and autocorrect
    /// with it (smart quotes and dashes stay off), and the keyboard. The
    /// view, its place and its selection are kept (ADR 0110): entering with
    /// a selection brings the keyboard up on it; with none nothing moves,
    /// and the keyboard waits for a tap in the text, but for an empty text
    /// (a new document), where there is nothing to read first. Done keeps a
    /// selection selected. `shown` is false while the Original covers the
    /// text: the keyboard waits for it.
    func setEditMode(_ on: Bool, shown: Bool = true) {
        guard isEditable != on else { return }
        isEditable = on
        smartQuotesType = .no
        smartDashesType = .no
        smartInsertDeleteType = .no
        autocorrectionType = on ? .yes : .no
        spellCheckingType = on ? .yes : .no
        accessibilityHint = on
            ? String(localized: "Edits the text. Changes save as you type.")
            : String(localized: "Underlined words are names mdoc found. Use the Candidates rotor to move between them.")
        watchStorage(on)
        guard on else {
            if selectedRange.length > 0 && isFirstResponder {
                // The selection stays, without the keyboard.
                reloadInputViews()
            } else {
                resignFirstResponder()
            }
            return
        }
        guard shown else { return }
        if selectedRange.length > 0 || textStorage.length == 0 {
            if isFirstResponder { reloadInputViews() } else { becomeFirstResponder() }
        } else if isFirstResponder {
            resignFirstResponder()
        }
    }

    /// Where the reader is: the character at the top of the view and how
    /// far above the top its line starts.
    struct ScrollAnchor {
        var location: Int
        var delta: CGFloat
        var atTop: Bool
    }

    func scrollAnchor() -> ScrollAnchor? {
        guard textStorage.length > 0, bounds.height > 0 else { return nil }
        let top = contentOffset.y + adjustedContentInset.top
        if top <= 1 { return ScrollAnchor(location: 0, delta: 0, atTop: true) }
        guard let position = closestPosition(to: CGPoint(x: textContainerInset.left + 1, y: top + 1)) else { return nil }
        let location = offset(from: beginningOfDocument, to: position)
        guard let rect = laidOutRect(of: NSRange(location: location, length: 0)) else { return nil }
        return ScrollAnchor(location: location, delta: rect.minY - top, atTop: false)
    }

    /// Scrolls back to `anchor` once the text is laid out again.
    func scroll(to anchor: ScrollAnchor) {
        let insets = adjustedContentInset
        let highest = -insets.top
        guard !anchor.atTop else {
            setContentOffset(CGPoint(x: contentOffset.x, y: highest), animated: false)
            return
        }
        layoutIfNeeded()
        guard anchor.location <= textStorage.length,
              let rect = laidOutRect(of: NSRange(location: anchor.location, length: 0)) else { return }
        let lowest = max(highest, laidOutContentHeight + insets.bottom - bounds.height)
        let y = min(max(rect.minY - anchor.delta - insets.top, highest), lowest)
        setContentOffset(CGPoint(x: contentOffset.x, y: y), animated: false)
    }

    /// The selected source, as typed: never what VoiceOver hears.
    private var selectedSource: String? {
        let range = selectedRange
        guard range.length > 0, NSMaxRange(range) <= textStorage.length else { return nil }
        return (textStorage.string as NSString).substring(with: range)
    }

    /// Copy in either mode, to the system clipboard (#1209): as written,
    /// marked unless the core finds the selection clean.
    func copySelection() {
        guard let text = selectedSource else { return }
        guard let onHandCopy else { return SelectionCopy.write(text, marked: true) }
        onHandCopy()
    }

    /// Cut, to the system clipboard, marked: the text it takes is gone
    /// before any check could answer for it.
    func cutSelection() {
        guard let range = selectedTextRange, !range.isEmpty, let text = selectedSource else { return }
        SelectionCopy.write(text, marked: true)
        replace(range, withText: "")
        onEdited?()
    }

    /// A change UIKit makes without telling the delegate (the find bar's
    /// Replace and Replace All) still reaches the core: each edit of the
    /// characters is noted as it happens, so separate replacements stay
    /// separate core edits, and once the change is over the typing path
    /// syncs it. A change the delegate saw is synced already, and nothing
    /// is sent again.
    func watchStorage(_ on: Bool) {
        if let storageObserver { NotificationCenter.default.removeObserver(storageObserver) }
        storageObserver = nil
        guard on else { return }
        storageObserver = NotificationCenter.default.addObserver(
            forName: NSTextStorage.didProcessEditingNotification, object: textStorage, queue: nil
        ) { [weak self] notification in
            guard (notification.object as? NSTextStorage)?.editedMask.contains(.editedCharacters) == true else { return }
            MainActor.assumeIsolated { self?.charactersEdited() }
        }
    }

    /// `watchStorage`'s step: the edit is noted now, while the storage
    /// still knows its range, and synced once the change is over.
    private func charactersEdited() {
        guard isEditMode else { return }
        onStorageEdit?(textStorage)
        Task { @MainActor [weak self] in
            guard let self, self.isEditMode else { return }
            self.onEdited?()
        }
    }

    func pasteClipboard() {
        guard let range = selectedTextRange, let text = EditClipboard.shared.read(), !text.isEmpty else { return }
        // In a table cell the core makes the paste the cell's own bytes.
        if onCellPaste?(text) == true { return }
        replace(range, withText: text)
        onEdited?()
    }
}
