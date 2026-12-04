//! Home widgets on screen: the blocks and the text line right of the
//! headline, the full-screen pages they open, and edit mode. Geometry follows
//! the approved mockup (Home widgets v32): 322 px blocks on the Home grid,
//! one 28 px plate radius, nested plates concentric (outer − padding).
use super::*;
use crate::{
    smart_home::Entity,
    weather::Reading,
    weather_sky::Mood,
    widgets::{self as w, Block, Detail, Kind, RADIUS, Size},
    widgets_state::{
        hdmi_inputs, input_live, input_name, smart_camera, smart_devices, smart_sensor,
    },
};

const GREEN: u32 = 0x8fe3a8;
const RED: u32 = 0xffa98f;
/// Block top before scroll: 2 px under the old weather card, same bottom edge.
const BLOCK_TOP: f32 = WEATHER_TOP + 2.;
/// Index for previews: never focused, never a real block.
pub(super) const PREVIEW: usize = usize::MAX;

fn ts(assets: &Assets, size: f32, weight: u16) -> TextStyle {
    weather_type(assets, size, weight, false)
}
fn td(assets: &Assets, size: f32) -> TextStyle {
    weather_type(assets, size, 700, true)
}
fn trend(pct: f64) -> Color {
    c(if pct >= 0. { GREEN } else { RED }, 1.)
}
/// Text with a soft dark copy under it, so light type reads on any sky.
fn lifted(out: &mut Scene, value: &str, r: Rect, style: TextStyle, color: Color, center: bool) {
    out.text(
        value,
        Rect::new(r.x, r.y + 2., r.w, r.h),
        style,
        c(0x071325, 0.3 * color[3]),
        center,
    );
    out.text(value, r, style, color, center);
}
fn width(assets: &Assets, value: &str, style: TextStyle) -> f32 {
    // ▲ and ▼ render from a fallback font the metrics table does not know.
    let arrows = value.chars().filter(|c| matches!(c, '▲' | '▼')).count() as f32;
    assets.width(value, style).ceil() + 2. + arrows * style.size * 0.7
}

// ------------------------------------------------------------------ layout

pub(super) fn available(state: &State, kind: Kind) -> bool {
    match kind {
        Kind::Weather => state.preferences.show_weather,
        Kind::Crypto | Kind::Vietnam | Kind::News => true,
        Kind::Hdmi => !state.inventory.inputs.is_empty(),
        Kind::Smart => !state.preferences.smart_home.server_url.is_empty(),
    }
}
pub(super) struct Zone {
    /// (index in preferences, block, screen rect).
    pub blocks: Vec<(usize, Block, Rect)>,
    pub text: Vec<(usize, Kind)>,
    pub left: f32,
    pub top: f32,
}
pub(super) fn zone(state: &State) -> Zone {
    let prefs = &state.preferences.widgets;
    let blocks: Vec<(usize, Block)> = prefs
        .blocks
        .iter()
        .copied()
        .enumerate()
        .filter(|(_, b)| available(state, b.kind))
        .collect();
    let text: Vec<(usize, Kind)> = prefs
        .text
        .iter()
        .copied()
        .enumerate()
        .filter(|(_, k)| available(state, *k))
        .collect();
    let only: Vec<Block> = blocks.iter().map(|b| b.1).collect();
    let layout = w::layout(
        &only,
        !text.is_empty(),
        HOME_TILE_PITCH,
        HOME_TILE_WIDTH,
        crate::state::HOME_STRIP_RIGHT,
    );
    let top =
        BLOCK_TOP + HOME_DROP - state.scroll - state.bounce_at(crate::state::BounceAxis::Page);
    Zone {
        blocks: blocks
            .into_iter()
            .zip(layout.blocks)
            .map(|((i, b), (x, wd))| (i, b, Rect::new(x, top, wd, w::BLOCK_H)))
            .collect(),
        text,
        left: layout.left,
        top,
    }
}
/// Headline wrap width: it stops 44 px before the widgets.
pub(super) fn phrase_width(state: &State) -> f32 {
    (zone(state).left - 44. - crate::state::HOME_STRIP_LEFT).clamp(520., PHRASE_W)
}
/// Bottom of the blocks before scroll, for the Favorites offset.
pub(super) fn bottom() -> f32 {
    BLOCK_TOP + w::BLOCK_H
}

// --------------------------------------------------------------- Home zone

pub(super) fn home(out: &mut Scene, state: &State, assets: &Assets) {
    let z = zone(state);
    let edit = state.widget_edit;
    if edit.is_some() {
        // Edit mode: everything but the widgets steps back.
        out.shape(Rect::new(0., 0., 1920., 1080.), 0., c(0x000000, 0.5));
    }
    let mode = state.preferences.home_mode;
    if !z.text.is_empty() && (mode != crate::model::HomeMode::Minimal || edit.is_some()) {
        let start = out.draw.len();
        text_line(out, state, assets, &z);
        out.enter(start, state, 0.21, 29.);
    }
    let grab = edit.and_then(|e| e.grab);
    for (n, (i, b, r)) in z.blocks.iter().enumerate() {
        if mode != crate::model::HomeMode::Full && edit.is_none() {
            continue;
        }
        if grab.is_some_and(|g| g.index == *i) {
            // Where the carried widget lands.
            out.shape(*r, RADIUS, c(0xffffff, 0.05));
            out.border(*r, RADIUS, 3., c(0xffffff, 0.45));
            continue;
        }
        let start = out.draw.len();
        block(out, state, assets, *i, *b, *r);
        out.enter(start, state, 0.21 + n as f32 * motion::STAGGER, 29.);
    }
    if edit.is_some() {
        edit_chrome(out, state, assets, &z);
    }
    if let Some(g) = grab
        && let Some((i, b, r)) = z.blocks.iter().find(|(i, _, _)| *i == g.index)
    {
        let at = Rect::new(g.at.0 - g.offset.0, g.at.1 - g.offset.1, r.w, r.h);
        let start = out.draw.len();
        out.shadow(at, RADIUS, 80., 34., 0.6);
        block(out, state, assets, *i, *b, at);
        out.focus_ring(at, RADIUS, 1., state);
        let (cx, cy) = at.center();
        scale_group(&mut out.draw[start..], cx, cy, 1.03);
        // The carried widget has no hit box of its own.
        out.controls.retain(|c| c.target != Target::Widget(*i));
        out.control(Target::Widget(*i), *r, true);
    }
    if edit.is_none() && network_issue(state) {
        let r = Rect::new(1360., 190., 476., 44.);
        out.shape(r, 22., c(0x10151c, 0.72));
        out.shape(
            Rect::new(r.x + 14., r.y + 14., 16., 16.),
            8.,
            c(0xffa98f, 1.),
        );
        out.text(
            "Cached or unavailable · OK to refresh",
            Rect::new(r.x + 40., r.y + 7., r.w - 52., 30.),
            ts(assets, 15., 500),
            c(0xffffff, 0.86),
            false,
        );
        out.control(Target::NetworkStatus, r, false);
    }
    if state.network_status_open {
        network_status_modal(out, state, assets);
    }
}

// ---------------------------------------------------------------- news home

/// Home news module: one lead story and three briefs per slide, plus the
/// refresh/interval/expand row. Returns its bottom edge in screen space.
pub(super) fn news_home(out: &mut Scene, state: &State, assets: &Assets, scroll: f32) -> f32 {
    let language = state.preferences.language;
    let x = crate::state::HOME_STRIP_LEFT;
    let w = phrase_width(state);
    let top = PHRASE_TOP - scroll;
    let news = state.news_items();
    let slide_size = crate::widgets_state::NEWS_SLIDE_SIZE;
    let slides = news.len().div_ceil(slide_size);
    let slide = state.news_slide.min(slides.saturating_sub(1));
    let start = slide * slide_size;
    let end = (start + slide_size).min(news.len());

    let cards_h = 450.;
    let gap = 12.;
    let big_w = (w * 0.56).round();
    let right_x = x + big_w + gap;
    let right_w = w - big_w - gap;
    let small_gap = 10.;
    let small_h = (cards_h - small_gap * 2.) / 3.;

    if news.is_empty() {
        let r = Rect::new(x, top, w, cards_h);
        out.glass(r, 18.);
        let has_feeds = state
            .preferences
            .widgets
            .rss_feeds
            .iter()
            .any(|feed| feed.enabled && feed.group == crate::widgets_vn::rss::FeedGroup::News);
        let message = if has_feeds {
            language.t("newsLoading")
        } else {
            language.t("newsEmpty")
        };
        out.text(
            message,
            Rect::new(r.x + 24., r.y + 24., r.w - 48., 36.),
            ts(assets, 21., 600),
            WHITE,
            false,
        );
    } else {
        let (feed, item) = news[start];
        news_card(
            out,
            state,
            assets,
            start,
            feed,
            item,
            Rect::new(x, top, big_w, cards_h),
            true,
        );
        for (offset, (feed, item)) in news[start + 1..end].iter().enumerate() {
            let index = start + 1 + offset;
            news_card(
                out,
                state,
                assets,
                index,
                feed,
                item,
                Rect::new(
                    right_x,
                    top + offset as f32 * (small_h + small_gap),
                    right_w,
                    small_h,
                ),
                false,
            );
        }
    }

    let row_y = top + cards_h + 10.;
    let row_h = 34.;
    news_controls(out, state, assets, x, row_y, w, row_h, slides, slide);
    row_y + row_h
}

#[allow(clippy::too_many_arguments)]
fn news_controls(
    out: &mut Scene,
    state: &State,
    assets: &Assets,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    slides: usize,
    slide: usize,
) {
    let language = state.preferences.language;
    let style = ts(assets, 15., 600);
    let interval = language.format(
        "newsMinutes",
        &[(
            "count",
            &state.preferences.widgets.news_refresh_minutes.to_string(),
        )],
    );
    let all = language.t("newsAll").to_owned();
    let refresh = language.t("newsRefresh").to_owned();
    let all_w = width(assets, &all, style) + 50.;
    let refresh_w = width(assets, &refresh, style) + 50.;
    let interval_w = width(assets, &interval, style) + 30.;

    let mut right = x + w;
    let all_r = Rect::new(right - all_w, y, all_w, h);
    right -= all_w + 8.;
    let refresh_r = Rect::new(right - refresh_w, y, refresh_w, h);
    right -= refresh_w + 8.;
    let interval_r = Rect::new(right - interval_w, y, interval_w, h);
    right -= interval_w + 10.;

    let mut left = x;
    if slides > 1 {
        let prev = Rect::new(left, y, h, h);
        news_icon_pill(
            out,
            state,
            assets,
            prev,
            &Target::NewsSlidePrev,
            "chevron-left",
        );
        left += h + 6.;
        let page = format!("{}/{}", slide + 1, slides);
        let pw = width(assets, &page, style);
        out.text(
            &page,
            Rect::new(left, y + 7., pw + 2., h - 12.),
            style,
            c(0xffffff, 0.78),
            false,
        );
        left += pw + 6.;
        let next = Rect::new(left, y, h, h);
        news_icon_pill(out, state, assets, next, &Target::NewsSlideNext, "right");
        left += h + 12.;
    }

    let updated = news_updated(state).unwrap_or_else(|| "—".to_owned());
    let updated = language.format("newsUpdated", &[("time", &updated)]);
    let avail = (right - left - 8.).max(40.);
    out.text(
        crate::view::tvos_settings_view::ellipsis_for_smart(assets, &updated, style, avail),
        Rect::new(left, y + 7., avail, h - 12.),
        style,
        c(0xffffff, 0.6),
        false,
    );

    news_pill(
        out,
        state,
        assets,
        interval_r,
        &Target::NewsRefreshInterval,
        &interval,
        None,
    );
    news_pill(
        out,
        state,
        assets,
        refresh_r,
        &Target::NewsRefresh,
        &refresh,
        Some("refresh"),
    );
    news_pill(
        out,
        state,
        assets,
        all_r,
        &Target::NewsExpand,
        &all,
        Some("list"),
    );
}

fn news_pill(
    out: &mut Scene,
    state: &State,
    assets: &Assets,
    r: Rect,
    target: &Target,
    label: &str,
    icon: Option<&str>,
) {
    let level = state.focus_level(target);
    out.shape(r, r.h / 2., c(0x10151c, 0.76));
    out.border(r, r.h / 2., 1., c(0xffffff, 0.13));
    let _ = choice(out, state, r, r.h / 2., false, level);
    let ink = blend(WHITE, accent_ink(state), level);
    let icon_w = if icon.is_some() { 22. } else { 0. };
    if let Some(name) = icon {
        out.icon(
            assets,
            name,
            Rect::new(r.x + 12., r.y + (r.h - 18.) / 2., 18., 18.),
            ink,
        );
    }
    out.text(
        label,
        Rect::new(
            r.x + 12. + icon_w,
            r.y + (r.h - 20.) / 2.,
            r.w - 24. - icon_w,
            22.,
        ),
        ts(assets, 15., 600),
        ink,
        false,
    );
    out.control(target.clone(), r, false);
}

fn news_icon_pill(
    out: &mut Scene,
    state: &State,
    assets: &Assets,
    r: Rect,
    target: &Target,
    icon: &str,
) {
    let level = state.focus_level(target);
    out.shape(r, r.h / 2., c(0x10151c, 0.76));
    out.border(r, r.h / 2., 1., c(0xffffff, 0.13));
    let _ = choice(out, state, r, r.h / 2., false, level);
    let ink = blend(WHITE, accent_ink(state), level);
    out.icon(
        assets,
        icon,
        Rect::new(r.x + 8., r.y + 8., r.w - 16., r.h - 16.),
        ink,
    );
    out.control(target.clone(), r, false);
}

fn news_updated(state: &State) -> Option<String> {
    let mut latest: Option<u64> = None;
    for feed in state
        .preferences
        .widgets
        .rss_feeds
        .iter()
        .filter(|feed| feed.enabled && feed.group == crate::widgets_vn::rss::FeedGroup::News)
    {
        if let Some(cached) = state
            .vn_data
            .feeds
            .get(&feed.id)
            .and_then(|snapshot| snapshot.cached.as_ref())
        {
            latest = Some(latest.map_or(cached.fetched_at, |at| at.max(cached.fetched_at)));
        }
    }
    latest.map(|timestamp| {
        let local =
            time::OffsetDateTime::from_unix_timestamp(i64::try_from(timestamp).unwrap_or(0))
                .unwrap_or(time::OffsetDateTime::UNIX_EPOCH)
                .to_offset(time::UtcOffset::from_hms(7, 0, 0).unwrap());
        format!("{:02}:{:02}", local.hour(), local.minute())
    })
}

