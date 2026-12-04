//! A row that shares its room in turn: one child gives way first,
//! down to its narrowest, so another, its lead, stays whole; a lead that
//! cannot fit even then is cut, and the first gets its room back down to
//! a readable lead: a toolbar's title and search field. A lead that must
//! never be cut, a setting's label beside its menu, is a
//! [`ShareRow::lead_wrapping`]: it lines up in its column, keeps a longer
//! line up to a share of the row, and wraps past that.
//!
//! ```ignore
//! primitives::share_row()
//!     .lead(primitives::text_ellipsis(title, &theme).width(Length::Shrink), 120.0)
//!     .fill(drag_region)
//!     .push(back_and_forward)
//!     .give_way(search_field, 180.0, 300.0)
//!     .spacing(theme.spacing().md)
//! ```
//!
//! The lead is as wide as it asks, and must cut itself to the width it is
//! given (`text_ellipsis` does). The children sit left to right in the
//! order they were added, centred on the row's height, `spacing` apart;
//! the fill takes what the others leave, with no gap before it (it is the
//! gap). Without a fill, what is left stays at the end.

use iced::advanced::layout::{self, Layout};
use iced::advanced::widget::{tree, Operation, Tree, Widget};
use iced::advanced::{mouse, overlay, renderer, Clipboard, Shell};
use iced::{Element, Event, Length, Point, Rectangle, Size, Vector};

/// How [`split`] shares the room: the lead, what is left over, and the
/// child that gives way.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Split {
    pub lead: f32,
    pub free: f32,
    pub give_way: f32,
}

/// Shares `room` between a lead that asks for `wanted` and a child from
/// `give_way_min` to `give_way_max` wide (`f32::INFINITY` for no widest).
/// 1. The lead fits whole beside the widest: both are whole, the rest is
///    free.
/// 2. It fits whole beside a narrower one: that one takes what is left, so
///    it narrows only as much as the lead needs.
/// 3. It cannot fit whole: the other goes back toward its widest, leaving
///    the lead `lead_min` at least, and the lead is cut to the rest.
///
/// Under `give_way_min` of room, the child that gives way gets all of it
/// and the lead none.
pub fn split(room: f32, wanted: f32, give_way_min: f32, give_way_max: f32, lead_min: f32) -> Split {
    let room = room.max(0.0);
    let wanted = wanted.max(0.0);
    let (lead, give_way) = if wanted + give_way_max <= room {
        (wanted, give_way_max)
    } else if wanted + give_way_min <= room {
        (wanted, room - wanted)
    } else {
        let give_way = (room - lead_min)
            .clamp(give_way_min, give_way_max)
            .min(room);
        (room - give_way, give_way)
    };
    Split {
        lead,
        free: room - lead - give_way,
        give_way,
    }
}

/// Shares `room` for a lead that is never cut ([`ShareRow::lead_wrapping`]),
/// whose one line is `wanted` wide:
/// 1. It fits its `column` of the room: it takes the column, so it lines
///    up with the rows above and below.
/// 2. It is wider, but fits `max_share` of the room with the other child
///    at `give_way_min` at least: it keeps its width, on one line.
/// 3. Past that: it takes its column again, and wraps in it.
///
/// The other child takes the rest, up to `give_way_max`.
pub fn wrap_split(
    room: f32,
    wanted: f32,
    column: f32,
    max_share: f32,
    give_way_min: f32,
    give_way_max: f32,
) -> Split {
    let room = room.max(0.0);
    let column = room * column;
    let lead = if wanted > column && wanted <= (room * max_share).min(room - give_way_min) {
        wanted
    } else {
        column
    };
    let give_way = (room - lead).min(give_way_max).max(0.0);
    Split {
        lead,
        free: room - lead - give_way,
        give_way,
    }
}

