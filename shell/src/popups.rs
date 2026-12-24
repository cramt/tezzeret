//! New notifications, stacked up from the bottom left corner.

use std::time::{Duration, SystemTime};

use amane::{
    Center, Color, Column, Horizontal, Layer, LayerWindow, Margin, Monitor, Notification,
    Notifications, Padding, Rectangle, Row, Service, Shadow, Text, Urgency, Vertical, Widget,
    children,
};

use crate::{
    config::{config, theme},
    desktop::Desktop,
    files::Icons,
    state::DoNotDisturb,
    ui::{self, Children, glyph},
};

const WIDTH: f32 = 380.0;
const GAP: f32 = 8.0;
/// Room for shadows.
const EDGE: f32 = 12.0;
const MOST: usize = 5;

/// Which are still up, checked every second: nothing else says that time went by.
#[derive(Default)]
struct Fresh(Vec<u32>);

impl Service for Fresh {
    fn new() -> Self {
        Self::default()
    }

    fn update(&mut self) -> bool {
        let now = Notifications::read()
            .list()
            .iter()
            .filter(|n| is_fresh(n))
            .map(Notification::id)
            .collect();
        let changed = self.0 != now;
        self.0 = now;
        changed
    }
}

fn is_fresh(notification: &Notification) -> bool {
    let age = SystemTime::now()
        .duration_since(notification.received())
        .unwrap_or_default();
    notification.urgency() == Urgency::Critical
        || age < Duration::from_secs(config().notifications.seconds)
}

pub fn view(monitor: &Monitor) -> LayerWindow {
    // Only to be redrawn when one's time is up. Before holding on to the
    // notifications: it reads those while it writes itself.
    drop(Fresh::read());
    let notifications = Notifications::read();
    let quiet = DoNotDisturb::read().0;
    let here = Desktop::read().is_current(&monitor.name);
    let shown: Vec<_> = notifications
        .list()
        .iter()
        .filter(|n| here && is_fresh(n) && (!quiet || n.urgency() == Urgency::Critical))
        .collect();
    let shown = &shown[shown.len().saturating_sub(MOST)..];
    let height: f32 = shown
        .iter()
        .map(|n| Layout::of(n, WIDTH).height + GAP)
        .sum();
    let cards: Children = shown
        .iter()
        .map(|n| {
            let shadow = Shadow::drop(Color::BLACK)
                .blur(12.0)
                .offset(0.0, 3.0)
                .opacity(0.4);
            let card = card(n, WIDTH).fill(theme().surface.alpha(theme().opacity.max(0.9)));
            Box::new(card.shadow(shadow)) as Box<dyn Widget>
        })
        .collect();

    LayerWindow::new()
        .width(WIDTH + 2.0 * EDGE)
        .height((height + 2.0 * EDGE).max(1.0))
        .anchor_vertical(Vertical::Bottom)
        .anchor_horizontal(Horizontal::Left)
        .margin(Margin::default())
        .layer(Layer::Overlay)
        .namespace("tezzeret-notifications")
        .visible(!shown.is_empty())
        .child(
            ui::fill_parent()
                .padding(EDGE)
                .child(Column::new(cards).gap(GAP)),
        )
}

struct Layout {
    summary: Text,
    body: Option<Text>,
    height: f32,
}

const PICTURE: f32 = 40.0;
const BUTTONS: f32 = 28.0;

impl Layout {
    fn of(notification: &Notification, width: f32) -> Self {
        let inner = width - PICTURE - 3.0 * 12.0 - 28.0;
        let summary = ui::text(notification.summary())
            .weight(amane::Weight::Bold)
            .wrap()
            .max_lines(2);
        let body = plain(notification.body());
        let body = (!body.is_empty()).then(|| ui::small(body).size(13.0).wrap().max_lines(4));
        let text =
            summary.height_in(inner) + body.as_ref().map_or(0.0, |b| 4.0 + b.height_in(inner));
        let buttons = if notification.actions().is_empty() {
            0.0
        } else {
            BUTTONS + 8.0
        };
        Self {
            summary,
            body,
            height: text.max(PICTURE) + buttons + 24.0,
        }
    }
}