#[allow(clippy::too_many_arguments)]
fn news_card(
    out: &mut Scene,
    state: &State,
    assets: &Assets,
    index: usize,
    feed: &crate::widgets_vn::rss::Feed,
    item: &crate::widgets_vn::rss::Item,
    rect: Rect,
    large: bool,
) {
    let target = Target::NewsItem(index);
    let level = state.focus_level(&target);
    let rest = (1. - level).clamp(0., 1.);
    out.shadow(rect, 18., 30., 10., 0.35);
    out.shape(rect, 18., c(0x0c1016, 0.96));
    if let Some(path) = item.cached_thumbnail.as_ref() {
        out.image(path.clone(), rect, 18., false);
    } else {
        news_placeholder(out, assets, feed, rect, large);
    }
    out.draw.push(Draw::RoundedGradient(
        Rect::new(rect.x, rect.y + rect.h * 0.3, rect.w, rect.h * 0.7),
        18.,
        c(0, 0.),
        c(0, 0.88),
    ));

    let source_style = ts(assets, if large { 13. } else { 10.5 }, 600);
    let source = crate::view::tvos_settings_view::ellipsis_for_smart(
        assets,
        &feed.title,
        source_style,
        rect.w - (if large { 52. } else { 40. }),
    );
    let source_w = width(assets, &source, source_style) + 18.;
    let source_y = rect.y + if large { 14. } else { 9. };
    out.shape(
        Rect::new(
            rect.x + 12.,
            source_y,
            source_w,
            if large { 26. } else { 20. },
        ),
        if large { 13. } else { 10. },
        c(0, 0.55 * rest),
    );
    out.text(
        &source,
        Rect::new(
            rect.x + 21.,
            source_y + if large { 4. } else { 2. },
            source_w,
            if large { 20. } else { 17. },
        ),
        source_style,
        c(0xffffff, 0.9 * rest),
        false,
    );

    // Plain short description, shown beneath the title on the resting card
    // (two lines, ellipsized when long) and reused by the focused overlay.
    let description = plain_news_text(&item.description);
    if large {
        let title_style = ts(assets, 24., 700).leading(1.14);
        let title_h = (assets.lines(&item.title, title_style, rect.w - 36.).max(1) as f32
            * title_style.size
            * title_style.line_height
            + 1.)
            .max(60.);
        let description_y = rect.y + rect.h - 84.;
        out.text(
            &item.title,
            Rect::new(
                rect.x + 18.,
                description_y - 8. - title_h,
                rect.w - 36.,
                title_h,
            ),
            title_style,
            c(0xffffff, rest),
            false,
        );
        if !description.is_empty() {
            out.text(
                &description,
                Rect::new(rect.x + 18., description_y, rect.w - 36., 44.),
                ts(assets, 15., 500).leading(1.24),
                c(0xffffff, 0.86 * rest),
                false,
            );
        }
    } else {
        // Resting small card: title clamped to two lines, then a two-line
        // short description; long text is word-wrapped and ellipsized.
        out.text(
            &item.title,
            Rect::new(rect.x + 14., rect.y + 58., rect.w - 28., 34.),
            ts(assets, 13., 700).leading(1.12),
            c(0xffffff, rest),
            false,
        );
        if !description.is_empty() {
            out.text(
                &description,
                Rect::new(rect.x + 14., rect.y + 96., rect.w - 28., 30.),
                ts(assets, 11., 500).leading(1.16),
                c(0xffffff, 0.8 * rest),
                false,
            );
        }
    }

    if level > 0. {
        out.shape(rect, 18., c(0x05080d, 0.82 * level));
        out.text(
            &source,
            Rect::new(
                rect.x + 21.,
                source_y + if large { 4. } else { 2. },
                source_w,
                if large { 20. } else { 17. },
            ),
            source_style,
            c(0xffffff, 0.9 * level),
            false,
        );
        if large {
            let title_style = ts(assets, 24., 700).leading(1.14);
            let title_h = (assets.lines(&item.title, title_style, rect.w - 36.0).max(1) as f32
                * title_style.size
                * title_style.line_height
                + 1.)
                .max(76.);
            let description_y = rect.y + 52. + title_h + 8.;
            out.text(
                &item.title,
                Rect::new(rect.x + 18., rect.y + 52., rect.w - 36., title_h),
                title_style,
                c(0xffffff, level),
                false,
            );
            if !description.is_empty() {
                out.text(
                    description,
                    Rect::new(
                        rect.x + 18.,
                        description_y,
                        rect.w - 36.,
                        (rect.y + rect.h - 52. - description_y).max(0.),
                    ),
                    ts(assets, 16., 500).leading(1.3),
                    c(0xffffff, 0.88 * level),
                    false,
                );
            }
            out.text(
                state.preferences.language.t("newsReadHint"),
                Rect::new(rect.x + 18., rect.y + rect.h - 32., rect.w - 36., 20.),
                ts(assets, 13., 600),
                c(0xffffff, 0.62 * level),
                true,
            );
        } else {
            // Focused small card: title clamped to two lines, then a two-line
            // short description; long text word-wraps and is ellipsized.
            out.text(
                &item.title,
                Rect::new(rect.x + 14., rect.y + 30., rect.w - 28., 34.),
                ts(assets, 13., 700).leading(1.12),
                c(0xffffff, level),
                false,
            );
            if !description.is_empty() {
                out.text(
                    &description,
                    Rect::new(rect.x + 14., rect.y + 66., rect.w - 28., 28.),
                    ts(assets, 10.5, 500).leading(1.16),
                    c(0xffffff, 0.86 * level),
                    false,
                );
            }
        }
    }

    out.control(target, rect, true);
    out.focus_ring(rect, 18., level, state);
}

fn news_placeholder(
    out: &mut Scene,
    assets: &Assets,
    feed: &crate::widgets_vn::rss::Feed,
    rect: Rect,
    large: bool,
) {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    feed.title.hash(&mut hasher);
    let palette = [
        (0x1f3b57, 0x2d6a8a),
        (0x3a2a4d, 0x6b4f8a),
        (0x37331f, 0x7a6a32),
        (0x1f3f34, 0x2f7a5c),
    ];
    let (first, second) = palette[(hasher.finish() as usize) % palette.len()];
    out.draw.push(Draw::DiagonalGradient(
        rect,
        18.,
        c(first, 1.),
        c(second, 1.),
    ));
    let initial: String = feed
        .title
        .chars()
        .next()
        .map(|ch| ch.to_uppercase().collect())
        .unwrap_or_default();
    if !initial.is_empty() {
        out.text(
            initial,
            Rect::new(
                rect.x + if large { 24. } else { 14. },
                rect.y + if large { 60. } else { 22. },
                rect.w - 40.,
                if large { 120. } else { 50. },
            ),
            ts(assets, if large { 96. } else { 40. }, 700),
            c(0xffffff, 0.18),
            false,
        );
    }
}

fn plain_news_text(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut in_tag = false;
    for ch in value.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => {
                in_tag = false;
                out.push(' ');
            }
            _ if in_tag => {}
            _ => out.push(ch),
        }
    }
    let decoded = out
        .replace("&nbsp;", " ")
        .replace("&amp;", "&")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&apos;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">");
    decoded.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub(super) fn dashboard(
    out: &mut Scene,
    state: &State,
    assets: &Assets,
    now: time::OffsetDateTime,
) {
    out.text(
        "Widgets",
        Rect::new(80., 134., 920., 54.),
        td(assets, 40.),
        WHITE,
        false,
    );
    let card = Rect::new(80., 200., 1760., 168.);
    out.shadow(card, 26., 28., 12., 0.24);
    out.glass(card, 26.);
    let lunar =
        crate::widgets_vn::lunar::solar_to_lunar(now.day() as i32, now.month() as i32, now.year());
    out.text(
        "Today",
        Rect::new(card.x + 24., card.y + 18., 260., 38.),
        ts(assets, 23., 650),
        WHITE,
        false,
    );
    out.text(
        &format!(
            "{}  ·  Lunar {}/{}/{}{}",
            state.preferences.language.date(now),
            lunar.day,
            lunar.month,
            lunar.year,
            if lunar.leap { " (leap)" } else { "" }
        ),
        Rect::new(card.x + 24., card.y + 64., 520., 64.),
        ts(assets, 18., 500),
        c(0xffffff, 0.76),
        false,
    );
    let summaries = today_summaries(state);
    let left = card.x + 580.;
    let gap = 18.;
    let summary_count: usize = if state.preferences.home_mode == crate::model::HomeMode::Full {
        4
    } else {
        3
    };
    let width = (card.w - 604. - gap * (summary_count - 1) as f32) / summary_count as f32;
    for (index, (label, value)) in summaries.iter().take(summary_count).enumerate() {
        let rect = Rect::new(
            left + index as f32 * (width + gap),
            card.y + 24.,
            width,
            120.,
        );
        out.text(
            label.as_str(),
            Rect::new(rect.x, rect.y, rect.w, 28.),
            ts(assets, 15., 600),
            c(0xffffff, 0.55),
            false,
        );
        out.text(
            crate::view::tvos_settings_view::ellipsis_for_smart(
                assets,
                value,
                ts(assets, 18., 550),
                rect.w,
            ),
            Rect::new(rect.x, rect.y + 36., rect.w, 68.),
            ts(assets, 18., 550),
            WHITE,
            false,
        );
    }
    out.control(Target::TodayCard, card, true);
    out.focus_ring(card, 26., state.focus_level(&Target::TodayCard), state);

    let blocks = &state.preferences.widgets.blocks;
    if blocks.is_empty() {
        out.text(
            "Add widgets from Settings → Widgets",
            Rect::new(80., 430., 900., 48.),
            ts(assets, 22., 500),
            c(0xffffff, 0.66),
            false,
        );
    }
    let width = 568.;
    let height = 276.;
    let show_news = state.preferences.home_mode == crate::model::HomeMode::Full;
    for (index, configured) in blocks
        .iter()
        .filter(|configured| show_news || configured.kind != Kind::News)
        .take(6)
        .enumerate()
    {
        let col = index % 3;
        let row = index / 3;
        let rect = Rect::new(
            80. + col as f32 * 592.,
            398. + row as f32 * 300.,
            width,
            height,
        );
        block(out, state, assets, index, *configured, rect);
    }
}

fn today_summaries(state: &State) -> [(String, String); 4] {
    let lang = state.preferences.language;
    let gold = state
        .vn_data
        .gold
        .cached
        .as_ref()
        .and_then(|cached| cached.value.first())
        .and_then(|price| price.sell_vnd.or(price.buy_vnd))
        .map_or_else(
            || lang.t("vnUnavailable").to_owned(),
            |value| format!("{} ₫", format_vnd(value)),
        );
    let fuel = state
        .vn_data
        .fuel
        .cached
        .as_ref()
        .and_then(|cached| cached.value.first())
        .map_or_else(
            || lang.t("vnUnavailable").to_owned(),
            |price| format!("{} ₫/L", format_vnd(price.price_vnd)),
        );
    let exchange = state
        .vn_data
        .fx
        .cached
        .as_ref()
        .and_then(|cached| cached.value.iter().find(|rate| rate.code == "USD"))
        .and_then(|rate| rate.sell.or(rate.transfer).or(rate.buy))
        .map_or_else(|| lang.t("vnUnavailable").to_owned(), |value| format_vnd(value));
    let news = state
        .preferences
        .widgets
        .rss_feeds
        .iter()
        .filter(|feed| feed.enabled)
        .find_map(|feed| state.vn_data.feeds.get(&feed.id))
        .and_then(|snapshot| snapshot.cached.as_ref())
        .and_then(|cached| cached.value.first())
        .map_or_else(|| lang.t("vnNoHeadlines").to_owned(), |item| item.title.clone());
    [
        (lang.t("vnGold").to_owned(), gold),
        (lang.t("vnFuel").to_owned(), fuel),
        (lang.t("vnUsdVnd").to_owned(), exchange),
        (lang.t("vnTopStory").to_owned(), news),
    ]
}

fn network_status_modal(out: &mut Scene, state: &State, assets: &Assets) {
    use crate::widgets_vn::data::*;
    out.controls.clear();
    out.shape(Rect::new(0., 0., 1920., 1080.), 0., c(0x05070b, 0.76));
    let panel = Rect::new(360., 116., 1200., 848.);
    out.shadow(panel, 34., 80., 30., 0.56);
    out.glass(panel, 34.);
    out.text(
        state.preferences.language.t("dataStatusTitle"),
        Rect::new(416., 158., 700., 54.),
        td(assets, 38.),
        WHITE,
        false,
    );
    out.text(
        state.preferences.language.t("dataStatusSub"),
        Rect::new(416., 214., 800., 34.),
        ts(assets, 18., 500),
        c(0xffffff, 0.62),
        false,
    );
    let now = now_unix();
    let language = state.preferences.language;
    let mut index = 0usize;
    status_row(
        out,
        state,
        assets,
        index,
        &language.t("vnGold"),
        &state.vn_data.gold,
        GOLD_TTL,
        MAX_GOLD_AGE,
    );
    index += 1;
    status_row(
        out,
        state,
        assets,
        index,
        &language.t("vnFuel"),
        &state.vn_data.fuel,
        FUEL_TTL,
        MAX_FUEL_AGE,
    );
    index += 1;
    status_row(
        out,
        state,
        assets,
        index,
        &language.t("vnExchange"),
        &state.vn_data.fx,
        FX_TTL,
        MAX_FX_AGE,
    );
    index += 1;
    status_row(
        out,
        state,
        assets,
        index,
        &language.t("vnStocks"),
        &state.vn_data.stocks,
        stock_ttl(now),
        MAX_STOCKS_AGE,
    );
    index += 1;
    let empty = Snapshot::<Vec<crate::widgets_vn::rss::Item>>::default();
    for feed in state
        .preferences
        .widgets
        .rss_feeds
        .iter()
        .filter(|feed| feed.enabled)
    {
        let snapshot = state.vn_data.feeds.get(&feed.id).unwrap_or(&empty);
        status_row(
            out,
            state,
            assets,
            index,
            &feed.title,
            snapshot,
            std::time::Duration::from_secs(20 * 60),
            std::time::Duration::from_secs(48 * 60 * 60),
        );
        index += 1;
    }
    let refresh = Rect::new(1120., 866., 200., 54.);
    let close = Rect::new(1340., 866., 164., 54.);
    out.shape(refresh, 18., c(0x6a8ee8, 0.9));
    out.text(
        state.preferences.language.t("dataRefreshAll"),
        refresh.inset(12.),
        ts(assets, 18., 650),
        WHITE,
        true,
    );
    out.control(Target::NetworkStatusRefresh, refresh, false);
    out.shape(close, 18., c(0xffffff, 0.11));
    out.text(
        state.preferences.language.t("dataClose"),
        close.inset(12.),
        ts(assets, 18., 550),
        WHITE,
        true,
    );
    out.control(Target::NetworkStatusClose, close, false);
    let focus = if state.focus == Target::NetworkStatusClose {
        close
    } else {
        refresh
    };
    out.focus_ring(focus, 18., 1., state);
}

fn status_row<T>(
    out: &mut Scene,
    state: &State,
    assets: &Assets,
    index: usize,
    label: &str,
    snapshot: &crate::widgets_vn::data::Snapshot<T>,
    ttl: std::time::Duration,
    max_age: std::time::Duration,
) {
    let language = state.preferences.language;
    let y = 266. + index as f32 * 46.;
    let row = Rect::new(416., y, 1088., 40.);
    out.shape(row, 10., c(0xffffff, 0.045));
    out.text(
        crate::view::tvos_settings_view::ellipsis_for_smart(
            assets,
            label,
            ts(assets, 17., 500),
            760.,
        ),
        Rect::new(row.x + 14., row.y + 3., 740., 34.),
        ts(assets, 17., 500),
        c(0xffffff, 0.9),
        false,
    );
    let (label, color) = vn_status(language, snapshot, ttl, max_age);
    out.text(
        label,
        Rect::new(row.x + 760., row.y + 3., 128., 34.),
        ts(assets, 16., 650).right(),
        color,
        false,
    );
    let age = snapshot.age_seconds(now_unix()).map_or_else(
        || language.t("vnNoData").to_owned(),
        |seconds| {
            language.format(
                "vnAgoMinutes",
                &[("count", &((seconds / 60).to_string()))],
            )
        },
    );
    out.text(
        &age,
        Rect::new(row.x + 900., row.y + 3., 172., 34.),
        ts(assets, 13., 450).right(),
        c(0xffffff, 0.52),
        false,
    );
}

fn network_issue(state: &State) -> bool {
    use crate::widgets_vn::data::*;
    let now = now_unix();
    data_stale(&state.vn_data.gold, now, GOLD_TTL, MAX_GOLD_AGE)
        || data_stale(&state.vn_data.fuel, now, FUEL_TTL, MAX_FUEL_AGE)
        || data_stale(&state.vn_data.fx, now, FX_TTL, MAX_FX_AGE)
        || data_stale(&state.vn_data.stocks, now, stock_ttl(now), MAX_STOCKS_AGE)
        || state
            .preferences
            .widgets
            .rss_feeds
            .iter()
            .filter(|feed| feed.enabled)
            .any(|feed| {
                state.vn_data.feeds.get(&feed.id).is_some_and(|snapshot| {
                    data_stale(
                        snapshot,
                        now,
                        std::time::Duration::from_secs(20 * 60),
                        std::time::Duration::from_secs(48 * 60 * 60),
                    )
                })
            })
}

fn data_stale<T>(
    snapshot: &crate::widgets_vn::data::Snapshot<T>,
    now: u64,
    ttl: std::time::Duration,
    max_age: std::time::Duration,
) -> bool {
    matches!(
        snapshot.freshness(now, ttl, max_age),
        crate::widgets_vn::data::Freshness::Stale | crate::widgets_vn::data::Freshness::Error
    )
}

/// One block at `r`. `index` is its place in preferences; PREVIEW draws it
/// without focus or controls.
pub(super) fn block(
    out: &mut Scene,
    state: &State,
    assets: &Assets,
    index: usize,
    b: Block,
    r: Rect,
) {
    let target = Target::Widget(index);
    let level = if index == PREVIEW {
        0.
    } else {
        state.focus_level(&target)
    };
    let controls = out.controls.len();
    let whole = match b.kind {
        Kind::Weather => {
            weather_block(out, state, assets, b.size, r);
            true
        }
        Kind::Crypto => {
            crypto_block(out, state, assets, b.size, r);
            true
        }
        Kind::Vietnam => {
            vietnam_block(out, state, assets, b.size, r);
            true
        }
        Kind::News => {
            news_block(out, state, assets, b.size, r);
            true
        }
        Kind::Hdmi => hdmi_block(out, state, assets, index, b.size, r),
        Kind::Smart => smart_block(out, state, assets, index, b.size, r),
    };
    if whole {
        out.focus_ring(r, RADIUS, level, state);
    }
    if index == PREVIEW {
        out.controls.truncate(controls);
    } else if whole {
        out.controls.insert(
            controls,
            Control {
                target,
                rect: r,
                scrollable: true,
            },
        );
    }
}

