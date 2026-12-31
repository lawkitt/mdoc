import MdocFFI
import SwiftUI

/// Identities' rows (docs/specs/mobile.md, Identities): the line a name shows,
/// what a tap, a swipe and a long press do, and in Select the ≡ handle.
extension IdentitiesView {
    /// VoiceOver's action that flips a name: Keep all for a replaced one,
    /// or Not a name where no Keep is offered (#1914), else Replace all.
    /// As the long press's menu, it says where fewer places change.
    private func flip(_ identity: Identity) -> String {
        guard identity.state == .replaced else { return String(localized: "Replace all") }
        return model.offersKeep ? keepAll(identity) : notAName(identity)
    }

    private func keepAll(_ identity: Identity) -> String {
        let fewer = model.fewer(ofName: identity.id)
        return fewer.map(DocumentViewModel.keepText) ?? String(localized: "Keep all")
    }

    /// VoiceOver's hint on the state button: what a tap does, which is
    /// nothing on a replaced name where no Keep is offered.
    private func stateHint(_ identity: Identity) -> String {
        guard identity.state == .replaced else { return String(localized: "Replaces every mention.") }
        guard model.offersKeep else { return "" }
        switch model.fewer(ofName: identity.id) {
        case nil: return String(localized: "Keeps every mention.")
        case 1?: return String(localized: "Keeps 1 place.")
        case let places?: return String(localized: "Keeps \(places) places.")
        }
    }

    private func notAName(_ identity: Identity) -> String {
        DocumentViewModel.notANameText(model.fewer(ofName: identity.id))
    }

    func row(_ identity: Identity) -> some View {
        let selected = selection.contains(identity.id)
        let line = rowLine(identity, selected: selected)
            .padding(.vertical, Space.xxs)
            .contentShape(Rectangle())
            .onTapGesture {
                if selecting {
                    if selected { selection.remove(identity.id) } else { selection.insert(identity.id) }
                    Haptics.selection()
                } else {
                    onOpen(identity.id)
                }
            }
            .accessibilityElement(children: .combine)
            .accessibilityLabel(Text(Self.spoken(identity)))
            .accessibilityAddTraits(selecting ? (selected ? [.isSelected, .isButton] : .isButton) : .isButton)
            .accessibilityHint(Text(selecting ? "Selects it." : "Opens it in the review bar."))
            .accessibilityAction(named: Text(verbatim: flip(identity))) {
                if identity.state == .replaced && !model.offersKeep {
                    model.notAName(identities: [identity.id])
                } else {
                    toggle(identity)
                }
            }
            .accessibilityAction(named: Text("Review this identity")) { onReview(.identity(identity.id)) }
            .accessibilityActions {
                if model.hasSameAs(identity) {
                    Button("Same as…") { onPickSameAs(identity.id) }
                }
            }
            .accessibilityIdentifier("identity-row")
        // One line in and out of Select: as two branches its text would
        // cross-fade, drawn twice and offset, as Select's ticks slid in
        // (ADR 0116). In Select the ≡ handle takes the state mark's place:
        // an element of its own beside the row's, for VoiceOver.
        return HStack(spacing: Space.s) {
            line
            if selecting {
                dragHandle(identity)
            }
        }
        .accessibilityElement(children: .contain)
        .modifier(DragMergeRow(
            id: identity.id, lifted: drag?.dragged == identity.id, targeted: drag?.target == identity.id,
            tracking: dragTracking))
        .listRowBackground(selected ? Palette.accent.opacity(0.08) : Color.clear)
        .listRowInsets(EdgeInsets(top: Space.xxs, leading: Space.m, bottom: Space.xxs, trailing: Space.xs))
        // Left only: Replace outermost, then Same as… and Keep. No full
        // swipe: with one, swiping a row with its actions showing back to
        // the right ran Replace (UIKit), and Keep sends the original to the
        // AI (ADR 0106). A swipe right is the drawer's close (ADR 0115). In
        // Select none, nor the long press's menu: a row there ticks, and
        // its ≡ handle drags.
        .swipeActions(edge: .trailing, allowsFullSwipe: false) {
            if !selecting {
                if identity.state != .replaced {
                    Button("Replace") { decide(identity, .replace) }
                        .tint(Palette.swipeAccent)
                }
                if model.hasSameAs(identity) {
                    Button("Same as…") { onPickSameAs(identity.id) }
                        .tint(.indigo)
                }
                if model.offersKeep {
                    Button("Keep") { decide(identity, .keep) }
                        .tint(.gray)
                }
            }
        }
        .contextMenu {
            if !selecting {
                Button {
                    onReview(.identity(identity.id))
                } label: {
                    Label("Review this identity", systemImage: "rectangle.stack")
                }
                if identity.state != .replaced {
                    Button {
                        decide(identity, .replace)
                    } label: {
                        Label("Replace all", systemImage: "eye.slash")
                    }
                }
                if model.offersKeep {
                    Button {
                        decide(identity, .keep)
                    } label: {
                        Label(keepAll(identity), systemImage: "eye")
                    }
                }
                if model.hasSameAs(identity) {
                    Button {
                        onPickSameAs(identity.id)
                    } label: {
                        Label("Same as…", systemImage: "link")
                    }
                }
                // Not a name (ADR 0122), for the whole identity.
                Button {
                    model.notAName(identities: [identity.id])
                } label: {
                    Label(notAName(identity), systemImage: "tag.slash")
                }
            }
        }
    }

