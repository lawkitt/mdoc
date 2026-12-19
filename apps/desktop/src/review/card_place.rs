//! Where a name's card goes: clear of the name always, and of the table cell
//! or lines around it when the view has room.
use gpui::{Bounds, Pixels, Point, Size, point, px};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Side {
    Below,
    Above,
    Right,
    Left,
}

/// The card's corner at `at` (its bottom left when it hangs `up`), and how
/// tall it may grow there.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Place {
    pub side: Option<Side>,
    pub at: Point<Pixels>,
    pub up: bool,
    pub room: Pixels,
}

/// The least of a card worth showing: its name and a row, then scrolling.
const USABLE: Pixels = px(120.);

/// Between the card and the view's edge.
pub(crate) const MARGIN: Pixels = px(8.);

/// Place a card of size `card` for `name`, `around` it what should stay
/// readable, all in the coordinates of `view`, `gap` apart. `last` is the
/// side it has now.
pub(crate) fn place(
    name: Bounds<Pixels>,
    around: Bounds<Pixels>,
    view: Bounds<Pixels>,
    card: Size<Pixels>,
    gap: Pixels,
    last: Option<Side>,
) -> Place {
    // Taller than the view, it scrolls in all of the view's height.
    let card = Size {
        height: card.height.min(view.size.height - MARGIN * 2.),
        ..card
    };
    let (left, right) = (view.left() + MARGIN, view.right() - MARGIN - card.width);
    let (top, bottom) = (view.top() + MARGIN, view.bottom() - MARGIN - card.height);
    let right = right.max(left);
    let around = around.intersect(&view).union(&name.intersect(&view));
    let x = name.left().clamp(left, right);
    let y = name.top().min(bottom).max(top);
    let on = |side: Side| {
        let (x, y) = match side {
            Side::Below => (x, around.bottom() + gap),
            Side::Above => (x, around.top() - gap - card.height),
            Side::Right => (around.right() + gap, y),
            Side::Left => (around.left() - gap - card.width, y),
        };
        (x >= left && x <= right && y >= top && y <= bottom).then(|| {
            let up = side == Side::Above;
            let y = if up { y + card.height } else { y };
            Place {
                side: Some(side),
                at: point(x, y),
                up,
                room: if up {
                    y - top
                } else {
                    view.bottom() - MARGIN - y
                },
            }
        })
    };
    let sides = [Side::Below, Side::Above, Side::Right, Side::Left];
    if let Some(place) = (last.into_iter().chain(sides)).find_map(on) {
        return place;
    }
    // No room clear of it all: the spot that hides the least, never the name.
    let (below, above) = (name.bottom() + gap, name.top() - gap - card.height);
    let spots = [below, above, top, bottom]
        .into_iter()
        .flat_map(|y| [x, right, left].map(|x| point(x, y)))
        .filter(|at| at.y >= top && at.y <= bottom)
        .map(|at| Bounds::new(at, card))
        .filter(|spot| !spot.intersects(&name));
    let hidden = |spot: &Bounds<Pixels>| {
        let over = spot.intersect(&around).size;
        f32::from(over.width.max(px(0.))) * f32::from(over.height.max(px(0.)))
    };
    if let Some(spot) = spots.min_by(|a, b| hidden(a).total_cmp(&hidden(b))) {
        return Place {
            side: None,
            at: spot.origin,
            up: false,
            room: view.bottom() - MARGIN - spot.top(),
        };
    }
    // Not even that: on the roomier side of the name, scrolling, and over
    // the name's end there only as far as a usable card needs.
    let least = USABLE.min(card.height);
    let (from, until) = (view.top() + MARGIN, view.bottom() - MARGIN);
    let (under, over) = (until - name.bottom() - gap, name.top() - gap - from);
    let up = over > under;
    let room = under.max(over).max(least);
    Place {
        side: None,
        at: point(x, if up { from + room } else { until - room }),
        up,
        room,
    }
}