// ----------------------------------------------------------------- weather

fn synthetic(code: u8, is_day: bool, temperature: f64) -> Reading {
    Reading {
        temperature,
        code,
        is_day,
        wind_speed: 0.,
        temperature_3h_ago: None,
        hours: [None; 5],
    }
}
/// The sky mood and reading Home shows; desktop QA can force a mood with
/// LUMA_WEATHER_PREVIEW_MOOD.
pub(super) fn weather_now(state: &State) -> (Mood, Option<Reading>) {
    let real = state
        .preferences
        .weather_location
        .as_ref()
        .and_then(|place| state.weather.reading(place));
    #[cfg(debug_assertions)]
    let preview = std::env::var("LUMA_WEATHER_PREVIEW_MOOD")
        .ok()
        .and_then(|name| Mood::from_name(&name));
    #[cfg(not(debug_assertions))]
    let preview: Option<Mood> = None;
    let mood = preview
        .or_else(|| real.map(Mood::from_reading))
        .unwrap_or(Mood::Clear);
    let fallback = preview.map(|m| {
        let code = match m {
            Mood::Clear | Mood::Wind | Mood::Night => 0,
            Mood::Partly | Mood::NightCloudy => 2,
            Mood::Cloudy => 3,
            Mood::Fog => 45,
            Mood::Rain => 61,
            Mood::Storm => 95,
            Mood::Snow => 71,
        };
        let mut r = synthetic(code, !matches!(m, Mood::Night | Mood::NightCloudy), 22.);
        for (i, h) in r.hours.iter_mut().enumerate() {
            *h = Some(crate::weather::HourForecast {
                hour: (14 + i as u8) % 24,
                temperature: 23. + i as f64,
                code,
                is_day: true,
            });
        }
        r
    });
    (mood, real.or(fallback))
}
fn forecast(state: &State) -> Option<&w::Forecast> {
    let key = state.preferences.weather_location.as_ref()?.key();
    state.widget_data.forecast.as_ref().filter(|f| f.key == key)
}
fn temp(state: &State, value: f64) -> String {
    weather::format_temperature(value, state.preferences.temperature_unit)
}
/// Compact temperature for rows and columns: "14°".
fn deg(state: &State, value: f64) -> String {
    temp(state, value).trim_end_matches(['C', 'F']).to_owned()
}
fn condition_text(state: &State, r: Reading) -> String {
    state
        .preferences
        .language
        .t(weather::condition(r).key)
        .to_owned()
}
fn high_low(state: &State) -> Option<String> {
    let d = forecast(state)?.days.first()?;
    Some(format!("H {}  L {}", deg(state, d.max), deg(state, d.min)))
}
fn city(state: &State) -> String {
    state
        .preferences
        .weather_location
        .as_ref()
        .map_or_else(|| "Set weather location".to_owned(), |l| l.name.clone())
}
fn hero_icon(mood: Mood, r: Reading) -> &'static str {
    match mood {
        Mood::Night => "weather-moon",
        Mood::NightCloudy | Mood::Wind => "weather-cloud",
        _ => condition_icon(weather::condition(r).icon),
    }
}
/// The condition icon with the pulsing sun glow, centered on (cx, cy).
fn hero(
    out: &mut Scene,
    state: &State,
    assets: &Assets,
    mood: Mood,
    r: Reading,
    at: (f32, f32),
    d: f32,
) {
    if matches!(mood, Mood::Clear | Mood::Partly) {
        let pulse = 1.
            + if state.preferences.reduced_motion {
                0.
            } else {
                0.06 * (state.page_started.elapsed().as_secs_f32() * 1.2).sin()
            };
        let g = d * 1.45 * pulse;
        out.draw.push(Draw::TintedImage(
            assets.path("weather-sky/glow.png"),
            Rect::new(at.0 - g / 2., at.1 - g / 2., g, g),
            0.,
            false,
            [1., 1., 1., 0.7],
        ));
    }
    out.icon(
        assets,
        hero_icon(mood, r),
        Rect::new(at.0 - d / 2., at.1 - d / 2., d, d),
        c(0xfff8ef, 1.),
    );
}
fn city_line(out: &mut Scene, state: &State, assets: &Assets, x: f32, y: f32, max: f32, size: f32) {
    let style = ts(assets, size, 500);
    let icon = size;
    out.icon(
        assets,
        "location",
        Rect::new(x, y + (size * 1.36 - icon) / 2., icon, icon),
        c(0xffffff, 0.92),
    );
    lifted(
        out,
        &clip_weather_line(&city(state), max - icon - 8., style, assets),
        Rect::new(x + icon + 8., y, max - icon - 8., size * 1.4),
        style,
        c(0xffffff, 0.92),
        false,
    );
}
fn sky_plate(out: &mut Scene, state: &State, assets: &Assets, r: Rect, radius: f32, mood: Mood) {
    out.shadow(r, radius, 24., 8., 0.16);
    // The sky is translucent: frost under it so the wallpaper never shows through sharp.
    out.frost(r, radius);
    crate::weather_sky::draw(
        &mut out.draw,
        &assets.root,
        r,
        radius,
        mood,
        state.page_started.elapsed().as_secs_f32(),
        state.preferences.reduced_motion,
    );
    out.border(r, radius, 1., c(0xffffff, 0.14));
}

fn weather_block(out: &mut Scene, state: &State, assets: &Assets, size: Size, r: Rect) {
    let (mood, reading) = weather_now(state);
    sky_plate(out, state, assets, r, RADIUS, mood);
    let Some(now) = reading else {
        let message = if state.weather.loading {
            "Updating forecast"
        } else if state.preferences.weather_location.is_none() {
            "Choose a city in Settings"
        } else {
            "Forecast unavailable"
        };
        let style = ts(assets, 22., 600);
        out.text(
            clip_weather_line(message, r.w - 44., style, assets),
            Rect::new(r.x + 22., r.y + r.h / 2. - 16., r.w - 44., 32.),
            style,
            WHITE,
            size != Size::L,
        );
        return;
    };
    match size {
        Size::S => weather_s(out, state, assets, r, mood, now),
        Size::L => weather_l(out, state, assets, r, mood, now),
        _ => weather_m(out, state, assets, r, mood, now),
    }
}
fn weather_s(out: &mut Scene, state: &State, assets: &Assets, r: Rect, mood: Mood, now: Reading) {
    // Under the temperature, right: a wide reading never runs into it.
    hero(
        out,
        state,
        assets,
        mood,
        now,
        (r.x + r.w - 66., r.y + 186.),
        84.,
    );
    city_line(out, state, assets, r.x + 22., r.y + 20., 150., 18.);
    lifted(
        out,
        &temp(state, now.temperature),
        Rect::new(r.x + 22., r.y + 49., r.w - 44., 80.),
        td(assets, 68.),
        WHITE,
        false,
    );
    let mut y = r.y + r.h - 20.;
    if let Some(hl) = high_low(state) {
        y -= 25.;
        lifted(
            out,
            &hl,
            Rect::new(r.x + 22., y, r.w - 44., 25.),
            ts(assets, 18., 500),
            c(0xffffff, 0.85),
            false,
        );
    }
    let style = ts(assets, 20., 500);
    lifted(
        out,
        &clip_weather_line(&condition_text(state, now), r.w - 44., style, assets),
        Rect::new(r.x + 22., y - 28., r.w - 44., 28.),
        style,
        WHITE,
        false,
    );
}
fn weather_m(out: &mut Scene, state: &State, assets: &Assets, r: Rect, mood: Mood, now: Reading) {
    hero(
        out,
        state,
        assets,
        mood,
        now,
        (r.x + r.w - 92., r.y + 92.),
        108.,
    );
    city_line(out, state, assets, r.x + 20., r.y + 22., r.w - 200., 20.);
    let t = temp(state, now.temperature);
    let big = td(assets, 72.);
    lifted(
        out,
        &t,
        Rect::new(r.x + 20., r.y + 50., 300., 86.),
        big,
        WHITE,
        false,
    );
    let x = r.x + 20. + width(assets, &t, big) + 16.;
    let side = (r.x + r.w - 170. - x).max(80.);
    let style = ts(assets, 22., 500);
    lifted(
        out,
        &clip_weather_line(&condition_text(state, now), side, style, assets),
        Rect::new(x, r.y + 63., side, 30.),
        style,
        WHITE,
        false,
    );
    if let Some(hl) = high_low(state) {
        lifted(
            out,
            &hl,
            Rect::new(x, r.y + 95., side, 25.),
            ts(assets, 18., 500),
            c(0xffffff, 0.85),
            false,
        );
    }
    // Six-hour strip, concentric with the plate: inset 20, radius 28 − 20.
    let strip = Rect::new(r.x + 20., r.y + r.h - 20. - 76., r.w - 40., 76.);
    out.shape(strip, w::inner_radius(RADIUS, 20.), c(0xffffff, 0.14));
    let cell = (strip.w - 12.) / 6.;
    for i in 0..6usize {
        let x = strip.x + 6. + i as f32 * cell;
        let (label, value) = if i == 0 {
            ("Now".to_owned(), deg(state, now.temperature))
        } else if let Some(h) = now.hours[i - 1] {
            (format!("{:02}:00", h.hour), deg(state, h.temperature))
        } else {
            ("--".into(), "--".into())
        };
        let delay = 0.1 + i as f32 * 0.05;
        let alpha = if state.preferences.reduced_motion {
            1.
        } else {
            motion::progress(state.page_started.elapsed().as_secs_f32() - delay, 0.4)
        };
        out.text(
            label,
            Rect::new(x, strip.y + 10., cell, 25.),
            ts(assets, 18., 500),
            c(0xffffff, 0.85 * alpha),
            true,
        );
        out.text(
            value,
            Rect::new(x, strip.y + 36., cell, 30.),
            ts(assets, 22., 600),
            c(0xffffff, alpha),
            true,
        );
    }
}
fn weather_l(out: &mut Scene, state: &State, assets: &Assets, r: Rect, mood: Mood, now: Reading) {
    let left = Rect::new(r.x + 26., r.y + 22., 330., r.h - 44.);
    city_line(out, state, assets, left.x, left.y, left.w, 20.);
    lifted(
        out,
        &temp(state, now.temperature),
        Rect::new(left.x, left.y + 31., left.w, 86.),
        td(assets, 72.),
        WHITE,
        false,
    );
    let style = ts(assets, 22., 500);
    lifted(
        out,
        &clip_weather_line(&condition_text(state, now), left.w, style, assets),
        Rect::new(left.x, left.y + 113., left.w, 30.),
        style,
        WHITE,
        false,
    );
    if let Some(hl) = high_low(state) {
        lifted(
            out,
            &hl,
            Rect::new(left.x, left.y + 143., left.w, 25.),
            ts(assets, 18., 500),
            c(0xffffff, 0.85),
            false,
        );
    }
    if let Some(f) = forecast(state) {
        let line = format!(
            "Wind {:.0} m/s · Humidity {:.0}% · UV {:.0}",
            f.wind_ms, f.humidity, f.uv
        );
        let style = ts(assets, 18., 500);
        lifted(
            out,
            &clip_weather_line(&line, left.w, style, assets),
            Rect::new(left.x, left.y + left.h - 25., left.w, 25.),
            style,
            c(0xffffff, 0.85),
            false,
        );
    }
    // Five days on a panel inset 16, radius 28 − 16.
    let panel = Rect::new(left.x + left.w + 28., r.y + 16., 0., r.h - 32.);
    let panel = Rect::new(panel.x, panel.y, r.x + r.w - 16. - panel.x, panel.h);
    out.shape(panel, w::inner_radius(RADIUS, 16.), c(0xffffff, 0.14));
    let Some(f) = forecast(state) else {
        hero(out, state, assets, mood, now, panel.center(), 108.);
        return;
    };
    days(
        out,
        state,
        assets,
        &f.days,
        5,
        Rect::new(panel.x + 20., panel.y + 12., panel.w - 40., panel.h - 24.),
        DayScale {
            size: 20.,
            icon: 28.,
        },
    );
}
/// Text size and icon side of the day rows.
struct DayScale {
    size: f32,
    icon: f32,
}
/// Day rows: label, icon, low, range bar, high. Rows share `r` evenly.
fn days(
    out: &mut Scene,
    state: &State,
    assets: &Assets,
    list: &[w::Day],
    n: usize,
    r: Rect,
    scale: DayScale,
) {
    let DayScale { size, icon } = scale;
    let shown = &list[..list.len().min(n)];
    if shown.is_empty() {
        return;
    }
    let lo = shown.iter().map(|d| d.min).fold(f64::MAX, f64::min);
    let hi = shown.iter().map(|d| d.max).fold(f64::MIN, f64::max);
    let span = (hi - lo).max(1.);
    let row = r.h / n as f32;
    let style = ts(assets, size, 500);
    let label_w = size * 3.6;
    let num_w = size * 2.6;
    for (i, d) in shown.iter().enumerate() {
        let y = r.y + i as f32 * row;
        let mid = y + row / 2.;
        if i > 0 && size > 20. {
            out.shape(Rect::new(r.x, y, r.w, 1.), 0., c(0xffffff, 0.10));
        }
        let label: String = if i == 0 {
            state.preferences.language.t("weatherToday").to_owned()
        } else {
            w::WEEKDAYS[d.weekday as usize % 7].to_owned()
        };
        let th = size * 1.4;
        out.text(
            label,
            Rect::new(r.x, mid - th / 2., label_w, th),
            style,
            WHITE,
            false,
        );
        let ix = r.x + label_w + 4.;
        out.icon(
            assets,
            condition_icon(weather::condition(synthetic(d.code, true, d.max)).icon),
            Rect::new(ix, mid - icon / 2., icon, icon),
            WHITE,
        );
        let low_x = ix + icon + 14.;
        out.text(
            deg(state, d.min),
            Rect::new(low_x, mid - th / 2., num_w, th),
            style.right(),
            c(0xffffff, 0.72),
            false,
        );
        let bar_x = low_x + num_w + 14.;
        let bar_w = r.x + r.w - num_w - 14. - bar_x;
        let bar = Rect::new(bar_x, mid - 3., bar_w.max(20.), 6.);
        out.shape(bar, 3., c(0xffffff, 0.18));
        let a = ((d.min - lo) / span) as f32;
        let b = ((d.max - lo) / span) as f32;
        let seg = Rect::new(bar.x + bar.w * a, bar.y, (bar.w * (b - a)).max(6.), 6.);
        out.draw
            .push(Draw::HGradient(seg, 3., c(0x9fe3f5, 1.), c(0xffd36b, 1.)));
        out.text(
            deg(state, d.max),
            Rect::new(r.x + r.w - num_w, mid - th / 2., num_w, th),
            style.right(),
            WHITE,
            false,
        );
    }
}

// ------------------------------------------------------------------ crypto