    /// A row's line: Select's tick, the category, the name, its alias and
    /// other spellings ("Same as PERSON_1" while a drag is over it), and the
    /// state mark outside Select. The lifted copy draws the same line, with
    /// `hint` in the alias line's place.
    func rowLine(_ identity: Identity, selected: Bool, hint: String? = nil) -> some View {
        let dropHint = hint ?? dropHint(on: identity)
        return HStack(spacing: Space.s) {
            if selecting {
                Image(systemName: selected ? "checkmark.circle.fill" : "circle")
                    .font(.title3)
                    .foregroundStyle(selected ? Palette.accent : Color.secondary)
                    .accessibilityHidden(true)
            }
            Image(systemName: identity.category.symbol)
                .foregroundStyle(identity.category.color)
                .frame(width: 24)
                .accessibilityHidden(true)
            VStack(alignment: .leading, spacing: 2) {
                // Plain word wrap: iOS 26 hyphenates a Text mid-word
                // ("example.-com").
                UnhyphenatedText(identity.primaryWording)
                HStack(spacing: Space.xs) {
                    if !identity.alias.isEmpty {
                        UnhyphenatedText(identity.alias, style: .footnote, monospaced: true, color: .secondaryLabel)
                            .fixedSize()
                    }
                    if identity.mentionCount > 1 {
                        Text("\(identity.mentionCount)×")
                            .font(Typography.caption)
                            .foregroundStyle(Color(uiColor: .secondaryLabel))
                            .fixedSize()
                    }
                    // Its other spellings, in grey.
                    let others = identity.variants.filter { $0 != identity.primaryWording }
                    if !others.isEmpty {
                        Text(verbatim: "· " + others.joined(separator: ", "))
                            .font(Typography.caption)
                            .foregroundStyle(Color(uiColor: .secondaryLabel))
                            .lineLimit(1)
                    }
                }
                // A drag over the row: "Same as PERSON_1" in its place, as
                // wide as the row, not the alias.
                .frame(maxWidth: .infinity, alignment: .leading)
                .opacity(dropHint == nil ? 1 : 0)
                .overlay(alignment: .leading) {
                    if let dropHint { DropHintLabel(text: dropHint) }
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            if !selecting {
                Button {
                    toggle(identity)
                } label: {
                    StateButtonLabel(state: identity.state, tint: identity.category.color)
                        .id(identity.state)
                        .transition(markTransition)
                }
                .buttonStyle(.plain)
                .accessibilityLabel(Text(ReviewDetails.stateName(identity.state)))
                .accessibilityHint(Text(verbatim: stateHint(identity)))
                .accessibilityIdentifier("identity-state")
            }
        }
    }

    private func toggle(_ identity: Identity) {
        deciding([identity.id]) { model.toggle(identity) }
    }
}
