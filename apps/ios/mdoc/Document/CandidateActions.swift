import Foundation
import MdocFFI

/// What can be done to a name, by its state (ADR 0098, 0101). The long
/// press's menu, the card's buttons and the hardware keys all take their
/// actions from here, so they can't disagree (#678).
enum CandidateAction: Hashable {
    case replace
    case keep
    /// Replace this mention only, from the long press.
    case replaceThisOne
    case keepInstead
    case replaceInstead
    /// The next undecided name, or Done.
    case next
    /// Same as…: a submenu of identities, or the searchable picker past
    /// eight (`DocumentViewModel.sameAsListLimit`).
    case sameAs
    /// Change category: a submenu of the other categories.
    case changeCategory
    /// Fix the words (ADR 0114): handles on the name in the text.
    case fixWords
    /// Not a name (ADR 0122): the mark comes off with no trace.
    case notAName
    /// A mention in doubt (#2043): the known person's, or someone else's.
    case samePerson, differentPerson
}

/// A hardware key the review bar answers (ADR 0098).
enum ReviewKey: Hashable {
    /// Return: the card's replace, or Next once replaced.
    case `return`
    /// K: the card's keep.
    case keep
}

extension CandidateAction {
    /// The decisions a name in `state` offers: Replace and Keep while
    /// proposed, else the other choice ("instead"). Where no Keep is
    /// offered (in a Project, #1914), Not a name takes Keep's place; a name
    /// kept before stays reviewable, with Replace instead.
    static func decisions(for state: MentionState, keeps: Bool = true) -> [CandidateAction] {
        switch state {
        case .proposed: keeps ? [.replace, .keep] : [.replace, .notAName]
        case .replaced: keeps ? [.keepInstead] : [.notAName]
        case .kept: [.replaceInstead]
        }
    }

    /// The decision's outcome, when it is one.
    var decision: Decision? {
        switch self {
        case .replace, .replaceThisOne, .replaceInstead: .replace
        case .keep, .keepInstead: .keep
        case .next, .sameAs, .changeCategory, .fixWords, .notAName, .samePerson, .differentPerson: nil
        }
    }
}

extension DocumentViewModel {
    /// Whether a name may be kept: in an Unfiled document only. In a
    /// Project any Keep stops the document from leaving, so none is
    /// offered there, by the card, the menus, K or Select (#1914).
    var offersKeep: Bool { snapshot.projectID == nil }

    /// Past this many identities Same as… opens a searchable list instead of
    /// a menu (ADR 0098).
    static let sameAsListLimit = 8

    /// The long press's actions on a name, in menu order: its decisions
    /// (with Just this one while proposed), Same as… when there is another
    /// identity and the name is not kept, Change category, then Fix the
    /// words (ADR 0114), and last Not a name (ADR 0122). A replaced name's
    /// original wording is the menu's header (`CandidateMenu`); a forgotten
    /// name's is its alias, and it has no words to fix (#1732). A mention
    /// in doubt has its two answers first, then what can be done to it alone.
    func actions(for candidate: Candidate) -> [CandidateAction] {
        if candidate.doubt != nil { return [.samePerson, .differentPerson] + doubtActions }
        var actions = CandidateAction.decisions(for: candidate.state, keeps: offersKeep)
            .filter { $0 != .notAName }
        if candidate.state == .proposed { actions.append(.replaceThisOne) }
        if candidate.state != .kept && !sameAsTargets(for: candidate).all.isEmpty {
            actions.append(.sameAs)
        }
        actions.append(.changeCategory)
        if !candidate.isForgotten { actions.append(.fixWords) }
        actions.append(.notAName)
        return actions
    }

    /// A mention in doubt, left unanswered: kept, or no name at all. Same
    /// as… and Adjust Words would take the surname alone, not the full name
    /// the card shows; they come with the answer.
    var doubtActions: [CandidateAction] {
        (offersKeep ? [.keep] : []) + [.notAName]
    }

    /// The card's two buttons beside Undo: Keep and Replace (filled) while
    /// proposed, else the other choice and Next (filled); a mention in
    /// doubt's two answers, neither filled.
    func cardActions(for candidate: Candidate) -> (other: CandidateAction, filled: CandidateAction) {
        if candidate.doubt != nil { return (.differentPerson, .samePerson) }
        let decisions = CandidateAction.decisions(for: candidate.state, keeps: offersKeep)
        return decisions.count > 1 ? (decisions[1], decisions[0]) : (decisions[0], .next)
    }

    /// What a key does on the card: Return replaces, or goes Next once
    /// replaced; K keeps, and does nothing on a kept name. Neither answers
    /// whose name a mention is.
    func keyAction(_ key: ReviewKey, for candidate: Candidate) -> CandidateAction? {
        guard candidate.doubt == nil else { return nil }
        let decisions = CandidateAction.decisions(for: candidate.state, keeps: offersKeep)
        switch key {
        case .return: return decisions.first { $0.decision == .replace } ?? .next
        case .keep: return decisions.first { $0.decision == .keep }
        }
    }

    /// Runs `action` on the card under review, in the bar's scope.
    func perform(_ action: CandidateAction) {
        switch action {
        case .replace, .keep, .keepInstead, .replaceInstead:
            if let decision = action.decision { decideCurrent(decision) }
        case .replaceThisOne:
            setScope(.this)
            decideCurrent(.replace)
        case .next:
            goToNextUndecided()
        case .fixWords:
            if let id = reviewing { beginFixWords(id) }
        case .notAName:
            notAName()
        case .samePerson, .differentPerson:
            answerDoubt(same: action == .samePerson)
        case .sameAs, .changeCategory:
            // Submenus: their choices run `sameAs` and `setCategory`.
            break
        }
    }

    /// A long-press menu's choice on `id`: the bar goes onto it in scope
    /// All (This one for Just this one) and then acts, as the card would.
    func perform(_ action: CandidateAction, fromMenuOn id: CandidateID) {
        prepareMenuChoice(on: id)
        perform(action)
    }

    /// The menu's Same as… target.
    func sameAs(_ target: IdentityID, fromMenuOn id: CandidateID) {
        prepareMenuChoice(on: id)
        sameAs(target)
    }

    /// The menu's other category.
    func setCategory(_ category: Category, fromMenuOn id: CandidateID) {
        prepareMenuChoice(on: id)
        setCategory(category)
    }

    /// The menu's Same as… past eight identities: the bar onto the name,
    /// before the picker opens.
    func openSameAsList(fromMenuOn id: CandidateID) {
        prepareMenuChoice(on: id)
    }

    /// The long press opened a name's menu: its hint is no longer needed.
    func menuOpened(on id: CandidateID) {
        learn(.longPress)
    }

    private func prepareMenuChoice(on id: CandidateID) {
        updateReview {
            $0.select(id)
            $0.setScope(.all)
        }
    }
}