fn coin_disc(out: &mut Scene, assets: &Assets, symbol: &str, x: f32, y: f32, d: f32) {
    let (_, color, glyph) = w::coin(symbol);
    let r = Rect::new(x, y, d, d);
    out.shape(r, d / 2., c(color, 1.));
    // Never under the 18 px TV minimum, even in the 26 px text-line disc.
    let g = (d * 0.6).max(18.);
    let style = ts(assets, g, 600);
    out.text(
        glyph,
        Rect::new(x, y + (d - g * 1.36) / 2., d, g * 1.36),
        style,
        WHITE,
        true,
    );
}
fn pair_quote(prefs: &w::WidgetPrefs) -> &str {
    match (prefs.exchange, prefs.quote.as_str()) {
        (w::Exchange::Binance | w::Exchange::Bybit | w::Exchange::Okx, "USD") => "USDT",
        (_, q) => q,
    }
}
fn price(state: &State, value: f64) -> String {
    w::format_price(value, &state.preferences.widgets.quote)
}
/// A line through `series` (oldest first) with an optional soft area below.
/// The renderer has no line primitive: the line is a chain of small discs,
/// the area a run of 2 px vertical gradients.
pub(super) fn sparkline(
    out: &mut Scene,
    series: &[f64],
    r: Rect,
    color: u32,
    line: f32,
    area: bool,
) {
    if series.len() < 2 || r.w < 4. {
        return;
    }
    let lo = series.iter().copied().fold(f64::MAX, f64::min);
    let hi = series.iter().copied().fold(f64::MIN, f64::max);
    let span = (hi - lo).max(hi.abs() * 1e-6).max(1e-12);
    let value = |u: f32| {
        let p = u * (series.len() - 1) as f32;
        let i = (p.floor() as usize).min(series.len() - 2);
        let k = (p - i as f32) as f64;
        series[i] * (1. - k) + series[i + 1] * k
    };
    let y_of = |v: f64| r.y + r.h - ((v - lo) / span) as f32 * r.h;
    let steps = (r.w / 2.).ceil() as usize;
    if area {
        for k in 0..steps {
            let x = r.x + k as f32 * 2.;
            let y = y_of(value((k as f32 * 2. / r.w).min(1.)));
            out.draw.push(Draw::RoundedGradient(
                Rect::new(x, y, 2.4, r.y + r.h - y),
                0.,
                c(color, 0.26),
                c(color, 0.),
            ));
        }
    }
    let half = line / 2.;
    let mut prev: Option<(f32, f32)> = None;
    for k in 0..=steps {
        let u = (k as f32 * 2. / r.w).min(1.);
        let p = (r.x + u * r.w, y_of(value(u)));
        let from = prev.unwrap_or(p);
        let dist = ((p.0 - from.0).powi(2) + (p.1 - from.1).powi(2)).sqrt();
        let n = (dist / (line * 0.45)).ceil().max(1.) as usize;
        for j in 1..=n {
            let t = j as f32 / n as f32;
            let (x, y) = (from.0 + (p.0 - from.0) * t, from.1 + (p.1 - from.1) * t);
            out.shape(
                Rect::new(x - half, y - half, line, line),
                half,
                c(color, 1.),
            );
        }
        prev = Some(p);
    }
}
fn crypto_status(state: &State) -> &'static str {
    if state.widget_data.quotes_failed {
        "Prices unavailable"
    } else {
        "Loading prices"
    }
}
fn crypto_block(out: &mut Scene, state: &State, assets: &Assets, size: Size, r: Rect) {
    out.glass(r, RADIUS);
    let prefs = &state.preferences.widgets;
    let coins = prefs.ordered_coins();
    match size {
        Size::S => {
            let symbol = &coins[0];
            coin_disc(out, assets, symbol, r.x + 22., r.y + 22., 34.);
            out.text(
                symbol,
                Rect::new(r.x + 66., r.y + 24., 100., 30.),
                ts(assets, 22., 600),
                WHITE,
                false,
            );
            out.text(
                prefs.exchange.short(),
                Rect::new(r.x + r.w - 22. - 120., r.y + 26., 120., 26.),
                ts(assets, 18., 500).right(),
                c(0xffffff, 0.7),
                false,
            );
            let Some(q) = state.widget_data.quote(symbol) else {
                out.text(
                    crypto_status(state),
                    Rect::new(r.x + 22., r.y + 80., r.w - 44., 30.),
                    ts(assets, 20., 500),
                    c(0xffffff, 0.7),
                    false,
                );
                return;
            };
            let style = td(assets, 40.);
            out.text(
                clip_weather_line(&price(state, q.price), r.w - 44., style, assets),
                Rect::new(r.x + 22., r.y + 68., r.w - 44., 48.),
                style,
                WHITE,
                false,
            );
            out.text(
                format!(
                    "{} · {}",
                    w::format_change(q.change_pct),
                    prefs.period.label().to_lowercase()
                ),
                Rect::new(r.x + 22., r.y + 118., r.w - 44., 28.),
                ts(assets, 20., 500),
                trend(q.change_pct),
                false,
            );
            sparkline(
                out,
                &q.series,
                Rect::new(r.x + 22., r.y + r.h - 18. - 110., r.w - 44., 104.),
                if q.change_pct >= 0. { GREEN } else { RED },
                3.,
                true,
            );
        }
        Size::M => {
            let inner = Rect::new(r.x + 24., r.y + 18., r.w - 48., r.h - 36.);
            let row = 70.;
            let gap = (inner.h - 3. * row) / 2.;
            for (i, symbol) in coins.iter().take(3).enumerate() {
                let y = inner.y + i as f32 * (row + gap);
                if i > 0 {
                    out.shape(
                        Rect::new(inner.x, y - gap / 2., inner.w, 1.),
                        0.,
                        c(0xffffff, 0.08),
                    );
                }
                coin_row(
                    out,
                    state,
                    assets,
                    symbol,
                    Rect::new(inner.x, y, inner.w, row),
                    true,
                );
            }
        }
        _ => {
            let symbol = &coins[0];
            let left = Rect::new(r.x + 24., r.y + 22., 520., r.h - 44.);
            coin_disc(out, assets, symbol, left.x, left.y, 36.);
            let name = w::coin(symbol).0;
            let ns = ts(assets, 22., 600);
            let name = if name.is_empty() {
                symbol.as_str()
            } else {
                name
            };
            out.text(
                name,
                Rect::new(left.x + 48., left.y + 3., 200., 30.),
                ns,
                WHITE,
                false,
            );
            out.text(
                format!(
                    "{symbol}/{} · {}",
                    pair_quote(prefs),
                    prefs.exchange.short()
                ),
                Rect::new(
                    left.x + 48. + width(assets, name, ns) + 12.,
                    left.y + 6.,
                    300.,
                    26.,
                ),
                ts(assets, 18., 500),
                c(0xffffff, 0.7),
                false,
            );
            if let Some(q) = state.widget_data.quote(symbol) {
                let big = td(assets, 48.);
                let p = price(state, q.price);
                out.text(
                    &p,
                    Rect::new(left.x, left.y + 44., 360., 60.),
                    big,
                    WHITE,
                    false,
                );
                out.text(
                    format!(
                        "{} · {}",
                        w::format_change(q.change_pct),
                        prefs.period.label().to_lowercase()
                    ),
                    Rect::new(
                        left.x + width(assets, &p, big) + 14.,
                        left.y + 66.,
                        220.,
                        28.,
                    ),
                    ts(assets, 20., 500),
                    trend(q.change_pct),
                    false,
                );
                sparkline(
                    out,
                    &q.series,
                    Rect::new(left.x, left.y + 124., left.w, left.h - 128.),
                    if q.change_pct >= 0. { GREEN } else { RED },
                    3.,
                    true,
                );
            } else {
                out.text(
                    crypto_status(state),
                    Rect::new(left.x, left.y + 60., left.w, 30.),
                    ts(assets, 20., 500),
                    c(0xffffff, 0.7),
                    false,
                );
            }
            let x = left.x + left.w + 24.;
            out.shape(
                Rect::new(x, r.y + 22., 1., r.h - 44.),
                0.,
                c(0xffffff, 0.08),
            );
            let list = Rect::new(x + 24., r.y + 22., r.x + r.w - 24. - x - 24., r.h - 44.);
            let rest: Vec<&String> = coins.iter().skip(1).take(3).collect();
            let row = 56.;
            let gap = (list.h - 3. * row) / 2.;
            for (i, symbol) in rest.into_iter().enumerate() {
                let y = list.y + i as f32 * (row + gap);
                coin_row(
                    out,
                    state,
                    assets,
                    symbol,
                    Rect::new(list.x, y, list.w, row),
                    false,
                );
            }
        }
    }
}
fn vn_status<T>(
    language: crate::i18n::Language,
    snapshot: &crate::widgets_vn::data::Snapshot<T>,
    ttl: std::time::Duration,
    max_age: std::time::Duration,
) -> (String, Color) {
    use crate::widgets_vn::data::Freshness;
    let key = match snapshot.freshness(now_unix(), ttl, max_age) {
        Freshness::Fresh => ("vnStatusLive", c(GREEN, 1.)),
        Freshness::Stale => ("vnStatusCache", c(0xffd27d, 1.)),
        Freshness::Loading => ("vnStatusLoading", c(0xffffff, 0.72)),
        Freshness::Error => ("vnStatusOffline", c(RED, 1.)),
    };
    (language.t(key.0).to_owned(), key.1)
}

fn now_unix() -> u64 {
    time::OffsetDateTime::now_utc().unix_timestamp().max(0) as u64
}

fn market_status(state: &State) -> (String, Color) {
    let lang = state.preferences.language;
    use crate::widgets_vn::data::{Freshness, *};
    let now = now_unix();
    let statuses = [
        state.vn_data.gold.freshness(now, GOLD_TTL, MAX_GOLD_AGE),
        state.vn_data.fuel.freshness(now, FUEL_TTL, MAX_FUEL_AGE),
        state.vn_data.fx.freshness(now, FX_TTL, MAX_FX_AGE),
        state
            .vn_data
            .stocks
            .freshness(now, stock_ttl(now), MAX_STOCKS_AGE),
    ];
    let key = if statuses.contains(&Freshness::Error) {
        ("vnStatusOffline", c(RED, 1.))
    } else if statuses.contains(&Freshness::Stale) {
        ("vnStatusCache", c(0xffd27d, 1.))
    } else if statuses.contains(&Freshness::Loading) {
        ("vnStatusLoading", c(0xffffff, 0.72))
    } else {
        ("vnStatusLive", c(GREEN, 1.))
    };
    (lang.t(key.0).to_owned(), key.1)
}

fn format_vnd(value: f64) -> String {
    let raw = format!("{:.0}", value);
    let mut grouped = String::new();
    for (index, ch) in raw.chars().enumerate() {
        if index > 0 && (raw.len() - index) % 3 == 0 {
            grouped.push(',');
        }
        grouped.push(ch);
    }
    grouped
}

fn vn_line(state: &State, label: &str) -> Option<String> {
    use crate::widgets_vn::data::{
        FUEL_TTL, FX_TTL, GOLD_TTL, MAX_FUEL_AGE, MAX_FX_AGE, MAX_GOLD_AGE, MAX_STOCKS_AGE,
        stock_ttl,
    };
    let data = &state.vn_data;
    let now = now_unix();
    match label {
        "GOLD" => {
            if data.gold.freshness(now, GOLD_TTL, MAX_GOLD_AGE)
                == crate::widgets_vn::data::Freshness::Error
            {
                return None;
            }
            data.gold.cached.as_ref()?.value.first().and_then(|price| {
                price
                    .sell_vnd
                    .or(price.buy_vnd)
                    .map(|value| format!("{} ₫", format_vnd(value)))
            })
        }
        "FUEL" => {
            if data.fuel.freshness(now, FUEL_TTL, MAX_FUEL_AGE)
                == crate::widgets_vn::data::Freshness::Error
            {
                return None;
            }
            data.fuel.cached.as_ref()?.value.first().map(|price| {
                let lang = state.preferences.language;
                if let Some(region2) = price.region2_price_vnd {
                    format!(
                        "{} {} · {} {} ₫/L",
                        lang.t("vnV1"),
                        format_vnd(price.price_vnd),
                        lang.t("vnV2"),
                        format_vnd(region2)
                    )
                } else {
                    format!("{} ₫/L", format_vnd(price.price_vnd))
                }
            })
        }
        "USD" => {
            if data.fx.freshness(now, FX_TTL, MAX_FX_AGE)
                == crate::widgets_vn::data::Freshness::Error
            {
                return None;
            }
            data.fx
                .cached
                .as_ref()?
                .value
                .iter()
                .find(|rate| rate.code == "USD")
                .and_then(|rate| rate.sell.or(rate.transfer).or(rate.buy))
                .map(|value| format!("{} ₫", format_vnd(value)))
        }
        "STOCKS" => {
            if data.stocks.freshness(now, stock_ttl(now), MAX_STOCKS_AGE)
                == crate::widgets_vn::data::Freshness::Error
            {
                return None;
            }
            data.stocks.cached.as_ref()?.value.first().map(|quote| {
                format!(
                    "{}  {}  {:+.2}%",
                    quote.symbol,
                    format_vnd(quote.price),
                    quote.change_pct
                )
            })
        }
        _ => None,
    }
}

fn vietnam_block(out: &mut Scene, state: &State, assets: &Assets, size: Size, r: Rect) {
    out.glass(r, RADIUS);
    out.text(
        "Giá cả",
        Rect::new(r.x + 22., r.y + 18., r.w - 44., 32.),
        ts(assets, 20., 700),
        WHITE,
        false,
    );
    let (label, color) = market_status(state);
    out.text(
        label,
        Rect::new(r.x + r.w - 118., r.y + 20., 96., 28.),
        ts(assets, 16., 600).right(),
        color,
        false,
    );
    let keys: &[&str] = match size {
        Size::M => &["GOLD", "FUEL", "USD"],
        _ => &["GOLD", "FUEL", "USD", "STOCKS"],
    };
    let line_height = if size == Size::S { 48. } else { 51. };
    for (index, key) in keys.iter().enumerate() {
        let y = r.y + 64. + index as f32 * line_height;
        out.text(
            *key,
            Rect::new(r.x + 22., y, 76., 30.),
            ts(assets, 17., 600),
            c(0xffffff, 0.62),
            false,
        );
        let value = vn_line(state, key).unwrap_or_else(|| {
            if state.vn_data.gold.loading {
                "Loading".into()
            } else {
                "Unavailable".into()
            }
        });
        out.text(
            crate::view::tvos_settings_view::ellipsis_for_smart(
                assets,
                &value,
                ts(assets, 19., 500),
                r.w - 120.,
            ),
            Rect::new(r.x + 102., y, r.w - 124., 30.),
            ts(assets, 19., 500),
            WHITE,
            false,
        );
    }
}

fn news_block(out: &mut Scene, state: &State, assets: &Assets, size: Size, r: Rect) {
    out.glass(r, RADIUS);
    out.text(
        "NEWS",
        Rect::new(r.x + 22., r.y + 18., r.w - 44., 32.),
        ts(assets, 20., 700),
        WHITE,
        false,
    );
    let feed = state
        .preferences
        .widgets
        .rss_feeds
        .iter()
        .filter(|feed| feed.enabled)
        .find_map(|feed| state.vn_data.feeds.get(&feed.id).map(|data| (feed, data)));
    let Some((_, snapshot)) = feed else {
        out.text(
            "No news sources enabled",
            Rect::new(r.x + 22., r.y + 72., r.w - 44., 34.),
            ts(assets, 19., 500),
            c(0xffffff, 0.72),
            false,
        );
        return;
    };
    let (status, color) = vn_status(
        state.preferences.language,
        snapshot,
        std::time::Duration::from_secs(20 * 60),
        std::time::Duration::from_secs(48 * 60 * 60),
    );
    out.text(
        status,
        Rect::new(r.x + r.w - 118., r.y + 20., 96., 28.),
        ts(assets, 16., 600).right(),
        color,
        false,
    );
    if snapshot.freshness(
        now_unix(),
        std::time::Duration::from_secs(20 * 60),
        std::time::Duration::from_secs(48 * 60 * 60),
    ) == crate::widgets_vn::data::Freshness::Error
    {
        out.text(
            snapshot.error.as_deref().unwrap_or("News unavailable"),
            Rect::new(r.x + 22., r.y + 72., r.w - 44., 34.),
            ts(assets, 19., 500),
            c(0xffffff, 0.72),
            false,
        );
        return;
    }
    let Some(cached) = snapshot.cached.as_ref() else {
        out.text(
            if snapshot.error.is_some() {
                "News unavailable"
            } else {
                "Loading news"
            },
            Rect::new(r.x + 22., r.y + 72., r.w - 44., 34.),
            ts(assets, 19., 500),
            c(0xffffff, 0.72),
            false,
        );
        return;
    };
    let count = match size {
        Size::S => 1,
        Size::M => 2,
        _ => 3,
    };
    let row_h = (r.h - 72.) / count as f32;
    for (index, item) in cached.value.iter().take(count).enumerate() {
        let y = r.y + 64. + index as f32 * row_h;
        let title_style = ts(assets, 17., 500).leading(1.14);
        out.text(
            &item.title,
            Rect::new(r.x + 22., y, r.w - 44., 40.),
            title_style,
            WHITE,
            false,
        );
        let description = plain_news_text(&item.description);
        if !description.is_empty() {
            let description_style = ts(assets, 13., 500).leading(1.16);
            out.text(
                description,
                Rect::new(r.x + 22., y + 42., r.w - 44., 32.),
                description_style,
                c(0xffffff, 0.72),
                false,
            );
        }
    }
}