/// Also what the control center lists.
pub fn card(notification: &Notification, width: f32) -> Rectangle {
    let theme = theme();
    let id = notification.id();
    let inner = width - PICTURE - 3.0 * 12.0 - 28.0;
    let Layout {
        summary,
        body,
        height,
    } = Layout::of(notification, width);
    let mut lines = children![
        Rectangle::new()
            .width(inner)
            .height(summary.height_in(inner))
            .child(summary)
    ];
    if let Some(body) = body {
        lines.push(Box::new(
            Rectangle::new()
                .width(inner)
                .height(body.height_in(inner))
                .child(body),
        ));
    }
    if !notification.actions().is_empty() {
        let buttons = notification.actions().iter().take(3).map(|action| {
            let key = action.key().to_owned();
            let name = format!("notification-{id}-{key}");
            Box::new(
                ui::button(&name, 90.0, BUTTONS, false, move |_| {
                    Notifications::invoke(id, &key)
                })
                .border(1.0, theme.outline.0)
                .child(ui::small(action.label())),
            ) as Box<dyn Widget>
        });
        lines.push(Box::new(Row::new(buttons.collect()).gap(8.0)));
    }
    let icons = Icons::read();
    let icon = [notification.image(), notification.icon()]
        .into_iter()
        .find_map(|i| icons.find(i));
    let edge = if notification.urgency() == Urgency::Critical {
        theme.text.0
    } else {
        theme.outline.alpha(0.6)
    };
    Rectangle::new()
        .width(width)
        .height(height)
        .radius(10.0)
        .fill(theme.raised.alpha(0.45))
        .border(1.0, edge)
        .padding(Padding {
            top: 12.0,
            right: 6.0,
            bottom: 12.0,
            left: 12.0,
        })
        .cursor(amane::Pointer)
        .on_click(move |_| Notifications::click(id))
        .child(
            Row::new(children![
                ui::picture(icon.as_deref(), PICTURE, glyph::BELL),
                Column::new(lines).gap(4.0).width(inner),
                ui::button(&format!("dismiss-{id}"), 24.0, 24.0, false, move |_| {
                    Notifications::dismiss(id)
                })
                .align_child(Center, Center)
                .child(ui::icon(glyph::CLOSE, 14.0, theme.muted.0)),
            ])
            .gap(12.0),
        )
}

/// Bodies may have a little HTML in them.
fn plain(body: &str) -> String {
    let mut out = String::new();
    let mut rest = body;
    while let Some(at) = rest.find('<') {
        // Only what looks like a tag: "a < b" is text.
        let tag = rest[at + 1..].starts_with(|c: char| c.is_ascii_alphabetic() || c == '/');
        match rest[at..].find('>').filter(|_| tag) {
            Some(end) => {
                out.push_str(&rest[..at]);
                if rest[at..].starts_with("<br") {
                    out.push('\n');
                }
                rest = &rest[at + end + 1..];
            }
            None => {
                out.push_str(&rest[..=at]);
                rest = &rest[at + 1..];
            }
        }
    }
    out.push_str(rest);
    let entities = [
        ("&lt;", "<"),
        ("&gt;", ">"),
        ("&quot;", "\""),
        ("&#39;", "'"),
        ("&apos;", "'"),
        ("&amp;", "&"),
    ];
    entities
        .iter()
        .fold(out, |text, (from, to)| text.replace(from, to))
        .trim()
        .to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_markup() {
        assert_eq!(
            plain("<b>Hi</b> <a href=\"x\">you</a><br/>there"),
            "Hi you\nthere"
        );
        assert_eq!(plain("a < b &amp;&amp; c &lt;d&gt;"), "a < b && c <d>");
    }
}