/// A [`share_row`] being built.
pub fn share_row<'a, Message>() -> ShareRow<'a, Message> {
    ShareRow {
        children: Vec::new(),
        roles: Vec::new(),
        probe: false,
        spacing: 0.0,
    }
}

/// What a child of a [`ShareRow`] does with the room.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Role {
    Lead { min: f32 },
    WrappingLead { column: f32, max_share: f32 },
    GiveWay { min: f32, max: f32 },
    Fill,
    Own,
}

/// See [`share_row`] and the module's doc.
pub struct ShareRow<'a, Message> {
    /// The children in their order, then the wrapping lead's probe, if
    /// any (measured, never laid out in the row nor drawn). The row's
    /// layout has `roles.len()` children, so every zip with it skips the
    /// probe: walk `children` with the layout, never alone.
    children: Vec<Element<'a, Message>>,
    roles: Vec<Role>,
    probe: bool,
    spacing: f32,
}

impl<'a, Message> ShareRow<'a, Message> {
    fn with(mut self, child: impl Into<Element<'a, Message>>, role: Role) -> Self {
        // The probe stays last.
        let at = self.roles.len();
        self.children.insert(at, child.into());
        self.roles.push(role);
        self
    }

    fn is_lead(role: &Role) -> bool {
        matches!(role, Role::Lead { .. } | Role::WrappingLead { .. })
    }

    /// The child kept whole as long as it can be, cut last, never under
    /// `min` while the other one has room to give. One per row.
    pub fn lead(self, child: impl Into<Element<'a, Message>>, min: f32) -> Self {
        assert!(!self.has(Self::is_lead), "one lead per row");
        self.with(child, Role::Lead { min })
    }

    /// A lead that is never cut, a setting's label: it takes its `column`
    /// of the room (`0.4`, so it lines up with the rows around it) while
    /// its one line fits there; a longer one keeps its width on one line
    /// up to `max_share` of the room, with the other child at its
    /// narrowest; past that it takes its column again and wraps. `probe`
    /// is the lead's one line, measured and never drawn (the label alone,
    /// without a description under it). See [`wrap_split`]. One lead per
    /// row.
    pub fn lead_wrapping(
        mut self,
        child: impl Into<Element<'a, Message>>,
        probe: impl Into<Element<'a, Message>>,
        column: f32,
        max_share: f32,
    ) -> Self {
        assert!(!self.has(Self::is_lead), "one lead per row");
        assert!(
            (0.0..=max_share).contains(&column) && max_share <= 1.0,
            "column and max_share are shares of the row, column first"
        );
        self.children.push(probe.into());
        self.probe = true;
        self.with(child, Role::WrappingLead { column, max_share })
    }

    /// The child that gives way first, from `max` down to `min`. One per
    /// row.
    pub fn give_way(self, child: impl Into<Element<'a, Message>>, min: f32, max: f32) -> Self {
        assert!(min <= max, "the range is reversed");
        assert!(
            !self.has(|role| matches!(role, Role::GiveWay { .. })),
            "one child gives way per row"
        );
        self.with(child, Role::GiveWay { min, max })
    }

    /// The child that takes what the others leave. One per row at most.
    pub fn fill(self, child: impl Into<Element<'a, Message>>) -> Self {
        assert!(!self.has(|role| *role == Role::Fill), "one fill per row");
        self.with(child, Role::Fill)
    }

    /// A child as wide as it is: `Shrink` or a fixed width, never `Fill`
    /// (it would take the whole row).
    pub fn push(self, child: impl Into<Element<'a, Message>>) -> Self {
        let child = child.into();
        debug_assert!(
            !matches!(
                child.as_widget().size().width,
                Length::Fill | Length::FillPortion(_)
            ),
            "a pushed child fills: use .fill"
        );
        self.with(child, Role::Own)
    }

    /// The gap between two children (none before the fill).
    pub fn spacing(mut self, spacing: f32) -> Self {
        self.spacing = spacing;
        self
    }