/// Coin row of the M and L widgets: disc, symbol (and name), price and change.
fn coin_row(out: &mut Scene, state: &State, assets: &Assets, symbol: &str, r: Rect, full: bool) {
    let d = if full { 40. } else { 32. };
    let mid = r.y + r.h / 2.;
    coin_disc(out, assets, symbol, r.x, mid - d / 2., d);
    let x = r.x + d + if full { 14. } else { 12. };
    if full {
        out.text(
            symbol,
            Rect::new(x, mid - 29., 120., 30.),
            ts(assets, 22., 600),
            WHITE,
            false,
        );
        out.text(
            w::coin(symbol).0,
            Rect::new(x, mid + 1., 120., 25.),
            ts(assets, 18., 500),
            c(0xffffff, 0.65),
            false,
        );
    } else {
        out.text(
            symbol,
            Rect::new(x, mid - 15., 100., 30.),
            ts(assets, 22., 600),
            WHITE,
            false,
        );
    }
    let Some(q) = state.widget_data.quote(symbol) else {
        out.text(
            "—",
            Rect::new(r.x + r.w - 140., mid - 15., 140., 30.),
            ts(assets, 22., 600).right(),
            c(0xffffff, 0.5),
            false,
        );
        return;
    };
    let ps = ts(assets, if full { 24. } else { 22. }, 600);
    out.text(
        price(state, q.price),
        Rect::new(r.x + r.w - 160., mid - 30., 160., 32.),
        ps.right(),
        WHITE,
        false,
    );
    out.text(
        w::format_change(q.change_pct),
        Rect::new(r.x + r.w - 160., mid + 2., 160., 25.),
        ts(assets, 18., 500).right(),
        trend(q.change_pct),
        false,
    );
    if full {
        let spark = Rect::new(x + 130., mid - 18., r.w - (x + 130. - r.x) - 180., 36.);
        sparkline(
            out,
            &q.series,
            spark,
            if q.change_pct >= 0. { GREEN } else { RED },
            2.5,
            false,
        );
    }
}

// -------------------------------------------------------------------- HDMI

fn device_colors(icon: &str) -> (u32, u32) {
    match icon {
        "playstation" => (0x2a4cae, 0x1c2f6a),
        "computer" => (0x4f3496, 0x2f205e),
        "console" => (0x2f7d4a, 0x1d4b2e),
        "streamer" => (0x8a3b2c, 0x52231a),
        _ => (0x41464f, 0x2c3037),
    }
}
fn input_tile(
    out: &mut Scene,
    state: &State,
    assets: &Assets,
    input: &Input,
    r: Rect,
    radius: f32,
    big: bool,
) {
    let custom = state
        .preferences
        .input_names
        .get(&input.id)
        .map(String::as_str);
    let icon = input_icon(input, custom);
    let (a, b) = device_colors(icon);
    out.draw
        .push(Draw::RoundedGradient(r, radius, c(a, 1.), c(b, 1.)));
    let live = input_live(input);
    let d = if big { 132. } else { 104. };
    out.icon(
        assets,
        &format!("input-{icon}"),
        Rect::new(
            r.x + (r.w - d) / 2.,
            r.y + (r.h - d) / 2. - if big { 6. } else { 18. },
            d,
            d,
        ),
        c(0xffffff, if live { 1. } else { 0.55 }),
    );
    let name = input_name(state, input);
    let style = ts(assets, 26., 600);
    out.text(
        clip_weather_line(&name, r.w - 36., style, assets),
        Rect::new(r.x + 18., r.y + r.h - 16. - 36., r.w - 36., 36.),
        style,
        WHITE,
        false,
    );
    if big {
        // Port and signal chips, top left.
        let mut x = r.x + 26.;
        for label in [
            input.port.clone(),
            if live {
                "Signal".to_owned()
            } else {
                "No signal".to_owned()
            },
        ] {
            if label.is_empty() {
                continue;
            }
            let cs = ts(assets, 18., 500);
            let cw = width(assets, &label, cs) + 28.;
            let chip = Rect::new(x, r.y + 24., cw, 36.);
            out.shape(chip, 18., c(0x000000, 0.45));
            out.text(
                label,
                Rect::new(chip.x, chip.y + 5., chip.w, 26.),
                cs,
                WHITE,
                true,
            );
            x += cw + 8.;
        }
    }
}
/// Returns whether the whole block is one control (M) or tiles (L).
fn hdmi_block(
    out: &mut Scene,
    state: &State,
    assets: &Assets,
    index: usize,
    size: Size,
    r: Rect,
) -> bool {
    let inputs = hdmi_inputs(state);
    if size != Size::L {
        out.shadow(r, RADIUS, 24., 8., 0.16);
        match inputs.first() {
            Some(input) => input_tile(out, state, assets, input, r, RADIUS, true),
            None => out.glass(r, RADIUS),
        }
        out.border(r, RADIUS, 1., c(0xffffff, 0.08));
        return true;
    }
    out.glass(r, RADIUS);
    let pad = 16.;
    let gap = 14.;
    let tw = (r.w - 2. * pad - 2. * gap) / 3.;
    for (k, input) in inputs.iter().take(3).enumerate() {
        let t = Rect::new(
            r.x + pad + k as f32 * (tw + gap),
            r.y + pad,
            tw,
            r.h - 2. * pad,
        );
        let radius = w::inner_radius(RADIUS, pad);
        input_tile(out, state, assets, input, t, radius, false);
        if index != PREVIEW {
            let target = Target::WidgetTile(index, k);
            out.focus_ring(t, radius, state.focus_level(&target), state);
            out.control(target, t, true);
        }
    }
    false
}

// -------------------------------------------------------------- Smart Home

fn entity_icon(e: &Entity) -> &'static str {
    match e.domain.as_str() {
        "light" => "smart-light",
        "lock" => "smart-lock",
        "fan" => "smart-fan",
        "cover" => "smart-door",
        "sensor" | "climate" => "thermometer",
        "binary_sensor" => "eye",
        _ => "power",
    }
}
fn camera_picture(
    out: &mut Scene,
    state: &State,
    assets: &Assets,
    cam: Option<&Entity>,
    r: Rect,
    radius: f32,
    big: bool,
) {
    out.shape(r, radius, c(0x1b1f25, 1.));
    let snapshot = cam.and_then(|e| state.ha_snapshots.get(&e.id));
    if let Some(path) = snapshot {
        out.image(path.clone(), r, radius, false);
    } else {
        out.text(
            if cam.is_some() {
                "Waiting for the camera"
            } else {
                "No camera selected"
            },
            Rect::new(r.x + 16., r.y + r.h / 2. - 14., r.w - 32., 28.),
            ts(assets, 18., 500),
            c(0xffffff, 0.45),
            true,
        );
    }
    // LIVE chip.
    let inset = if big { 20. } else { 14. };
    let chip = Rect::new(r.x + inset, r.y + inset, 92., if big { 36. } else { 32. });
    out.shape(chip, chip.h / 2., c(0x181a1e, 0.6));
    out.shape(
        Rect::new(chip.x + 14., chip.y + chip.h / 2. - 5., 10., 10.),
        5.,
        c(0xff6b5e, 1.),
    );
    out.text(
        "LIVE",
        Rect::new(chip.x + 32., chip.y + (chip.h - 25.) / 2., 56., 25.),
        ts(assets, 18., 600),
        WHITE,
        false,
    );
    if let Some(e) = cam {
        if big {
            out.draw.push(Draw::RoundedGradient(
                Rect::new(r.x, r.y + r.h - 110., r.w, 110.),
                radius,
                c(0x000000, 0.),
                c(0x000000, 0.7),
            ));
        }
        let style = ts(assets, if big { 26. } else { 22. }, 600);
        let bottom = if big { 20. } else { 14. };
        let detail = if big && !e.area.is_empty() { 25. } else { 0. };
        lifted(
            out,
            &clip_weather_line(&e.name, r.w - 2. * inset, style, assets),
            Rect::new(
                r.x + inset + 4.,
                r.y + r.h - bottom - detail - style.size * 1.36,
                r.w - 2. * inset,
                style.size * 1.4,
            ),
            style,
            WHITE,
            false,
        );
        if detail > 0. {
            out.text(
                &e.area,
                Rect::new(
                    r.x + inset + 4.,
                    r.y + r.h - bottom - 25.,
                    r.w - 2. * inset,
                    25.,
                ),
                ts(assets, 18., 500),
                c(0xffffff, 0.75),
                false,
            );
        }
    }
}
fn device_tile(out: &mut Scene, state: &State, assets: &Assets, e: &Entity, r: Rect, radius: f32) {
    let on = e.on();
    // A device that is on is "chosen": accent outline; the fill is only focus.
    out.shape(r, radius, c(0xffffff, 0.10));
    choice(out, state, r, radius, on, 0.);
    let ink = WHITE;
    out.icon(
        assets,
        entity_icon(e),
        Rect::new(r.x + 16., r.y + 14., 30., 30.),
        ink,
    );
    let style = ts(assets, 18., 500);
    out.text(
        clip_weather_line(&e.name, r.w - 32., style, assets),
        Rect::new(r.x + 16., r.y + r.h - 14. - 28. - 25., r.w - 32., 25.),
        style,
        [ink[0], ink[1], ink[2], if on { 1. } else { 0.75 }],
        false,
    );
    out.text(
        smart_value(e),
        Rect::new(r.x + 16., r.y + r.h - 14. - 28., r.w - 32., 28.),
        ts(assets, 20., 600),
        ink,
        false,
    );
}
fn smart_block(
    out: &mut Scene,
    state: &State,
    assets: &Assets,
    index: usize,
    size: Size,
    r: Rect,
) -> bool {
    match size {
        Size::S => {
            out.glass(r, RADIUS);
            let Some(e) = smart_devices(state).first().copied() else {
                out.text(
                    state.preferences.language.t("noDevicesYet"),
                    Rect::new(r.x + 22., r.y + r.h / 2. - 14., r.w - 44., 28.),
                    ts(assets, 20., 500),
                    c(0xffffff, 0.7),
                    false,
                );
                return true;
            };
            let disc = Rect::new(r.x + 22., r.y + 22., 64., 64.);
            out.shape(disc, 32., c(0xffffff, 0.14));
            choice(out, state, disc, 32., e.on(), 0.);
            let ink = WHITE;
            out.icon(
                assets,
                entity_icon(e),
                Rect::new(disc.x + 16., disc.y + 16., 32., 32.),
                ink,
            );
            let x = r.x + 22.;
            let inner = r.w - 44.;
            out.text(
                &e.area,
                Rect::new(x, r.y + r.h - 22. - 28. - 36. - 25., inner, 25.),
                ts(assets, 18., 500),
                c(0xffffff, 0.7),
                false,
            );
            let ns = ts(assets, 26., 600);
            out.text(
                clip_weather_line(&e.name, inner, ns, assets),
                Rect::new(x, r.y + r.h - 22. - 28. - 36., inner, 36.),
                ns,
                WHITE,
                false,
            );
            out.text(
                smart_value(e),
                Rect::new(x, r.y + r.h - 22. - 28., inner, 28.),
                ts(assets, 20., 500),
                c(0xffffff, 0.9),
                false,
            );
            true
        }
        Size::M => {
            out.shadow(r, RADIUS, 24., 8., 0.16);
            camera_picture(out, state, assets, smart_camera(state), r, RADIUS, true);
            out.border(r, RADIUS, 1., c(0xffffff, 0.08));
            true
        }
        _ => {
            out.glass(r, RADIUS);
            let pad = 16.;
            let radius = w::inner_radius(RADIUS, pad);
            let cam = Rect::new(r.x + pad, r.y + pad, 400., r.h - 2. * pad);
            camera_picture(out, state, assets, smart_camera(state), cam, radius, false);
            if index != PREVIEW {
                let target = Target::Widget(index);
                out.focus_ring(cam, radius, state.focus_level(&target), state);
                out.control(target, cam, true);
            }
            let grid = Rect::new(
                cam.x + cam.w + 16.,
                r.y + pad,
                r.x + r.w - pad - cam.x - cam.w - 16.,
                r.h - 2. * pad,
            );
            let gap = 12.;
            let tw = (grid.w - gap) / 2.;
            let th = (grid.h - gap) / 2.;
            for (k, e) in smart_devices(state).into_iter().take(4).enumerate() {
                let t = Rect::new(
                    grid.x + (k % 2) as f32 * (tw + gap),
                    grid.y + (k / 2) as f32 * (th + gap),
                    tw,
                    th,
                );
                device_tile(out, state, assets, e, t, radius);
                if index != PREVIEW {
                    let target = Target::WidgetTile(index, k);
                    out.focus_ring(t, radius, state.focus_level(&target), state);
                    out.control(target, t, true);
                }
            }
            false
        }
    }
}

// --------------------------------------------------------------- text line

/// The parts of one text item: icon (or coin), text runs with colours.
fn text_item(state: &State, kind: Kind) -> (Option<String>, Option<String>, Vec<(String, Color)>) {
    match kind {
        Kind::Weather => {
            let (mood, reading) = weather_now(state);
            let Some(r) = reading else {
                return (
                    Some("weather-sun".into()),
                    None,
                    vec![("Weather".into(), WHITE)],
                );
            };
            let wind = forecast(state).map_or(r.wind_speed / 3.6, |f| f.wind_ms);
            (
                Some(hero_icon(mood, r).into()),
                None,
                vec![(
                    format!("{} · Wind {:.0} m/s", temp(state, r.temperature), wind),
                    WHITE,
                )],
            )
        }
        Kind::Crypto => {
            let symbol = state.preferences.widgets.main_coin.clone();
            match state.widget_data.quote(&symbol) {
                Some(q) => (
                    None,
                    Some(symbol),
                    vec![
                        (price(state, q.price), WHITE),
                        (
                            format!(
                                "{} {:.1}%",
                                if q.change_pct >= 0. { "▲" } else { "▼" },
                                q.change_pct.abs()
                            ),
                            trend(q.change_pct),
                        ),
                    ],
                ),
                None => (
                    None,
                    Some(symbol),
                    vec![(crypto_status(state).into(), c(0xffffff, 0.72))],
                ),
            }
        }
        Kind::Vietnam => {
            let gold = vn_line(state, "GOLD").unwrap_or_else(|| "Loading market data".into());
            let usd = vn_line(state, "USD");
            let mut line = format!("Gold {gold}");
            if let Some(usd) = usd {
                line.push_str(&format!(" · USD {usd}"));
            }
            (None, None, vec![(line, WHITE)])
        }
        Kind::News => {
            let title = state
                .preferences
                .widgets
                .rss_feeds
                .iter()
                .filter(|feed| feed.enabled)
                .find_map(|feed| state.vn_data.feeds.get(&feed.id))
                .and_then(|snapshot| snapshot.cached.as_ref())
                .and_then(|cached| cached.value.first())
                .map_or_else(|| "Loading news".to_owned(), |item| item.title.clone());
            (None, None, vec![(title, WHITE)])
        }
        Kind::Smart => {
            let lights = state
                .ha_entities
                .iter()
                .filter(|e| e.domain == "light" && e.on() && !e.hidden)
                .count();
            let mut line = smart_sensor(state)
                .map(|e| match e.state.parse::<f64>() {
                    Ok(v) if e.unit.contains('°') || e.device_class == "temperature" => {
                        format!("{} {v:.1}°", e.name)
                    }
                    _ => format!("{} {}", e.name, smart_value(e)),
                })
                .unwrap_or_default();
            if !line.is_empty() {
                line.push_str(" · ");
            }
            line.push_str(&match lights {
                0 => "Lights off".to_owned(),
                1 => "1 light on".to_owned(),
                n => format!("{n} lights on"),
            });
            (Some("thermometer".into()), None, vec![(line, WHITE)])
        }
        Kind::Hdmi => (None, None, vec![]),
    }
}
/// Width of a text item, for layout and hit boxes.
pub(super) fn text_item_width(assets: &Assets, state: &State, kind: Kind) -> f32 {
    let (icon, coin, runs) = text_item(state, kind);
    let style = ts(assets, 22., 500);
    let lead = if icon.is_some() || coin.is_some() {
        36.
    } else {
        0.
    };
    lead + runs
        .iter()
        .map(|(t, _)| width(assets, t, style))
        .sum::<f32>()
        + 10. * (runs.len().saturating_sub(1)) as f32
}
/// Text items that fit the line: (index, kind, content rect).
fn text_rects(state: &State, assets: &Assets, z: &Zone) -> Vec<(usize, Kind, Rect)> {
    let mut x = z.left;
    let mut out = Vec::new();
    for (i, kind) in &z.text {
        let wd = text_item_width(assets, state, *kind);
        if x + wd > crate::state::HOME_STRIP_RIGHT + 1. {
            break;
        }
        out.push((*i, *kind, Rect::new(x, z.top - 60., wd, 44.)));
        x += wd + 40.;
    }
    out
}
/// The pill a text item is focused and edited in: one shape for both.
fn text_pill(r: Rect) -> Rect {
    Rect::new(r.x - 14., r.y - 8., r.w + 28., r.h + 16.)
}
pub(super) fn text_line(out: &mut Scene, state: &State, assets: &Assets, z: &Zone) {
    let style = ts(assets, 22., 500);
    for (i, kind, r) in text_rects(state, assets, z) {
        let (x, y) = (r.x, r.y);
        let target = Target::WidgetText(i);
        let level = state.focus_level(&target);
        let pill = text_pill(r);
        if level > 0. {
            out.focus_ring(pill, pill.h / 2., level, state);
        }
        let (icon, coin, runs) = text_item(state, kind);
        let mut cx = x;
        if let Some(icon) = icon {
            out.icon(assets, &icon, Rect::new(cx, y + 9., 26., 26.), WHITE);
            cx += 36.;
        }
        if let Some(symbol) = coin {
            coin_disc(out, assets, &symbol, cx, y + 9., 26.);
            cx += 36.;
        }
        for (t, color) in runs {
            let tw = width(assets, &t, style);
            // Spare width: symbols such as ▲ may come from a fallback font.
            lifted(
                out,
                &t,
                Rect::new(cx, y + 7., tw + 40., 30.),
                style,
                color,
                false,
            );
            cx += tw + 10.;
        }
        out.control(target, pill, true);
    }
}

