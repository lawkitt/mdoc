import Foundation
import MdocFFI

/// Why Copy for AI and Share refuse, in plain words, with the one step that
/// resolves it (#1209 decisions 13 and 14). Nothing of the core's own
/// wording reaches the screen: each refusal has its own sentence.
enum HandOffRefusal: Equatable, Sendable {
    /// Proposals wait, of this many names: Replace N (proposals) and copy.
    case namesToDecide(names: Int, proposals: Int)
    /// Names were never looked for: Find names.
    case notScanned
    /// The text is not read yet: recognition or the import comes first.
    case notRead
    /// Names in an edit are still to look for.
    case notChecked
    /// Below the floor, on a tap only: nobody said this text's names were
    /// checked, which a phone that finds no names asks before the text
    /// leaves, and again after any change to it (item 48).
    case namesNotChecked
    /// `wording` was kept, which a document in a Project may not: Review.
    case kept(wording: String)
    /// `alias` spells a name mdoc knows: rename it (#2016).
    case aliasIsAName(alias: String)
    /// `wording`, a known name, stands where no alias can take its place:
    /// change the text, as `cause` says (#2024).
    case changeInText(wording: String, cause: InTextCause)
    /// Excluded from AI, which only a computer changes.
    case excludedFromAI
    /// A document can't be read, so nobody knows the names in it.
    case unreadable(LibraryDocument?)
    /// One of its own names can't be read.
    case nameLost
    /// Anything else: the text could not be prepared.
    case failed

    /// The step that resolves a refusal.
    enum Step: Equatable, Sendable {
        /// Accepts the pending proposals as the review does, then copies.
        case replaceAndCopy(Int)
        /// The review, on the names left.
        case review
        /// Find names, or Find names again.
        case findNames
        /// I checked the names myself: the text as it is now counts as
        /// checked, is saved, and the exit that asked goes on.
        case namesChecked
        /// What is wrong with the damaged document, and Delete.
        case showDamaged(LibraryDocument)

        var systemImage: String {
            switch self {
            case .replaceAndCopy: "eye.slash"
            case .review: "list.bullet.rectangle"
            case .findNames: "text.magnifyingglass"
            case .namesChecked: "checkmark.circle"
            case .showDamaged: "exclamationmark.triangle"
            }
        }

        var title: String {
            switch self {
            case .replaceAndCopy(let count): String(localized: "Replace \(count) and copy")
            case .review: String(localized: "Review")
            case .findNames: String(localized: "Find names")
            case .namesChecked: String(localized: "I checked the names myself")
            case .showDamaged: String(localized: "Show the document")
            }
        }
    }

    /// The core's refusal; `scanned`: names were looked for once, and only an
    /// edit is left. `document` gives a document by its id in the Vault.
    init(_ why: NotReady, scanned: Bool, document: (String) -> LibraryDocument?) {
        self = switch why {
        case .notScanned: scanned ? .notChecked : .notScanned
        case .undecided(let names, let proposals): .namesToDecide(names: Int(names), proposals: Int(proposals))
        case .changeInText(let wording, let cause): .changeInText(wording: wording, cause: cause)
        case .kept(let wording): .kept(wording: wording)
        case .aliasIsAName(let alias): .aliasIsAName(alias: alias)
        case .nameLost: .nameLost
        case .excludedFromAi: .excludedFromAI
        case .unreadable(let id): .unreadable(document(id))
        }
    }

    /// Short: under Copy for AI and Share in the document's menu, and an
    /// alert's title.
    var reason: String {
        switch self {
        case .namesToDecide(let count, _):
            count == 1
                ? String(localized: "1 name left to decide")
                : count > 1
                ? String(localized: "\(count) names left to decide")
                : String(localized: "Some names are left to decide")
        case .notScanned: String(localized: "Names not looked for yet")
        case .notRead: String(localized: "The document isn't ready yet")
        case .notChecked: String(localized: "The new text isn't checked yet")
        case .namesNotChecked: String(localized: "Check the names yourself")
        case .kept: String(localized: "A kept name is written out")
        case .aliasIsAName: String(localized: "An alias is also a known name")
        case .changeInText: String(localized: "A known name needs a change in the text")
        case .excludedFromAI: String(localized: "Excluded from AI")
        case .unreadable: String(localized: "A document can't be read")
        case .nameLost: String(localized: "A name can't be read")
        case .failed: String(localized: "The text couldn't be prepared")
        }
    }

    /// A sentence more, where a refusal shows on its own (the bar, an alert).
    var detail: String {
        switch self {
        case .namesToDecide:
            String(localized: "The text leaves once every name is decided.")
        case .notScanned:
            String(localized: "mdoc looks for names before the text leaves.")
        case .notRead:
            String(localized: "Its text is read first.")
        case .notChecked:
            String(localized: "Names in the edited text are looked for first.")
        case .namesNotChecked:
            String(localized: "This phone can't find names. Read the text and mark any name still in it before it goes to an AI.")
        case .kept(let wording):
            String(localized: "“\(wording)” was kept. A document in a Project leaves only with its names replaced.")
        case .aliasIsAName(let alias):
            String(localized: "The alias “\(alias)” is also a name mdoc knows. Choose another alias for it.")
        case .changeInText(let wording, .formatting):
            String(localized: "“\(wording)” can't be replaced, because bold or other formatting starts or ends inside it. Remove that formatting, or change the words.")
        case .changeInText(let wording, .link):
            String(localized: "“\(wording)” can't be replaced, because a link starts or ends inside it. Remove the link, or change the words.")
        case .changeInText(let wording, .footnoteLabel):
            String(localized: "“\(wording)” is in a footnote label, where mdoc can't replace it. Rename the footnote.")
        case .changeInText(let wording, .runsOn):
            String(localized: "“\(wording)” can't be replaced, because a letter or digit comes right after it. Put a space after it.")
        case .changeInText(let wording, .other):
            String(localized: "“\(wording)” is a name mdoc knows. Mark it by hand, or change it in the text.")
        case .excludedFromAI:
            String(localized: "This document is set to stay out of AI apps. Only mdoc on a computer changes that.")
        case .unreadable(let document?) where !document.title.isEmpty:
            String(localized: "mdoc can't open “\(document.title)”, so nobody knows which names are in it. Nothing leaves this Project until that document opens again or is deleted.")
        case .unreadable:
            String(localized: "mdoc can't open a document and doesn't know which Project it belongs to, so nobody knows which names are in it. Nothing leaves a Project for an AI until that document opens again or is deleted. Your own copies still work.")
        case .nameLost:
            String(localized: "One of this document's names can't be read, so its text can't be checked.")
        case .failed:
            String(localized: "Try again.")
        }
    }

    /// The one step that resolves it, where this phone can take it.
    /// `findsNames`: the phone runs the name detector. Below the floor no
    /// step looks for names again, so a text not checked since it changed
    /// has none there.
    func step(findsNames: Bool) -> Step? {
        switch self {
        case .namesToDecide(_, let proposals): proposals > 0 ? .replaceAndCopy(proposals) : .review
        case .notScanned, .notChecked: findsNames ? .findNames : nil
        case .kept: .review
        case .namesNotChecked: .namesChecked
        case .unreadable(let document?) where document.isDamaged: .showDamaged(document)
        case .notRead, .excludedFromAI, .failed, .aliasIsAName, .changeInText, .unreadable, .nameLost: nil
        }
    }

    /// The alert's other button: a question is cancelled, a refusal only
    /// acknowledged.
    var dismissTitle: String {
        self == .namesNotChecked ? String(localized: "Cancel") : String(localized: "OK")
    }
}