    fn has(&self, test: impl Fn(&Role) -> bool) -> bool {
        self.roles.iter().any(test)
    }

    /// The gap before child `index`.
    fn gap_before(&self, index: usize) -> f32 {
        if index == 0 || self.roles[index] == Role::Fill {
            0.0
        } else {
            self.spacing
        }
    }
}

impl<Message> Widget<Message, iced::Theme, iced::Renderer> for ShareRow<'_, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::stateless()
    }

    fn state(&self) -> tree::State {
        tree::State::None
    }

    fn children(&self) -> Vec<Tree> {
        self.children.iter().map(Tree::new).collect()
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(&self.children);
    }

    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Shrink)
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &iced::Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let limits = limits.width(Length::Fill).height(Length::Shrink);
        let width = limits.max().width;
        let height = limits.max().height;
        let count = self.roles.len();
        let mut lay = |this: &mut Self, index: usize, min: Size, max: Size| {
            this.children[index].as_widget_mut().layout(
                &mut tree.children[index],
                renderer,
                &layout::Limits::new(min, max),
            )
        };

        // The children as wide as they are come first; the room is what
        // they and the gaps leave.
        let open = Size::new(width, height);
        let mut nodes: Vec<Option<layout::Node>> = (0..count).map(|_| None).collect();
        let mut room = width - (0..count).map(|i| self.gap_before(i)).sum::<f32>();
        let own: Vec<usize> = (0..count)
            .filter(|&index| self.roles[index] == Role::Own)
            .collect();
        for index in own {
            let node = lay(self, index, Size::ZERO, open);
            room -= node.size().width;
            nodes[index] = Some(node);
        }

        // The lead, offered the whole room, keeps only the width it needs;
        // when the split cuts it, it is laid out again at the width left.
        // A wrapping lead is measured by its probe and laid out once, at
        // its share.
        let lead = self.roles.iter().position(Self::is_lead);
        let give_way = self
            .roles
            .iter()
            .position(|role| matches!(role, Role::GiveWay { .. }));
        let wrapping = match lead.map(|index| self.roles[index]) {
            Some(Role::WrappingLead { column, max_share }) => Some((column, max_share)),
            _ => None,
        };
        let wanted = lead.map(|index| {
            if wrapping.is_some() {
                let probe = self.children.len() - 1;
                return lay(self, probe, Size::ZERO, open).size().width;
            }
            let node = lay(self, index, Size::ZERO, Size::new(room.max(0.0), height));
            let wanted = node.size().width;
            nodes[index] = Some(node);
            wanted
        });
        let lead_min = match lead.map(|index| self.roles[index]) {
            Some(Role::Lead { min }) => min,
            _ => 0.0,
        };
        // Without a child that gives way, the lead has the whole room.
        let (give_way_min, give_way_max) = match give_way.map(|index| self.roles[index]) {
            Some(Role::GiveWay { min, max }) => (min, max),
            _ => (0.0, 0.0),
        };
        let shares = match wrapping {
            Some((column, max_share)) => wrap_split(
                room,
                wanted.unwrap_or(0.0),
                column,
                max_share,
                give_way_min,
                give_way_max,
            ),
            None => split(
                room,
                wanted.unwrap_or(0.0),
                give_way_min,
                give_way_max,
                lead_min,
            ),
        };
        if let (Some(index), Some(wanted)) = (lead, wanted) {
            if wrapping.is_some() {
                nodes[index] = Some(lay(
                    self,
                    index,
                    Size::new(shares.lead, 0.0),
                    Size::new(shares.lead, height),
                ));
            } else if shares.lead < wanted {
                nodes[index] = Some(lay(self, index, Size::ZERO, Size::new(shares.lead, height)));
            }
        }
        if let Some(index) = give_way {
            nodes[index] = Some(lay(
                self,
                index,
                Size::new(shares.give_way, 0.0),
                Size::new(shares.give_way, height),
            ));
        }

        let row_height = nodes
            .iter()
            .flatten()
            .map(|node| node.size().height)
            .fold(0.0, f32::max);
        if let Some(index) = self.roles.iter().position(|role| *role == Role::Fill) {
            let free = Size::new(shares.free, row_height);
            nodes[index] = Some(lay(self, index, free, free));
        }

        // Left to right; each child centred on the row's height.
        let mut x = 0.0;
        let placed = nodes
            .into_iter()
            .enumerate()
            .map(|(index, node)| {
                let node = node.expect("every child is laid out");
                x += self.gap_before(index);
                let y = (row_height - node.size().height) / 2.0;
                let node = node.move_to(Point::new(x, y));
                x += node.size().width;
                node
            })
            .collect();
        layout::Node::with_children(Size::new(width, row_height), placed)
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &iced::Renderer,
        operation: &mut dyn Operation,
    ) {
        operation.container(None, layout.bounds());
        operation.traverse(&mut |operation| {
            for ((child, state), layout) in self
                .children
                .iter_mut()
                .zip(&mut tree.children)
                .zip(layout.children())
            {
                child
                    .as_widget_mut()
                    .operate(state, layout, renderer, operation);
            }
        });
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &iced::Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        for ((child, state), layout) in self
            .children
            .iter_mut()
            .zip(&mut tree.children)
            .zip(layout.children())
        {
            child.as_widget_mut().update(
                state, event, layout, cursor, renderer, clipboard, shell, viewport,
            );
        }
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &iced::Renderer,
    ) -> mouse::Interaction {
        self.children
            .iter()
            .zip(&tree.children)
            .zip(layout.children())
            .map(|((child, state), layout)| {
                child
                    .as_widget()
                    .mouse_interaction(state, layout, cursor, viewport, renderer)
            })
            .max()
            .unwrap_or_default()
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut iced::Renderer,
        theme: &iced::Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        for ((child, state), layout) in self
            .children
            .iter()
            .zip(&tree.children)
            .zip(layout.children())
        {
            child
                .as_widget()
                .draw(state, renderer, theme, style, layout, cursor, viewport);
        }
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &iced::Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, iced::Theme, iced::Renderer>> {
        overlay::from_children(
            &mut self.children,
            tree,
            layout,
            renderer,
            viewport,
            translation,
        )
    }
}