// --------------------------------------------------------------- edit mode

fn round_button(out: &mut Scene, state: &State, r: Rect, target: &Target) -> Color {
    let level = state.focus_level(target);
    out.shape(r, r.h / 2., c(0x3c3e44, 0.92));
    out.border(r, r.h / 2., 1., c(0xffffff, 0.18));
    if level > 0. {
        let at = out.draw.len();
        accent_fill(out, r, r.h / 2., state);
        motion::transform_group(&mut out.draw[at..], 0., 0., level);
    }
    blend(WHITE, accent_ink(state), level)
}
fn edit_chrome(out: &mut Scene, state: &State, assets: &Assets, z: &Zone) {
    let right = crate::state::HOME_STRIP_RIGHT;
    // Every widget, text or block, gets its own outline and its own «−» on
    // its top-left corner, so a button never sits closer to a neighbour.
    for (i, _, r) in text_rects(state, assets, z) {
        let pill = text_pill(r);
        out.border(pill, pill.h / 2., 1.5, c(0xffffff, 0.35));
        let b = Rect::new(pill.x - 16., pill.y - 16., 36., 36.);
        let target = Target::WidgetTextRemove(i);
        let ink = round_button(out, state, b, &target);
        out.shape(Rect::new(b.x + 11., b.y + 16.5, 14., 3.), 1.5, ink);
        out.control(target, b, true);
    }
    for (i, _, r) in &z.blocks {
        let lift = state.focus_level(&Target::Widget(*i));
        if lift > 0. {
            out.shadow(*r, RADIUS, 80., 34., 0.5 * lift);
        }
        let b = Rect::new(r.x - 18., r.y - 18., 44., 44.);
        let target = Target::WidgetRemove(*i);
        let ink = round_button(out, state, b, &target);
        out.shape(Rect::new(b.x + 14., b.y + 20.5, 16., 3.), 1.5, ink);
        out.control(target, b, true);
    }
    // Add widget and the hint, right-aligned under the blocks.
    let y = z.top + w::BLOCK_H + 22.;
    let hint = "Hold the wheel and drag  ·  Arrows move it  ·  Back finishes";
    let hs = ts(assets, 22., 500);
    let hw = width(assets, hint, hs) + 48.;
    let hint_r = Rect::new(right - hw, y, hw, 56.);
    out.glass(hint_r, 28.);
    out.text(hint, Rect::new(hint_r.x, y + 12., hw, 32.), hs, WHITE, true);
    let label = "Add widget";
    let ls = ts(assets, 22., 600);
    let aw = 18. + 20. + 8. + width(assets, label, ls) + 24.;
    let add = Rect::new(hint_r.x - 16. - aw, y, aw, 56.);
    let target = Target::WidgetAdd;
    let level = state.focus_level(&target);
    out.shape(add, 28., c(0xffffff, 0.14));
    if level > 0. {
        let at = out.draw.len();
        accent_fill(out, add, 28., state);
        motion::transform_group(&mut out.draw[at..], 0., 0., level);
    }
    let ink = blend(WHITE, accent_ink(state), level);
    out.shape(Rect::new(add.x + 18., add.y + 26.5, 20., 3.), 1.5, ink);
    out.shape(Rect::new(add.x + 26.5, add.y + 18., 3., 20.), 1.5, ink);
    out.text(
        label,
        Rect::new(add.x + 46., y + 12., aw - 46., 32.),
        ls,
        ink,
        false,
    );
    out.control(target, add, true);
}

/// Scale a composed group about (ox, oy): rects, radii, strokes, blurs and type.
pub(super) fn scale_group(draw: &mut [Draw], ox: f32, oy: f32, k: f32) {
    let sr = |r: &mut Rect| {
        r.x = ox + (r.x - ox) * k;
        r.y = oy + (r.y - oy) * k;
        r.w *= k;
        r.h *= k;
    };
    for d in draw {
        match d {
            Draw::Shape(r, radius, stroke, _)
            | Draw::DiagonalGradientBorder(r, radius, stroke, _, _) => {
                sr(r);
                *radius *= k;
                *stroke *= k;
            }
            Draw::RoundedGradient(r, radius, _, _)
            | Draw::DiagonalGradient(r, radius, _, _)
            | Draw::HGradient(r, radius, _, _)
            | Draw::Sheen(r, radius, _, _)
            | Draw::Image(_, r, radius, _)
            | Draw::TintedImage(_, r, radius, _, _) => {
                sr(r);
                *radius *= k;
            }
            Draw::Shadow(r, radius, blur, _) => {
                sr(r);
                *radius *= k;
                *blur *= k;
            }
            Draw::Text(_, r, style, _, _) => {
                sr(r);
                style.size *= k;
            }
            Draw::AppImage(_, r, _) => sr(r),
            Draw::Clip(Some(r)) => sr(r),
            Draw::RoundClip(Some((r, radius))) => {
                sr(r);
                *radius *= k;
            }
            _ => {}
        }
    }
}

// ---------------------------------------------------------- detail pages

pub(super) fn detail(out: &mut Scene, state: &State, assets: &Assets) {
    let Some(d) = state.widget_detail else {
        return;
    };
    out.controls.clear();
    out.draw.push(Draw::Clip(None));
    let start = out.draw.len();
    out.shape(Rect::new(0., 0., 1920., 1080.), 0., c(0x050608, 0.62));
    match d {
        Detail::Weather { tab } => weather_detail(out, state, assets, tab),
        Detail::Crypto { coin } => crypto_detail(out, state, assets, coin),
        Detail::Vietnam => vietnam_detail(out, state, assets),
        Detail::News { feed } => news_detail(out, state, assets, feed),
        Detail::NewsAll => news_all_detail(out, state, assets),
        Detail::NewsArticle { index } => news_article_detail(out, state, assets, index),
        Detail::NewsDigest => news_digest_detail(out, state, assets),
    }
    if let Some(opened) = state.widget_detail_started
        && !state.preferences.reduced_motion
    {
        let t = motion::progress(opened.elapsed().as_secs_f32(), motion::PANEL_IN);
        motion::transform_group(&mut out.draw[start..], 0., 16. * (1. - t), t);
    }
}

fn vietnam_detail(out: &mut Scene, state: &State, assets: &Assets) {
    let panel = Rect::new(48., 48., 1824., 984.);
    out.shadow(panel, 40., 80., 30., 0.5);
    out.glass(panel, 40.);
    close(out, state, assets, 1744., 96.);
    out.text(
        state.preferences.language.t("vnMarket"),
        Rect::new(112., 100., 900., 64.),
        td(assets, 46.),
        WHITE,
        false,
    );
    let lang = state.preferences.language;
    use crate::widgets_vn::data::{
        FUEL_TTL, FX_TTL, GOLD_TTL, MAX_FUEL_AGE, MAX_FX_AGE, MAX_GOLD_AGE, MAX_STOCKS_AGE,
        stock_ttl,
    };
    vn_detail_row(
        out,
        state,
        assets,
        lang.t("vnGold"),
        "GOLD",
        &state.vn_data.gold,
        GOLD_TTL,
        MAX_GOLD_AGE,
        0,
    );
    vn_detail_row(
        out,
        state,
        assets,
        lang.t("vnFuel"),
        "FUEL",
        &state.vn_data.fuel,
        FUEL_TTL,
        MAX_FUEL_AGE,
        1,
    );
    vn_detail_row(
        out,
        state,
        assets,
        lang.t("vnExchange"),
        "USD",
        &state.vn_data.fx,
        FX_TTL,
        MAX_FX_AGE,
        2,
    );
    vn_detail_row(
        out,
        state,
        assets,
        lang.t("vnStocks"),
        "STOCKS",
        &state.vn_data.stocks,
        stock_ttl(now_unix()),
        MAX_STOCKS_AGE,
        3,
    );
}

fn vn_detail_row<T>(
    out: &mut Scene,
    state: &State,
    assets: &Assets,
    title: &str,
    key: &str,
    snapshot: &crate::widgets_vn::data::Snapshot<T>,
    ttl: std::time::Duration,
    max_age: std::time::Duration,
    index: usize,
) {
    let y = 220. + index as f32 * 170.;
    let (status, color) = vn_status(state.preferences.language, snapshot, ttl, max_age);
    out.text(
        title,
        Rect::new(112., y, 520., 46.),
        ts(assets, 28., 600),
        WHITE,
        false,
    );
    out.text(
        status,
        Rect::new(1480., y + 4., 220., 36.),
        ts(assets, 20., 600).right(),
        color,
        false,
    );
    let value = vn_line(state, key).unwrap_or_else(|| {
        snapshot
            .error
            .as_deref()
            .unwrap_or(if snapshot.loading {
                "Loading"
            } else {
                "No data available"
            })
            .to_owned()
    });
    out.text(
        crate::view::tvos_settings_view::ellipsis_for_smart(
            assets,
            &value,
            ts(assets, 24., 500),
            1500.,
        ),
        Rect::new(112., y + 56., 1500., 40.),
        ts(assets, 24., 500),
        c(0xffffff, 0.82),
        false,
    );
}

fn news_detail(out: &mut Scene, state: &State, assets: &Assets, feed_index: usize) {
    let panel = Rect::new(48., 48., 1824., 984.);
    out.shadow(panel, 40., 80., 30., 0.5);
    out.glass(panel, 40.);
    close(out, state, assets, 1744., 96.);
    let feeds: Vec<_> = state
        .preferences
        .widgets
        .rss_feeds
        .iter()
        .filter(|feed| feed.enabled)
        .collect();
    let Some(feed) = feeds.get(feed_index.min(feeds.len().saturating_sub(1))) else {
        out.text(
            "No news sources enabled",
            Rect::new(112., 220., 1500., 50.),
            ts(assets, 28., 500),
            WHITE,
            false,
        );
        return;
    };
    if feeds.len() > 1 {
        let labels: Vec<String> = feeds
            .iter()
            .map(|feed| {
                let group = match feed.group {
                    crate::widgets_vn::rss::FeedGroup::News => "News",
                    crate::widgets_vn::rss::FeedGroup::Football => "Football",
                };
                format!("{group} · {}", feed.title)
            })
            .collect();
        let labels: Vec<&str> = labels.iter().map(String::as_str).collect();
        tabs(
            out,
            state,
            assets,
            &labels,
            feed_index.min(feeds.len() - 1),
            112.,
            176.,
        );
    } else {
        out.text(
            &feed.title,
            Rect::new(112., 176., 1300., 48.),
            ts(assets, 27., 600),
            WHITE,
            false,
        );
    }
    let Some(snapshot) = state.vn_data.feeds.get(&feed.id) else {
        out.text(
            "Loading news",
            Rect::new(112., 286., 1500., 44.),
            ts(assets, 24., 500),
            c(0xffffff, 0.72),
            false,
        );
        return;
    };
    let (status, color) = vn_status(
        state.preferences.language,
        snapshot,
        std::time::Duration::from_secs(20 * 60),
        std::time::Duration::from_secs(48 * 60 * 60),
    );
    out.text(
        status,
        Rect::new(1480., 182., 220., 36.),
        ts(assets, 20., 600).right(),
        color,
        false,
    );
    if snapshot.freshness(
        now_unix(),
        std::time::Duration::from_secs(20 * 60),
        std::time::Duration::from_secs(48 * 60 * 60),
    ) == crate::widgets_vn::data::Freshness::Error
    {
        out.text(
            snapshot.error.as_deref().unwrap_or("News unavailable"),
            Rect::new(112., 286., 1500., 44.),
            ts(assets, 24., 500),
            c(0xffffff, 0.72),
            false,
        );
        return;
    }
    let Some(cached) = snapshot.cached.as_ref() else {
        out.text(
            snapshot.error.as_deref().unwrap_or(if snapshot.loading {
                "Loading news"
            } else {
                "News unavailable"
            }),
            Rect::new(112., 286., 1500., 44.),
            ts(assets, 24., 500),
            c(0xffffff, 0.72),
            false,
        );
        return;
    };
    for (index, item) in cached.value.iter().take(8).enumerate() {
        let y = 270. + index as f32 * 92.;
        let thumbnail = Rect::new(112., y + 4., 88., 70.);
        if let Some(path) = item.cached_thumbnail.as_ref() {
            out.image(path.clone(), thumbnail, 8., false);
        } else {
            out.shape(thumbnail, 8., c(0xffffff, 0.06));
        }
        let tx = 216.;
        let tw = 1490.;
        // Title: at least two lines, ellipsized only beyond them.
        let title_style = ts(assets, 20., 500).leading(1.16);
        out.text(
            &item.title,
            Rect::new(tx, y + 4., tw, 48.),
            title_style,
            WHITE,
            false,
        );
        // Short description: at least two lines, ellipsized only beyond them.
        let blurb = plain_news_text(&item.description);
        if !blurb.is_empty() {
            let desc_style = ts(assets, 13., 500).leading(1.18);
            out.text(
                &blurb,
                Rect::new(tx, y + 52., tw, 34.),
                desc_style,
                c(0xffffff, 0.74),
                false,
            );
        }
    }
}

fn news_all_detail(out: &mut Scene, state: &State, assets: &Assets) {
    let panel = Rect::new(48., 48., 1824., 984.);
    out.shadow(panel, 40., 80., 30., 0.5);
    out.glass(panel, 40.);
    close(out, state, assets, 1744., 96.);
    let language = state.preferences.language;
    out.text(
        language.t("newsAll"),
        Rect::new(112., 100., 700., 64.),
        td(assets, 46.),
        WHITE,
        false,
    );
    let news = state.news_items();
    if news.is_empty() {
        out.text(
            language.t("newsEmpty"),
            Rect::new(112., 220., 1500., 50.),
            ts(assets, 28., 500),
            c(0xffffff, 0.78),
            false,
        );
        return;
    }
    let now = now_unix();
    // CSS-grid style auto-fill columns over every fetched RSS item: the content
    // is taller than the panel, so it reflows across as many columns as the
    // width allows and scrolls with the mouse wheel (never a fixed count).
    let layout = news_all_layout(state, assets);
    let scroll = state.news_all_scroll;
    let clip = Rect::new(
        layout.left - 40.,
        layout.top - 6.,
        1656. + 80.,
        layout.viewport_h + 12.,
    );
    out.draw.push(Draw::Clip(Some(clip)));
    for i in 0..layout.count {
        let (x, y, w, h) = layout.cell(i);
        let row_y = y - scroll;
        // Cull rows scrolled fully out of the visible band.
        if row_y + h < clip.y || row_y > clip.y + clip.h {
            continue;
        }
        let (feed, item) = &news[i];
        news_list_row(
            out,
            state,
            assets,
            feed,
            item,
            Rect::new(x, row_y, w, h),
            now,
        );
    }
    out.draw.push(Draw::Clip(None));
}

