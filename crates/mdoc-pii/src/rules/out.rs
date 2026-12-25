//! The one way out: the text as others get it, and the
//! record of whom each alias in it stands for.
use super::{
    Copy, Document, Project, Proposal, Refused, Way,
    open::{kept, real},
    records::{Left, PlaceId, Sent, State},
};
use crate::Category;
use std::{ops::Range, sync::LazyLock};

/// A text's own words that a reader could take for an alias.
static SAYS: LazyLock<regex::Regex> = LazyLock::new(|| {
    regex::Regex::new(r"(\p{L}+(?:_\p{L}+)*)\\?_([0-9]+)").expect("a valid pattern")
});

impl Project<'_> {
    /// The text of `d`, or `part` of it, that leaves by `way`. An alias that
    /// `part` cuts goes whole. The user's own copies are never refused.
    pub fn let_out(
        &self,
        d: &mut Document,
        way: Way,
        part: Option<Range<usize>>,
    ) -> Result<(String, Copy), Refused> {
        // `part` is of the text as the user saw it.
        let part = part.map(|part| {
            let part = d.state.whole(part);
            real(&d.state, part.start.into())..real(&d.state, part.end.into())
        });
        self.refresh(d);
        if way != Way::ByHand {
            self.ready(d)?;
        }
        let range = part.map_or(0..d.state.text.len(), |part| {
            d.state.shown(&kept(&d.state, &part))
        });
        let copy = Copy {
            document: Some(d.id.clone()),
            project: self.id.map(str::to_owned),
            way,
            aliases: sent(&d.state, &range),
        };
        Ok((d.state.text[range].to_owned(), copy))
    }

    /// Whether `d` may leave by any other way than the user's own copies.
    pub fn ready(&self, d: &Document) -> Result<(), Refused> {
        if d.state.needs_scan {
            return Err(Refused::NeedsScan);
        }
        if !self.proposals(d).is_empty() {
            return Err(Refused::Undecided);
        }
        let kept = d
            .state
            .left
            .iter()
            .any(|left| matches!(left.how, Left::Keep(_)));
        if kept && self.id.is_some() {
            return Err(Refused::Kept);
        }
        match self.label_says(d) {
            Some(number) => Err(Refused::LabelSaysName(number)),
            None => Ok(()),
        }
    }

    /// Replace Known Names in Clipboard: `text` with what the Project knows
    /// replaced. Someone new in it ("Daniel Hart", with Maya Hart known) is
    /// known to the Project from here on.
    pub fn clipboard(&mut self, text: &str) -> Result<(String, Copy), Refused> {
        let mut d = Document::new("", text);
        // Only known names are replaced there.
        d.state.needs_scan = false;
        // Accepting can leave the rest of a longer one to ask about.
        let mut was = None;
        while was.as_ref() != Some(&d.state) {
            was = Some(d.state.clone());
            let asked = Proposal::for_all(self.proposals(&d));
            let known: Vec<_> = self.names.iter().map(|(number, _)| number).collect();
            self.accept(&mut d, &asked)?;
            for place in &d.state.places {
                if let Some(words) = place
                    .words
                    .as_ref()
                    .filter(|_| !known.contains(&place.number))
                {
                    self.hold(place.number, words);
                }
            }
        }
        let ordinary = self
            .proposals(&d)
            .into_iter()
            .filter(|asked| asked.ordinary);
        let ordinary: Vec<_> = ordinary.map(|asked| asked.range).collect();
        self.leave(&mut d, &ordinary, Left::NotAName)?;
        let (text, mut copy) = self.let_out(&mut d, Way::Clipboard, None)?;
        copy.document = None;
        Ok((text, copy))
    }
}

/// The aliases in `range` of the text, and its own words that read like one.
fn sent(state: &State, range: &Range<usize>) -> Vec<Sent> {
    fn of<'a>(all: &'a mut Vec<Sent>, label: &str, number: u64) -> &'a mut Sent {
        let label = label.to_uppercase();
        let at = all
            .iter()
            .position(|sent| sent.number == number && sent.label == label);
        let at = at.unwrap_or_else(|| {
            let stood: Vec<(u64, PlaceId)> = Vec::new();
            all.push(Sent {
                label,
                number,
                stood,
                own: false,
                own_loose: false,
            });
            all.len() - 1
        });
        &mut all[at]
    }
    let mut all: Vec<Sent> = Vec::new();
    let mut ends = Vec::new();
    for place in state
        .places
        .iter()
        .filter(|p| range.start <= p.range.start && p.range.end <= range.end)
    {
        let alias = &state.text[place.range.clone()];
        if let Some((label, number)) = alias.rsplit_once('_')
            && let Ok(number) = number.parse()
        {
            of(&mut all, label, number)
                .stood
                .push((place.number, place.id));
        }
        ends.push(place.range.end - range.start);
    }
    let text = &state.text[range.clone()];
    // Also "PERSON_1" with a digit typed after it.
    for said in SAYS.captures_iter(text) {
        let (Some(all_of_it), Ok(number)) = (said.get(0), said[2].parse()) else {
            continue;
        };
        if !ends.contains(&all_of_it.end()) {
            let word = said[1].to_uppercase();
            let token = (Category::ALL.iter().map(|c| c.token())).find(|t| word.ends_with(t));
            if let Some(token) = token {
                of(&mut all, token, number).own = true;
            }
            if token != Some(&word[..]) {
                of(&mut all, "", number).own = true;
            }
        }
    }
    for (at, category, number) in loose(text) {
        if !ends.contains(&at.end) {
            of(&mut all, category.token(), number).own_loose = true;
        }
    }
    all
}

/// The loose spellings of a category's alias in `text`: "Person 1",
/// "person-1". Those with `_` are read by their number.
pub(super) fn loose(text: &str) -> Vec<(Range<usize>, Category, u64)> {
    let mut found = Vec::new();
    for (at, separator) in text.match_indices([' ', '-', '\u{a0}']) {
        let digits = &text[at + separator.len()..];
        let len = digits.len()
            - digits
                .trim_start_matches(|c: char| c.is_ascii_digit())
                .len();
        let end = at + separator.len() + len;
        if len == 0 || len > 9 {
            continue;
        }
        let token = Category::ALL.into_iter().find_map(|category| {
            let start = at.checked_sub(category.token().len())?;
            let word = text.get(start..at)?;
            word.eq_ignore_ascii_case(category.token())
                .then_some((start, category))
        });
        if let Some((start, category)) = token
            && crate::restore::alias_stands(text, &(start..end))
            && let Ok(number) = digits[..len].parse()
        {
            found.push((start..end, category, number));
        }
    }
    found
}