impl<'a, Message: 'a> From<ShareRow<'a, Message>> for Element<'a, Message> {
    fn from(row: ShareRow<'a, Message>) -> Self {
        Element::new(row)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::internal::test_support::renderer;
    use iced::widget::Space;

    const MIN: f32 = 180.0;
    const MAX: f32 = 300.0;
    const LEAD: f32 = 200.0;

    fn share(room: f32, wanted: f32) -> Split {
        split(room, wanted, MIN, MAX, LEAD)
    }

    #[test]
    fn a_short_lead_keeps_all_it_asks_for_and_the_other_stays_at_its_widest() {
        let shares = share(900.0, 120.0);
        assert_eq!(shares.lead, 120.0);
        assert_eq!(shares.give_way, MAX);
        assert_eq!(shares.free, 480.0);
        // Exactly fitting beside the widest.
        let shares = share(500.0, 200.0);
        assert_eq!(
            (shares.lead, shares.give_way, shares.free),
            (200.0, MAX, 0.0)
        );
    }

    #[test]
    fn the_other_narrows_only_as_much_as_the_lead_needs_to_be_whole() {
        // 400 of room: the lead wants 150, the other would take 300.
        let shares = share(400.0, 150.0);
        assert_eq!(shares.lead, 150.0, "the lead is whole");
        assert_eq!(shares.give_way, 250.0, "the other narrowed to what is left");
        assert_eq!(shares.free, 0.0);
        // Down to its narrowest, never below what the lead leaves.
        let shares = share(400.0, 220.0);
        assert_eq!((shares.lead, shares.give_way), (220.0, MIN));
        for wanted in [0.0, 100.0, 150.0, 220.0] {
            let shares = share(400.0, wanted);
            assert!(
                shares.lead >= wanted && shares.give_way >= MIN,
                "{shares:?}"
            );
        }
    }

    #[test]
    fn a_lead_that_cannot_fit_whole_is_cut_and_the_other_gets_its_room_back() {
        // 700 of room, a lead that wants 650: even the narrowest other
        // leaves 520, so the lead is cut; the other returns to its widest.
        let shares = share(700.0, 650.0);
        assert_eq!(
            (shares.lead, shares.give_way, shares.free),
            (400.0, MAX, 0.0)
        );
        // Less room: the other keeps what leaves the lead its floor.
        let shares = share(430.0, 600.0);
        assert_eq!((shares.lead, shares.give_way), (LEAD, 230.0));
        // Little room: the other at its narrowest, the lead the rest.
        let shares = share(380.0, 600.0);
        assert_eq!((shares.lead, shares.give_way), (200.0, MIN));
        let shares = share(300.0, 600.0);
        assert_eq!((shares.lead, shares.give_way), (120.0, MIN));
    }

    #[test]
    fn with_less_room_than_the_narrowest_the_other_takes_all_of_it() {
        let shares = share(150.0, 100.0);
        assert_eq!(
            (shares.lead, shares.give_way, shares.free),
            (0.0, 150.0, 0.0)
        );
        let shares = share(-10.0, 100.0);
        assert_eq!((shares.lead, shares.give_way), (0.0, 0.0));
    }

    /// With no widest (a menu that fills its row), the lead is whole while
    /// the other keeps its narrowest, and the other takes all the rest.
    #[test]
    fn an_other_with_no_widest_takes_what_the_whole_lead_leaves() {
        let shares = split(600.0, 250.0, 160.0, f32::INFINITY, 0.0);
        assert_eq!(
            (shares.lead, shares.give_way, shares.free),
            (250.0, 350.0, 0.0)
        );
        let shares = split(300.0, 250.0, 160.0, f32::INFINITY, 0.0);
        assert_eq!((shares.lead, shares.give_way), (0.0, 300.0));
    }

    #[test]
    fn the_three_shares_always_make_the_room() {
        for room in [0.0, 100.0, 180.0, 300.0, 380.0, 430.0, 480.0, 700.0, 1200.0] {
            for wanted in [0.0, 50.0, 250.0, 520.0, 900.0] {
                let s = share(room, wanted);
                assert!(
                    (s.lead + s.free + s.give_way - room).abs() < 1e-3
                        && s.free >= 0.0
                        && s.lead >= 0.0
                        && s.give_way >= 0.0
                        && s.lead <= wanted.max(0.0) + 1e-3,
                    "{room} {wanted}: {s:?}"
                );
            }
        }
    }

    /// Where each child of a toolbar-like row lands in `width` px: a
    /// 400 px lead (at least 120), the fill, a 60 px child, and a child
    /// that gives way from 300 to 180, 10 px apart.
    fn placed(width: f32) -> Vec<(f32, f32)> {
        let mut row: Element<'static, ()> = share_row()
            .lead(Space::new().width(400.0).height(20.0), 120.0)
            .fill(Space::new().width(Length::Fill).height(Length::Fill))
            .push(Space::new().width(60.0).height(30.0))
            .give_way(Space::new().width(Length::Fill).height(20.0), 180.0, 300.0)
            .spacing(10.0)
            .into();
        let mut tree = Tree::new(&row);
        let node = row.as_widget_mut().layout(
            &mut tree,
            &renderer(),
            &layout::Limits::new(Size::ZERO, Size::new(width, 100.0)),
        );
        assert_eq!(
            node.size(),
            Size::new(width, 30.0),
            "as tall as its tallest"
        );
        node.children()
            .iter()
            .map(|child| (child.bounds().x, child.bounds().width))
            .collect()
    }

    /// Room to spare goes to the fill; then the other child narrows for the
    /// lead; then the lead is cut and the other gets its room back. No gap
    /// before the fill, one before every other child.
    #[test]
    fn the_row_lays_its_children_out_by_their_shares() {
        // 1000 px: 1000 - 60 - 2 gaps = 920 of room; lead 400, other 300.
        assert_eq!(
            placed(1000.0),
            [(0.0, 400.0), (400.0, 220.0), (630.0, 60.0), (700.0, 300.0)]
        );
        // 700 px: 620 of room; the lead stays whole, the other takes 220.
        assert_eq!(
            placed(700.0),
            [(0.0, 400.0), (400.0, 0.0), (410.0, 60.0), (480.0, 220.0)]
        );
        // 500 px: 420 of room; the lead is cut to 120 and the other has 300.
        assert_eq!(
            placed(500.0),
            [(0.0, 120.0), (120.0, 0.0), (130.0, 60.0), (200.0, 300.0)]
        );
    }

    /// A setting's label beside its menu, 1000 px of room: its column is
    /// 400, its widest one line 550 (with the menu at 160 at least).
    #[test]
    fn a_wrapping_lead_takes_its_column_its_line_or_its_column_again() {
        let wrap = |wanted| wrap_split(1000.0, wanted, 0.4, 0.55, 160.0, f32::INFINITY);
        assert_eq!(
            (wrap(300.0).lead, wrap(300.0).give_way),
            (400.0, 600.0),
            "its column"
        );
        assert_eq!(
            (wrap(500.0).lead, wrap(500.0).give_way),
            (500.0, 500.0),
            "its line"
        );
        assert_eq!(
            (wrap(550.0).lead, wrap(550.0).give_way),
            (550.0, 450.0),
            "at the cap"
        );
        assert_eq!(
            (wrap(700.0).lead, wrap(700.0).give_way),
            (400.0, 600.0),
            "it wraps"
        );
        // The menu at its narrowest caps the line too: 300 of room.
        let narrow = wrap_split(300.0, 150.0, 0.4, 0.55, 160.0, f32::INFINITY);
        assert_eq!((narrow.lead, narrow.give_way), (120.0, 180.0), "it wraps");
        // A menu with a widest leaves the rest free.
        let capped = wrap_split(1000.0, 300.0, 0.4, 0.55, 160.0, 250.0);
        assert_eq!(
            (capped.lead, capped.give_way, capped.free),
            (400.0, 250.0, 350.0)
        );
    }

    /// The wrapping lead is laid out at its share, never cut, measured by
    /// its probe; the probe takes no place in the row.
    #[test]
    fn a_wrapping_lead_is_laid_out_at_its_share_and_its_probe_is_not_placed() {
        let lead_of = |probe: f32| {
            let mut row: Element<'static, ()> = share_row()
                .lead_wrapping(
                    Space::new().width(Length::Fill).height(20.0),
                    Space::new().width(probe).height(10.0),
                    0.4,
                    0.55,
                )
                .give_way(
                    Space::new().width(Length::Fill).height(20.0),
                    160.0,
                    f32::INFINITY,
                )
                .spacing(10.0)
                .into();
            let mut tree = Tree::new(&row);
            let node = row.as_widget_mut().layout(
                &mut tree,
                &renderer(),
                &layout::Limits::new(Size::ZERO, Size::new(1010.0, 100.0)),
            );
            node.children()
                .iter()
                .map(|child| (child.bounds().x, child.bounds().width))
                .collect::<Vec<_>>()
        };
        assert_eq!(lead_of(300.0), [(0.0, 400.0), (410.0, 600.0)]);
        assert_eq!(lead_of(500.0), [(0.0, 500.0), (510.0, 500.0)]);
        assert_eq!(lead_of(700.0), [(0.0, 400.0), (410.0, 600.0)]);
    }
}