pub(super) fn news_all_layout(
    state: &State,
    assets: &Assets,
) -> crate::widgets_state::NewsAllLayout {
    let items = state.news_items();
    let base = crate::widgets_state::NewsAllLayout::new(items.len());
    let text_w = base.col_w - 128.;
    let title_style = ts(assets, 14., 600).leading(1.12);
    let desc_style = ts(assets, 11.5, 500).leading(1.18);
    let mut row_heights: Vec<f32> = vec![108.0; items.len().div_ceil(base.cols).max(1)];
    for (index, (_, item)) in items.iter().enumerate() {
        let title_h = assets.lines(&item.title, title_style, text_w).max(1) as f32
            * title_style.size
            * title_style.line_height
            + 1.;
        let description = plain_news_text(&item.description);
        let desc_h = if description.is_empty() {
            0.
        } else {
            assets.lines(&description, desc_style, text_w).max(1) as f32
                * desc_style.size
                * desc_style.line_height
                + 1.
        };
        let needed_h = (37. + title_h + desc_h).max(108.);
        let row = index / base.cols;
        row_heights[row] = row_heights[row].max(needed_h);
    }
    crate::widgets_state::NewsAllLayout::with_row_heights(items.len(), row_heights)
}

/// A wrapped list row: image, full title and description, plus relative time.
fn news_list_row(
    out: &mut Scene,
    state: &State,
    assets: &Assets,
    _feed: &crate::widgets_vn::rss::Feed,
    item: &crate::widgets_vn::rss::Item,
    r: Rect,
    now: u64,
) {
    out.shape(r, 14., c(0xffffff, 0.05));
    out.border(r, 14., 1., c(0xffffff, 0.08));
    let thumb = Rect::new(r.x + 10., r.y + 9., 96., r.h - 18.);
    if let Some(path) = item.cached_thumbnail.as_ref() {
        out.image(path.clone(), thumb, 8., false);
    } else {
        out.shape(thumb, 8., c(0xffffff, 0.06));
    }
    let tx = thumb.x + thumb.w + 12.;
    let tw = r.x + r.w - tx - 10.;
    let title_style = ts(assets, 14., 600).leading(1.12);
    let title_h = assets.lines(&item.title, title_style, tw).max(1) as f32
        * title_style.size
        * title_style.line_height
        + 1.;
    out.text(
        &item.title,
        Rect::new(tx, r.y + 9., tw, title_h),
        title_style,
        WHITE,
        false,
    );
    let blurb = plain_news_text(&item.description);
    if !blurb.is_empty() {
        let desc_style = ts(assets, 11.5, 500).leading(1.18);
        let desc_h = assets.lines(&blurb, desc_style, tw).max(1) as f32
            * desc_style.size
            * desc_style.line_height
            + 1.;
        out.text(
            &blurb,
            Rect::new(tx, r.y + 9. + title_h + 4., tw, desc_h),
            desc_style,
            c(0xffffff, 0.74),
            false,
        );
    }
    // Live relative timestamp pinned to the bottom of the row.
    let ago = news_ago(&item.published, state.preferences.language, now);
    out.text(
        &ago,
        Rect::new(tx, r.y + r.h - 20., tw, 15.),
        ts(assets, 10.5, 600),
        c(0x8fe3a8, 0.9),
        false,
    );
    // Read-only list row: content is shown inline in the shared panel.
}

/// Live relative time for an RSS `pubDate` (RFC 2822 or ISO-8601): minutes,
/// hours, or the localized date once it is a day old. Falls back to the raw
/// value when it cannot be parsed.
fn news_ago(published: &str, lang: crate::i18n::Language, now: u64) -> String {
    use time::format_description::well_known::{Rfc2822, Rfc3339};
    let parsed = time::OffsetDateTime::parse(published, &Rfc3339)
        .or_else(|_| time::OffsetDateTime::parse(published, &Rfc2822))
        .ok();
    let Some(secs) = parsed.map(|dt| (now as i64) - dt.unix_timestamp()) else {
        return published.to_string();
    };
    if secs < 0 {
        return lang.t("newsJustNow").to_owned();
    }
    let minutes = secs / 60;
    if minutes < 60 {
        if minutes == 0 {
            return lang.t("newsJustNow").to_owned();
        }
        return lang.format("newsAgoMinutes", &[("n", &minutes.to_string())]);
    }
    let hours = secs / 3600;
    if hours < 24 {
        return lang.format("newsAgoHours", &[("n", &hours.to_string())]);
    }
    // A day or more: use the system's own localized date format.
    parsed
        .and_then(|dt| Some(lang.date(dt)))
        .unwrap_or_else(|| published.to_string())
}

fn news_digest_detail(out: &mut Scene, state: &State, assets: &Assets) {
    let panel = Rect::new(48., 48., 1824., 984.);
    out.shadow(panel, 40., 80., 30., 0.5);
    out.glass(panel, 40.);
    close(out, state, assets, 1744., 96.);
    let lang = state.preferences.language;
    out.text(
        lang.t("newsAll"),
        Rect::new(112., 100., 900., 64.),
        td(assets, 46.),
        WHITE,
        false,
    );

    // Read-aloud controls top-right: Read/Stop, driven by the live TTS flag.
    let reading = state.tts_reading;
    let play_r = Rect::new(1500., 108., 150., 48.);
    let stop_r = Rect::new(1662., 108., 106., 48.);
    news_pill(
        out,
        state,
        assets,
        play_r,
        &Target::NewsDigestPlay,
        &lang.t("newsTtsPlay"),
        Some("play"),
    );
    // The Stop pill is only an active control while reading.
    out.shape(stop_r, stop_r.h / 2., c(0x10151c, 0.76));
    out.border(stop_r, stop_r.h / 2., 1., c(0xffffff, 0.13));
    if reading {
        let _ = choice(out, state, stop_r, stop_r.h / 2., false, state.focus_level(&Target::NewsDigestStop));
        out.icon(
            assets,
            "pause",
            Rect::new(stop_r.x + 12., stop_r.y + (stop_r.h - 18.) / 2., 18., 18.),
            c(0xffffff, 0.9),
        );
        out.text(
            lang.t("newsTtsStop"),
            Rect::new(stop_r.x + 36., stop_r.y + (stop_r.h - 20.) / 2., stop_r.w - 48., 20.),
            ts(assets, 14., 600),
            c(0xffffff, 0.9),
            false,
        );
        out.control(Target::NewsDigestStop, stop_r, false);
    } else {
        out.text(
            lang.t("newsTtsReading"),
            Rect::new(stop_r.x + 12., stop_r.y + (stop_r.h - 20.) / 2., stop_r.w - 24., 20.),
            ts(assets, 13., 500),
            c(0xffffff, 0.4),
            false,
        );
    }

    let items = state.news_items();
    if items.is_empty() {
        out.text(
            lang.t("newsEmpty"),
            Rect::new(112., 220., 1500., 50.),
            ts(assets, 28., 500),
            c(0xffffff, 0.78),
            false,
        );
        return;
    }

    // Left column: the latest RSS headlines, without a generated summary.
    let intro = lang.format(
        "newsSummaryIntro",
        &[("count", &items.len().to_string())],
    );
    out.text(
        &intro,
        Rect::new(112., 210., 1000., 40.),
        ts(assets, 22., 600),
        c(0xffffff, 0.85),
        false,
    );
    let x = 112.;
    let w = 1000.;
    let mut y = 268.;
    for (feed, item) in items.iter().take(5) {
        out.text(
            &item.title,
            Rect::new(x, y, w, 40.),
            ts(assets, 18., 550).leading(1.15),
            WHITE,
            false,
        );

        out.text(
            &feed.title,
            Rect::new(x + 16., y + 40., w - 56., 20.),
            ts(assets, 13., 500),
            c(0x8fe3a8, 0.9),
            false,
        );
        y += 40. + 20. + 14.;
    }

    // Right column: the source-distribution chart (headlines per source).
    let counts = state.news_source_counts();
    let cx = 1180.;
    let cw = 588.;
    out.text(
        lang.t("newsChartTitle"),
        Rect::new(cx, 210., cw, 32.),
        ts(assets, 18., 700),
        c(0xffffff, 0.9),
        false,
    );
    let max = counts.iter().map(|(_, _, n)| *n).max().unwrap_or(1).max(1);
    let bar_top = 264.;
    let bar_gap = 18.;
    let bar_h = 30.;
    for (i, (_id, name, n)) in counts.iter().take(5).enumerate() {
        let by = bar_top + i as f32 * (bar_h + bar_gap + 22.);
        // Source label above the bar.
        out.text(
            crate::view::tvos_settings_view::ellipsis_for_smart(
                assets,
                name,
                ts(assets, 14., 600),
                cw - 70.,
            ),
            Rect::new(cx, by, cw - 70., 20.),
            ts(assets, 14., 600),
            c(0xffffff, 0.7),
            false,
        );
        // Count to the right of the bar.
        out.text(
            &n.to_string(),
            Rect::new(cx + cw - 44., by, 40., 20.),
            ts(assets, 14., 700).right(),
            c(0xffffff, 0.9),
            false,
        );
        // The bar itself: filled width proportional to the count.
        let track = Rect::new(cx, by + 24., cw, 12.);
        out.shape(track, 6., c(0xffffff, 0.08));
        let fill_w = (cw * *n as f32 / max as f32).max(8.);
        out.shape(
            Rect::new(cx, by + 24., fill_w, 12.),
            6.,
            c(0x8fe3a8, 0.95),
        );
    }
}

fn news_article_detail(out: &mut Scene, state: &State, assets: &Assets, index: usize) {
    let panel = Rect::new(48., 48., 1824., 984.);
    out.shadow(panel, 40., 80., 30., 0.5);
    out.glass(panel, 40.);
    close(out, state, assets, 1744., 96.);
    let news = state.news_items();
    let Some((feed, item)) = news.get(index) else {
        out.text(
            state.preferences.language.t("newsUnavailable"),
            Rect::new(112., 220., 1500., 50.),
            ts(assets, 28., 500),
            c(0xffffff, 0.78),
            false,
        );
        return;
    };
    let image = Rect::new(112., 176., 760., 428.);
    out.shape(image, 24., c(0x0c1016, 0.96));
    if let Some(path) = item.cached_thumbnail.as_ref() {
        out.image(path.clone(), image, 24., false);
    } else {
        news_placeholder(out, assets, feed, image, true);
    }
    let source_style = ts(assets, 17., 600);
    let source = crate::view::tvos_settings_view::ellipsis_for_smart(
        assets,
        &feed.title,
        source_style,
        700.,
    );
    let source_w = width(assets, &source, source_style) + 22.;
    out.shape(
        Rect::new(image.x + 16., image.y + 16., source_w, 30.),
        15.,
        c(0, 0.58),
    );
    out.text(
        &source,
        Rect::new(image.x + 27., image.y + 21., source_w, 22.),
        source_style,
        c(0xffffff, 0.92),
        false,
    );

    let x = 912.;
    let w = 880.;
    if !item.published.is_empty() {
        out.text(
            &item.published,
            Rect::new(x, 178., w, 24.),
            ts(assets, 16., 500),
            c(0xffffff, 0.5),
            false,
        );
    }
    out.text(
        &item.title,
        Rect::new(x, 208., w, 190.),
        ts(assets, 34., 700).leading(1.14),
        WHITE,
        false,
    );
    let description = plain_news_text(&item.description);
    if description.is_empty() {
        out.text(
            &item.title,
            Rect::new(x, 430., w, 520.),
            ts(assets, 22., 500).leading(1.45),
            c(0xffffff, 0.86),
            false,
        );
    } else {
        out.text(
            description,
            Rect::new(x, 430., w, 520.),
            ts(assets, 22., 500).leading(1.45),
            c(0xffffff, 0.86),
            false,
        );
    }
    // The reading popup is summary-only: the native renderer cannot host the
    // article's iframe, and most sources block X-Frame-Options/CSP framing.
    // Offer the external browser as the fallback to read the full story.
    let link_ok = item.link.trim().starts_with("http");
    if link_ok {
        let label = state.preferences.language.t("newsOpenBrowser");
        let hint = state.preferences.language.t("newsOpenBrowserHint");
        let pill = Rect::new(x, 948., w, 64.);
        let level = state.focus_level(&Target::NewsOpenBrowser);
        out.shape(pill, 32., c(0x10151c, 0.76));
        out.border(pill, 32., 1., c(0xffffff, 0.13));
        let _ = choice(out, state, pill, 32., false, level);
        let ink = blend(c(0xffffff, 0.9), accent_ink(state), level);
        out.icon(
            assets,
            "globe",
            Rect::new(pill.x + 20., pill.y + (pill.h - 24.) / 2., 24., 24.),
            ink,
        );
        out.text(
            label,
            Rect::new(pill.x + 54., pill.y + (pill.h - 26.) / 2., pill.w - 54. - 40., 26.),
            ts(assets, 20., 650),
            ink,
            false,
        );
        out.text(
            crate::view::tvos_settings_view::ellipsis_for_smart(assets, &hint, ts(assets, 15., 500), pill.w - 60.),
            Rect::new(pill.x + 54., pill.y + pill.h - 20., pill.w - 60., 16.),
            ts(assets, 15., 500),
            c(0xffffff, 0.55 + 0.1 * level),
            false,
        );
        out.control(Target::NewsOpenBrowser, pill, false);
        out.focus_ring(pill, 32., level, state);
    }
}

/// One filled element per screen: focus fills with the accent, the chosen
/// item without focus keeps only an accent outline (like `view::sub_tab`).
/// Returns the ink level: 1 on the fill, 0 on the outline.
pub(super) fn choice(
    out: &mut Scene,
    state: &State,
    r: Rect,
    radius: f32,
    selected: bool,
    focus: f32,
) -> f32 {
    if selected && focus < 1. {
        const W: f32 = 2.5;
        let (a, b) = state.accent_colors();
        let b = if state.preferences.accent.kind == "gradient" {
            b
        } else {
            a
        };
        let alpha = 1. - focus;
        out.draw.push(Draw::DiagonalGradientBorder(
            r.inset(W / 2.),
            radius - W / 2.,
            W,
            c(a, alpha),
            c(b, alpha),
        ));
    }
    if focus > 0. {
        let at = out.draw.len();
        accent_fill(out, r, radius, state);
        motion::transform_group(&mut out.draw[at..], 0., 0., focus);
    }
    focus
}
fn tabs(
    out: &mut Scene,
    state: &State,
    assets: &Assets,
    labels: &[&str],
    selected: usize,
    x: f32,
    y: f32,
) {
    let style = ts(assets, 22., 500);
    let mut x = x;
    for (i, label) in labels.iter().enumerate() {
        let wd = width(assets, label, style) + 60.;
        let r = Rect::new(x, y, wd, 64.);
        let target = Target::WidgetTab(i);
        out.shape(r, 32., c(0xffffff, 0.14));
        let on = choice(
            out,
            state,
            r,
            32.,
            i == selected,
            state.focus_level(&target),
        );
        out.text(
            *label,
            Rect::new(r.x, y + 16., wd, 32.),
            style,
            blend(WHITE, accent_ink(state), on),
            true,
        );
        out.control(target, r, false);
        x += wd + 16.;
    }
}
fn close(out: &mut Scene, state: &State, assets: &Assets, x: f32, y: f32) {
    let r = Rect::new(x, y, 64., 64.);
    movie_view::close_button(
        out,
        state,
        assets,
        r,
        "close",
        state.focus_level(&Target::WidgetClose),
    );
    out.control(Target::WidgetClose, r, false);
}
fn tile_head(out: &mut Scene, assets: &Assets, icon: &str, label: &str, x: f32, y: f32) {
    out.icon(
        assets,
        icon,
        Rect::new(x, y + 2., 20., 20.),
        c(0xffffff, 0.72),
    );
    out.text(
        label,
        Rect::new(x + 28., y, 400., 25.),
        ts(assets, 18., 500).tracking(0.03),
        c(0xffffff, 0.72),
        false,
    );
}
fn compass(deg: f64) -> &'static str {
    const NAMES: [&str; 8] = [
        "north",
        "northeast",
        "east",
        "southeast",
        "south",
        "southwest",
        "west",
        "northwest",
    ];
    NAMES[(((deg % 360. + 360.) % 360. + 22.5) / 45.) as usize % 8]
}
fn uv_word(uv: f64) -> &'static str {
    match uv {
        u if u < 3. => "Low",
        u if u < 6. => "Moderate",
        u if u < 8. => "High",
        u if u < 11. => "Very high",
        _ => "Extreme",
    }
}
fn weather_detail(out: &mut Scene, state: &State, assets: &Assets, tab: usize) {
    let (mood, reading) = weather_now(state);
    let panel = Rect::new(48., 48., 1824., 984.);
    out.shadow(panel, 40., 80., 30., 0.5);
    sky_plate(out, state, assets, panel, 40., mood);
    out.draw.push(Draw::RoundedGradient(
        Rect::new(panel.x, panel.y + panel.h * 0.3, panel.w, panel.h * 0.7),
        40.,
        c(0x0a0e18, 0.),
        c(0x0a0e18, 0.55),
    ));
    let lang = state.preferences.language;
    close(out, state, assets, 1744., 112.);
    tabs(
        out,
        state,
        assets,
        &[
            lang.t("weatherToday"),
            lang.t("weatherTomorrow"),
            lang.t("weatherTenDays"),
        ],
        tab,
        112.,
        420.,
    );
    let f = forecast(state);
    city_line(out, state, assets, 112., 104., 560., 24.);
    let Some(now) = reading else {
        out.text(
            "Forecast unavailable",
            Rect::new(112., 200., 560., 46.),
            ts(assets, 34., 500),
            WHITE,
            false,
        );
        return;
    };
    lifted(
        out,
        &temp(state, now.temperature),
        Rect::new(112., 140., 560., 170.),
        td(assets, 150.),
        WHITE,
        false,
    );
    lifted(
        out,
        &condition_text(state, now),
        Rect::new(112., 305., 560., 46.),
        ts(assets, 34., 500),
        WHITE,
        false,
    );
    let mut line = high_low(state).unwrap_or_default();
    if let Some(f) = f
        && f.feels_like.is_finite()
    {
        let feels = lang.format(
            "weatherFeelsLike",
            &[("temp", &temp(state, f.feels_like))],
        );
        line = format!("{line}  ·  {feels}");
    }
    lifted(
        out,
        &line,
        Rect::new(112., 357., 560., 30.),
        ts(assets, 22., 500),
        c(0xffffff, 0.85),
        false,
    );

    let plate = |out: &mut Scene, r: Rect| {
        out.shape(r, RADIUS, c(0xffffff, 0.13));
        out.border(r, RADIUS, 1., c(0xffffff, 0.10));
    };
    // Hourly (or ten days) across the top right.
    let hourly = Rect::new(712., 196., 1096., 292.);
    plate(out, hourly);
    let Some(f) = f else {
        out.text(
            lang.t("weatherUpdating"),
            Rect::new(hourly.x + 28., hourly.y + 120., 600., 34.),
            ts(assets, 24., 500),
            c(0xffffff, 0.8),
            false,
        );
        return;
    };
    tile_head(
        out,
        assets,
        "clock",
        if tab == 2 {
            lang.t("weatherTenDay")
        } else {
            lang.t("weatherHourly")
        },
        hourly.x + 28.,
        hourly.y + 20.,
    );
    let summary = {
        let rainy = f
            .hours
            .iter()
            .find(|h| h.day == if tab == 1 { 1 } else { 0 } && h.rain_chance >= 50.);
        match rainy {
            Some(h) => lang.format(
                "weatherRainLikely",
                &[("time", &format!("{:02}:00", h.hour))],
            ),
            None => lang.t("weatherNoRain").to_owned(),
        }
    };
    if tab != 2 {
        out.text(
            &summary,
            Rect::new(hourly.x + hourly.w - 28. - 600., hourly.y + 18., 600., 28.),
            ts(assets, 20., 500).right(),
            c(0xffffff, 0.8),
            false,
        );
    }
    // (label, icon, extra, value, highlighted)
    let cols: Vec<(String, &str, String, String, bool)> = match tab {
        2 => f
            .days
            .iter()
            .take(10)
            .enumerate()
            .map(|(i, d)| {
                (
                    if i == 0 {
                        lang.t("weatherToday").to_owned()
                    } else {
                        w::WEEKDAYS[d.weekday as usize % 7].into()
                    },
                    condition_icon(weather::condition(synthetic(d.code, true, d.max)).icon),
                    if d.rain_chance >= 20. {
                        format!("{:.0}%", d.rain_chance)
                    } else {
                        String::new()
                    },
                    deg(state, d.max),
                    i == 0,
                )
            })
            .collect(),
        _ => {
            let list: Vec<&w::Hour> = if tab == 1 {
                f.hours
                    .iter()
                    .filter(|h| h.day == 1 && h.hour >= 8)
                    .take(12)
                    .collect()
            } else {
                f.hours.iter().take(12).collect()
            };
            list.iter()
                .enumerate()
                .map(|(i, h)| {
                    (
                        if i == 0 && tab == 0 {
                            lang.t("weatherNow").to_owned()
                        } else {
                            format!("{:02}", h.hour)
                        },
                        condition_icon(
                            weather::condition(synthetic(h.code, h.is_day, h.temperature)).icon,
                        ),
                        if h.rain_chance >= 20. {
                            format!("{:.0}%", h.rain_chance)
                        } else {
                            String::new()
                        },
                        deg(state, h.temperature),
                        i == 0 && tab == 0,
                    )
                })
                .collect()
        }
    };
    let n = if tab == 2 { 10 } else { 12 };
    let grid = Rect::new(
        hourly.x + 28.,
        hourly.y + 60.,
        hourly.w - 56.,
        hourly.h - 80.,
    );
    let cw = grid.w / n as f32;
    for (i, (label, icon, extra, value, hi)) in cols.iter().enumerate() {
        let x = grid.x + i as f32 * cw;
        if *hi {
            out.shape(Rect::new(x, grid.y, cw, grid.h), 16., c(0xffffff, 0.14));
        }
        out.text(
            label,
            Rect::new(x, grid.y + 14., cw, 30.),
            ts(assets, 22., 500),
            c(0xffffff, if *hi { 1. } else { 0.78 }),
            true,
        );
        out.icon(
            assets,
            icon,
            Rect::new(x + cw / 2. - 18., grid.y + 62., 36., 36.),
            WHITE,
        );
        out.text(
            extra,
            Rect::new(x, grid.y + 102., cw, 25.),
            ts(assets, 18., 500),
            c(0x9fdcff, 1.),
            true,
        );
        out.text(
            value,
            Rect::new(x, grid.y + grid.h - 14. - 41., cw, 41.),
            ts(assets, 30., 600),
            WHITE,
            true,
        );
    }
    // Seven days, left.
    let week = Rect::new(112., 504., 560., 464.);
    plate(out, week);
    tile_head(
        out,
        assets,
        "list",
        lang.t("weatherSevenDay"),
        week.x + 26.,
        week.y + 22.,
    );
    days(
        out,
        state,
        assets,
        &f.days,
        7,
        Rect::new(week.x + 26., week.y + 58., week.w - 52., 7. * 52.),
        DayScale {
            size: 22.,
            icon: 30.,
        },
    );
    // Six conditions tiles.
    let today = f.days.first();
    let tiles: [(&str, &str, String, String); 6] = [
        (
            "WIND",
            "weather-cloud",
            format!("{:.0} m/s", f.wind_ms),
            format!(
                "Gusts up to {:.0} m/s\nfrom the {}",
                f.gust_ms,
                compass(f.wind_dir)
            ),
        ),
        (
            "HUMIDITY",
            "weather-drizzle",
            format!("{:.0}%", f.humidity),
            if f.dew_point.is_finite() {
                format!("Dew point {}", temp(state, f.dew_point))
            } else {
                String::new()
            },
        ),
        (
            "UV INDEX",
            "weather-sun",
            format!("{:.0}", f.uv),
            uv_word(f.uv).to_owned(),
        ),
        (
            "SUNSET",
            "weather-moon",
            f.sunset.clone(),
            format!("Sunrise {}", f.sunrise),
        ),
        (
            "RAIN",
            "weather-rain",
            format!("{:.0} mm", today.map_or(0., |d| d.rain_mm)),
            format!("Chance today {:.0}%", today.map_or(0., |d| d.rain_chance)),
        ),
        (
            "PRESSURE",
            "clock",
            if f.pressure.is_finite() {
                format!("{:.0} hPa", f.pressure)
            } else {
                "—".into()
            },
            if f.visibility_km.is_finite() {
                format!("Visibility {:.0} km", f.visibility_km)
            } else {
                String::new()
            },
        ),
    ];
    for (k, (label, icon, value, sub)) in tiles.iter().enumerate() {
        let r = Rect::new(
            712. + (k % 3) as f32 * 373.,
            504. + (k / 3) as f32 * 242.,
            349.,
            222.,
        );
        plate(out, r);
        tile_head(out, assets, icon, label, r.x + 24., r.y + 22.);
        out.text(
            value,
            Rect::new(r.x + 24., r.y + 54., r.w - 48., 56.),
            td(assets, 44.),
            WHITE,
            false,
        );
        if k == 2 {
            let bar = Rect::new(r.x + 24., r.y + 122., r.w - 48., 8.);
            let stops = [0x6fdc8c, 0xf5e050, 0xffa04d, 0xff5d5d, 0xb46bff];
            let seg = bar.w / 4.;
            for s in 0..4 {
                let sr = Rect::new(
                    bar.x + s as f32 * seg,
                    bar.y,
                    seg + if s < 3 { 1. } else { 0. },
                    bar.h,
                );
                out.draw.push(Draw::HGradient(
                    sr,
                    if s == 0 || s == 3 { 4. } else { 0. },
                    c(stops[s], 1.),
                    c(stops[s + 1], 1.),
                ));
            }
            let mx = bar.x + bar.w * (f.uv / 11.).clamp(0., 1.) as f32;
            out.shape(
                Rect::new(mx - 10., bar.y - 6., 20., 20.),
                10.,
                c(0x000000, 0.25),
            );
            out.shape(Rect::new(mx - 7., bar.y - 3., 14., 14.), 7., WHITE);
        }
        let lines: Vec<&str> = sub.lines().collect();
        for (j, l) in lines.iter().enumerate() {
            let y = r.y + r.h - 22. - (lines.len() - j) as f32 * 27.;
            out.text(
                *l,
                Rect::new(r.x + 24., y, r.w - 48., 27.),
                ts(assets, 20., 500),
                c(0xffffff, 0.8),
                false,
            );
        }
    }
}
fn crypto_detail(out: &mut Scene, state: &State, assets: &Assets, coin: usize) {
    let prefs = &state.preferences.widgets;
    let coins = prefs.ordered_coins();
    let symbol = coins.get(coin).unwrap_or(&coins[0]).clone();
    let panel = Rect::new(48., 48., 1824., 984.);
    out.shadow(panel, 40., 80., 30., 0.5);
    out.glass(panel, 40.);
    close(out, state, assets, 1744., 96.);
    let period = period_index(prefs.period);
    tabs(
        out,
        state,
        assets,
        &["1H", "24H", "7D", "1Y"],
        period,
        1392.,
        196.,
    );
    coin_disc(out, assets, &symbol, 112., 104., 56.);
    let name = w::coin(&symbol).0;
    let name = if name.is_empty() {
        symbol.as_str()
    } else {
        name
    };
    let ns = ts(assets, 32., 600);
    out.text(name, Rect::new(184., 110., 400., 44.), ns, WHITE, false);
    out.text(
        format!(
            "{symbol} / {} · {}",
            pair_quote(prefs),
            prefs.exchange.short()
        ),
        Rect::new(184. + width(assets, name, ns) + 16., 118., 500., 30.),
        ts(assets, 22., 500),
        c(0xffffff, 0.65),
        false,
    );
    let chart = Rect::new(152., 320., 1080., 350.);
    if let Some(q) = state.widget_data.quote(&symbol) {
        let big = td(assets, 96.);
        let p = price(state, q.price);
        out.text(&p, Rect::new(112., 168., 1100., 110.), big, WHITE, false);
        let first = q.series.first().copied().unwrap_or(q.price);
        out.text(
            format!(
                "{} {} · {:.2}%",
                if q.change_pct >= 0. { "▲" } else { "▼" },
                price(state, (q.price - first).abs()),
                q.change_pct.abs()
            ),
            Rect::new(112. + width(assets, &p, big) + 22., 214., 520., 40.),
            ts(assets, 28., 500),
            trend(q.change_pct),
            false,
        );
        // Grid lines and labels, then the line.
        for k in 0..4 {
            let v = q.high - (q.high - q.low) * k as f64 / 3.;
            let y = chart.y + chart.h * k as f32 / 3.;
            out.shape(Rect::new(chart.x, y, chart.w, 1.), 0., c(0xffffff, 0.08));
            out.text(
                price(state, v),
                Rect::new(chart.x + chart.w + 20., y - 13., 160., 26.),
                ts(assets, 18., 500),
                c(0xffffff, 0.6),
                false,
            );
        }
        let marks = match prefs.period {
            w::Period::Hour => ["−60 min", "−45 min", "−30 min", "−15 min", "Now"],
            w::Period::Day => ["−24 h", "−18 h", "−12 h", "−6 h", "Now"],
            w::Period::Week => ["−7 d", "−5 d", "−3 d", "−1 d", "Now"],
            w::Period::Year => ["−12 mo", "−9 mo", "−6 mo", "−3 mo", "Now"],
        };
        for (k, m) in marks.iter().enumerate() {
            let x = chart.x + chart.w * k as f32 / 4.;
            out.text(
                *m,
                Rect::new(x - 60., chart.y + chart.h + 22., 120., 26.),
                ts(assets, 18., 500),
                c(0xffffff, 0.6),
                true,
            );
        }
        sparkline(
            out,
            &q.series,
            chart,
            if q.change_pct >= 0. { GREEN } else { RED },
            4.,
            true,
        );
        let label = prefs.period.label();
        let stats = [
            (format!("{label} HIGH"), price(state, q.high)),
            (format!("{label} LOW"), price(state, q.low)),
            (format!("{label} OPEN"), price(state, first)),
            ("PRICES FROM".to_owned(), prefs.exchange.short().to_owned()),
        ];
        for (k, (l, v)) in stats.iter().enumerate() {
            let r = Rect::new(112. + k as f32 * 274., 818., 250., 150.);
            out.shape(r, RADIUS, c(0xffffff, 0.07));
            out.border(r, RADIUS, 1., c(0xffffff, 0.08));
            out.text(
                l,
                Rect::new(r.x + 24., r.y + 22., r.w - 48., 25.),
                ts(assets, 18., 500).tracking(0.03),
                c(0xffffff, 0.65),
                false,
            );
            out.text(
                v,
                Rect::new(r.x + 24., r.y + 56., r.w - 48., 44.),
                ts(assets, 32., 600),
                WHITE,
                false,
            );
        }
    } else {
        out.text(
            crypto_status(state),
            Rect::new(112., 190., 1000., 60.),
            ts(assets, 40., 600),
            c(0xffffff, 0.8),
            false,
        );
    }
    for (k, s) in coins.iter().take(4).enumerate() {
        let r = Rect::new(1392., 300. + k as f32 * 112., 416., 96.);
        let target = Target::WidgetCoin(k);
        out.shape(r, 48., c(0xffffff, 0.07));
        let t = choice(out, state, r, 48., k == coin, state.focus_level(&target));
        let ink = blend(WHITE, accent_ink(state), t);
        coin_disc(out, assets, s, r.x + 18., r.y + 20., 56.);
        out.text(
            s,
            Rect::new(r.x + 90., r.y + 16., 140., 32.),
            ts(assets, 24., 600),
            ink,
            false,
        );
        out.text(
            w::coin(s).0,
            Rect::new(r.x + 90., r.y + 50., 160., 25.),
            ts(assets, 18., 500),
            [ink[0], ink[1], ink[2], 0.7],
            false,
        );
        if let Some(q) = state.widget_data.quote(s) {
            out.text(
                price(state, q.price),
                Rect::new(r.x + r.w - 28. - 180., r.y + 16., 180., 32.),
                ts(assets, 24., 600).right(),
                ink,
                false,
            );
            let up = q.change_pct >= 0.;
            let tc = blend(
                trend(q.change_pct),
                c(if up { 0x1d5a2f } else { 0x7a2a1a }, 1.),
                t,
            );
            out.text(
                w::format_change(q.change_pct),
                Rect::new(r.x + r.w - 28. - 180., r.y + 50., 180., 25.),
                ts(assets, 18., 500).right(),
                tc,
                false,
            );
        }
        out.control(target, r, false);
    }
    out.text(
        "Up and down switch the coin.\nPick coins in Settings › Widgets.",
        Rect::new(1392., 760., 416., 64.),
        ts(assets, 20., 500).leading(1.4),
        c(0xffffff, 0.65),
        false,
    );
}
fn period_index(p: w::Period) -> usize {
    w::Period::ALL.iter().position(|x| *x == p).unwrap_or(1)
}
