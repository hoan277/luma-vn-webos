//! What the remote and the pointer do with Home widgets: focus routes, OK,
//! Back, edit mode, the full-screen pages and Settings › Widgets.
use crate::{
    model::Input,
    smart_home::Entity,
    state::{
        Control, Direction, Effect, Page, SettingsLevel, State, Target, TextField, WEATHER_SECTION,
    },
    widgets::{
        Block, COINS, Detail, Edit, Exchange, Grab, Kind, NEWS_REFRESH_CHOICES, Period, QUOTES,
        REFRESH_CHOICES, SettingsPage, Size, TEXT_MAX, ZONE_COLUMNS,
    },
};
use std::time::Instant;

/// One row of a Settings › Widgets page.
pub struct Row {
    pub label: String,
    pub value: Option<String>,
    pub chevron: bool,
    pub checked: bool,
    /// Shown but cannot be chosen now (does not fit, not available).
    pub dim: bool,
}
fn row(label: impl Into<String>, value: Option<String>, chevron: bool, checked: bool) -> Row {
    Row {
        label: label.into(),
        value,
        chevron,
        checked,
        dim: false,
    }
}
/// The Root page shows a WIDGET SETTINGS heading before this row.
pub const ROOT_SETTINGS_FROM: usize = 3;

pub fn input_live(input: &Input) -> bool {
    input.signal.unwrap_or(input.connected.unwrap_or(false))
}
/// Inputs the HDMI widget shows: the chosen one first, then connected ones.
pub fn hdmi_inputs(state: &State) -> Vec<&Input> {
    let prefs = &state.preferences.widgets;
    let mut list: Vec<&Input> = state.inventory.inputs.iter().collect();
    list.sort_by_key(|i| {
        (
            i.id != prefs.hdmi_input,
            !i.connected.unwrap_or(false),
            !input_live(i),
        )
    });
    if prefs.hdmi_hide_no_signal {
        let live: Vec<&Input> = list.iter().copied().filter(|i| input_live(i)).collect();
        if !live.is_empty() {
            return live;
        }
    }
    list
}
pub fn input_name(state: &State, input: &Input) -> String {
    state
        .preferences
        .input_names
        .get(&input.id)
        .cloned()
        .filter(|n| !n.trim().is_empty())
        .unwrap_or_else(|| input.title.clone())
}
pub fn smart_camera(state: &State) -> Option<&Entity> {
    let want = &state.preferences.widgets.smart_camera;
    let cams = state.ha_tab(1);
    cams.iter()
        .copied()
        .find(|e| !want.is_empty() && e.id == *want)
        .or_else(|| cams.first().copied())
}
pub fn smart_devices(state: &State) -> Vec<&Entity> {
    let want = &state.preferences.widgets.smart_devices;
    if !want.is_empty() {
        return want
            .iter()
            .filter_map(|id| state.ha_entities.iter().find(|e| &e.id == id))
            .collect();
    }
    let all = state.ha_tab(0);
    let mut list: Vec<&Entity> = all.iter().copied().filter(|e| e.actionable()).collect();
    list.extend(all.iter().copied().filter(|e| !e.actionable()));
    list.truncate(4);
    list
}
fn is_temperature(e: &Entity) -> bool {
    e.domain == "sensor" && (e.device_class == "temperature" || e.unit.contains('°'))
}
/// What the Smart Home text widget can show: sensors and states, temperature first.
pub fn text_candidates(state: &State) -> Vec<&Entity> {
    let mut list: Vec<&Entity> = state
        .ha_entities
        .iter()
        .filter(|e| {
            !e.hidden
                && matches!(
                    e.domain.as_str(),
                    "sensor" | "binary_sensor" | "climate" | "lock" | "alarm_control_panel"
                )
        })
        .collect();
    list.sort_by_key(|e| !is_temperature(e));
    list
}
/// The chosen entity; without a choice, only a room temperature (never an
/// appliance such as a kettle), otherwise nothing and the line shows lights.
pub fn smart_sensor(state: &State) -> Option<&Entity> {
    let want = &state.preferences.widgets.smart_sensor;
    if !want.is_empty() {
        return state.ha_entities.iter().find(|e| e.id == *want);
    }
    const ROOM: [&str; 14] = [
        "room",
        "living",
        "bedroom",
        "indoor",
        "home",
        "house",
        "hall",
        "комнат",
        "гостин",
        "спальн",
        "дом",
        "квартир",
        "зал",
        "детск",
    ];
    const APPLIANCE: [&str; 12] = [
        "kettle",
        "чайник",
        "boiler",
        "бойлер",
        "water",
        "вод",
        "cpu",
        "battery",
        "fridge",
        "холодил",
        "oven",
        "плит",
    ];
    state.ha_entities.iter().find(|e| {
        let text = format!("{} {} {}", e.name, e.area, e.id).to_lowercase();
        !e.hidden
            && is_temperature(e)
            && e.state.parse::<f64>().is_ok()
            && ROOM.iter().any(|w| text.contains(w))
            && !APPLIANCE.iter().any(|w| text.contains(w))
    })
}

/// Nearest control in a direction, the same score as the generic route but
/// without the header rule (full-screen pages put Close at the top).
fn nearest(controls: &[Control], from: &Target, direction: Direction) -> Option<Target> {
    nearest_where(controls, from, direction, |_| true)
}
/// `nearest` among the controls `keep` accepts.
fn nearest_where(
    controls: &[Control],
    from: &Target,
    direction: Direction,
    keep: impl Fn(&Target) -> bool,
) -> Option<Target> {
    let current = controls.iter().find(|c| &c.target == from)?;
    let (x, y) = current.rect.center();
    controls
        .iter()
        .filter(|c| &c.target != from && keep(&c.target))
        .filter_map(|c| {
            let (cx, cy) = c.rect.center();
            let (primary, cross, overlap) = match direction {
                Direction::Up => (y - cy, (x - cx).abs(), (current.rect.w + c.rect.w) / 2.),
                Direction::Down => (cy - y, (x - cx).abs(), (current.rect.w + c.rect.w) / 2.),
                Direction::Left => (x - cx, (y - cy).abs(), (current.rect.h + c.rect.h) / 2.),
                Direction::Right => (cx - x, (y - cy).abs(), (current.rect.h + c.rect.h) / 2.),
            };
            (primary > 1.).then_some((
                c.target.clone(),
                primary + cross * 2. + if cross >= overlap { 10000. } else { 0. },
            ))
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(t, _)| t)
}
fn is_widget(t: &Target) -> bool {
    matches!(
        t,
        Target::Widget(_) | Target::WidgetText(_) | Target::WidgetTile(..)
    )
}
/// Four cards per Home news slide.
pub(super) const NEWS_SLIDE_SIZE: usize = 4;
/// Two columns of eight rows on the full-screen all-news page.
pub(super) const NEWS_PAGE_SIZE: usize = 16;
/// The full aggregated list stays bounded so paging and focus indices agree.
pub(super) const NEWS_MAX_ITEMS: usize = 48;

/// All-news panel content geometry: CSS-grid style auto-fill columns over
/// every fetched RSS item. The content is taller than the panel viewport, so
/// it scrolls with the mouse wheel; the column count follows the panel width
/// (never a hardcoded count) and reflows if the width changes.
pub struct NewsAllLayout {
    pub count: usize,
    pub cols: usize,
    pub col_w: f32,
    pub left: f32,
    pub top: f32,
    pub row_heights: Vec<f32>,
    pub row_gap: f32,
    /// Content height at `cols` columns, including each row's measured height.
    pub content_h: f32,
    /// The panel's visible content height (the scrollable viewport).
    pub viewport_h: f32,
}
impl NewsAllLayout {
    pub fn new(count: usize) -> Self {
        Self::with_row_heights(count, vec![108.; count.max(1)])
    }
    pub fn with_row_heights(count: usize, row_heights: Vec<f32>) -> Self {
        const CONTENT_LEFT: f32 = 112.;
        const CONTENT_RIGHT: f32 = 1768.;
        const CONTENT_TOP: f32 = 200.;
        const CONTENT_BOTTOM: f32 = 960.;
        const MIN_COL: f32 = 460.;
        const GAP: f32 = 20.;
        const ROW_GAP: f32 = 12.;
        let usable = CONTENT_RIGHT - CONTENT_LEFT;
        let cols = ((usable + GAP) / (MIN_COL + GAP)).floor() as usize;
        let cols = cols.clamp(1, 4).max(1);
        let col_w = ((usable - (cols - 1) as f32 * GAP) / cols as f32).floor();
        let rows = count.div_ceil(cols).max(1);
        let row_heights: Vec<f32> = (0..rows)
            .map(|row| row_heights.get(row).copied().unwrap_or(108.).max(108.))
            .collect();
        let content_h =
            row_heights.iter().sum::<f32>() + (rows - 1) as f32 * ROW_GAP;
        Self {
            count,
            cols,
            col_w,
            left: CONTENT_LEFT,
            top: CONTENT_TOP,
            row_heights,
            row_gap: ROW_GAP,
            content_h,
            viewport_h: CONTENT_BOTTOM - CONTENT_TOP,
        }
    }
    /// Column and row of item `index` in the auto-fill layout.
    pub fn cell(&self, index: usize) -> (f32, f32, f32, f32) {
        let col = index % self.cols;
        let row = index / self.cols;
        let x = self.left + col as f32 * (self.col_w + self.row_gap);
        let y = self.top
            + self.row_heights.iter().take(row).sum::<f32>()
            + row as f32 * self.row_gap;
        (x, y, self.col_w, self.row_heights[row])
    }
    /// Maximum wheel scroll for this layout.
    pub fn scroll_max(&self) -> f32 {
        (self.content_h - self.viewport_h).max(0.)
    }
}
fn is_news_home(t: &Target) -> bool {
    matches!(
        t,
        Target::NewsItem(_)
            | Target::NewsSlidePrev
            | Target::NewsSlideNext
            | Target::NewsRefresh
            | Target::NewsRefreshInterval
            | Target::NewsExpand
    )
}
fn rect_of(controls: &[Control], t: &Target) -> Option<crate::state::Rect> {
    controls.iter().find(|c| &c.target == t).map(|c| c.rect)
}

impl State {
    fn widget_save(&mut self) -> Vec<Effect> {
        self.preferences.widgets.normalize();
        self.dirty = true;
        vec![Effect::Save]
    }
    /// Enabled News-group items, interleaved feed by feed and deduplicated by
    /// link, so one large feed cannot push the others off the module.
    pub fn news_items(
        &self,
    ) -> Vec<(&crate::widgets_vn::rss::Feed, &crate::widgets_vn::rss::Item)> {
        let feeds: Vec<_> = self
            .preferences
            .widgets
            .rss_feeds
            .iter()
            .filter(|feed| feed.enabled && feed.group == crate::widgets_vn::rss::FeedGroup::News)
            .collect();
        let mut seen = std::collections::HashSet::new();
        let mut items = Vec::new();
        let mut position = 0;
        loop {
            let mut found = false;
            for feed in &feeds {
                let Some(item) = self
                    .vn_data
                    .feeds
                    .get(&feed.id)
                    .and_then(|snapshot| snapshot.cached.as_ref())
                    .and_then(|cached| cached.value.get(position))
                else {
                    continue;
                };
                found = true;
                if items.len() == NEWS_MAX_ITEMS {
                    return items;
                }
                if seen.insert(item.link.as_str()) {
                    items.push((*feed, item));
                }
            }
            if !found {
                break;
            }
            position += 1;
        }
        items
    }
    pub fn news_slide_count(&self) -> usize {
        self.news_items().len().div_ceil(NEWS_SLIDE_SIZE)
    }
    /// Text-to-speech reads the original headlines and sources, not a generated
    /// summary.
    pub fn news_digest_text(&self) -> String {
        let items = self.news_items();
        let mut spoken = String::new();
        for (feed, item) in items.into_iter().take(6) {
            if !spoken.is_empty() {
                spoken.push(' ');
            }
            spoken.push_str(&feed.title);
            spoken.push_str(": ");
            spoken.push_str(&item.title);
            spoken.push('.');
        }
        spoken
    }
    /// Count of items per feed, for the digest's "headlines by source" chart.
    pub fn news_source_counts(&self) -> Vec<(String, String, usize)> {
        let items = self.news_items();
        let mut per_source: Vec<(String, String, usize)> = Vec::new();
        for (feed, _) in items.iter() {
            let n = items
                .iter()
                .filter(|(f, _)| f.id == feed.id)
                .count();
            if let Some(slot) = per_source
                .iter_mut()
                .find(|(id, _, _)| *id == feed.id)
            {
                slot.2 = n;
            } else {
                per_source.push((feed.id.clone(), feed.title.clone(), n));
            }
        }
        per_source
    }
    pub(crate) fn news_tick(&mut self) {
        // Keep the common Home frame free of an aggregation allocation: only
        // news focus, a flipped slide, or the all-news panel needs clamping.
        let home = self.page == Page::Home && self.widget_detail.is_none();
        let detail = matches!(
            self.widget_detail,
            Some(Detail::NewsAll) | Some(Detail::NewsArticle { .. })
        );
        let focus_news = matches!(self.focus, Target::NewsItem(_) | Target::NewsArticle(_));
        if (!home && !detail) || (!focus_news && self.news_slide == 0 && self.news_all_page == 0) {
            return;
        }
        let count = self.news_items().len();
        let slides = count.div_ceil(NEWS_SLIDE_SIZE).max(1);
        if self.news_slide >= slides {
            self.news_slide = slides - 1;
            self.dirty = true;
        }
        if let Target::NewsItem(index) = self.focus {
            if index >= count {
                let next = if count > 0 {
                    Target::NewsItem(count - 1)
                } else {
                    Target::NewsExpand
                };
                self.change_focus(next);
            } else {
                // Keep the slide showing the focused card after a refresh
                // reorders or shortens the aggregated list.
                let slide = index / NEWS_SLIDE_SIZE;
                if self.news_slide != slide {
                    self.news_slide = slide;
                    self.dirty = true;
                }
            }
        }
        let pages = count.div_ceil(NEWS_PAGE_SIZE).max(1);
        if self.news_all_page >= pages {
            self.news_all_page = pages - 1;
            self.dirty = true;
        }
    }
    fn open_news_all(&mut self) -> Vec<Effect> {
        let count = self.news_items().len();
        self.widget_return = Some(self.focus.clone());
        self.news_all_page = 0;
        self.news_all_scroll = 0.;
        self.news_article_from_home = false;
        self.widget_detail = Some(Detail::NewsAll);
        self.widget_detail_started = Some(Instant::now());
        // The all-news panel is read-only; its header opens the source chart
        // and read-aloud controls.
        self.change_focus(if count > 0 {
            Target::NewsDigest
        } else {
            Target::WidgetClose
        });
        self.dirty = true;
        vec![]
    }
    fn open_news_article(&mut self, index: usize) -> Vec<Effect> {
        if index >= self.news_items().len() {
            return vec![];
        }
        let from_home = self.widget_detail.is_none();
        if from_home {
            self.widget_return = Some(self.focus.clone());
            self.widget_detail_started = Some(Instant::now());
        }
        self.news_article_from_home = from_home;
        self.news_all_page = index / NEWS_PAGE_SIZE;
        self.widget_detail = Some(Detail::NewsArticle { index });
        self.change_focus(Target::WidgetClose);
        self.dirty = true;
        vec![]
    }
    /// Open the existing RSS overview, source chart, and TTS controls.
    fn open_news_digest(&mut self) -> Vec<Effect> {
        // Preserve the existing `widget_return` (the Home focus saved when the
        // all-news panel opened): Back from the overview returns to all-news,
        // and Back again leaves to that saved Home target.
        self.widget_detail = Some(Detail::NewsDigest);
        self.widget_detail_started = Some(Instant::now());
        self.change_focus(Target::WidgetClose);
        self.dirty = true;
        vec![]
    }
    /// Read the original RSS headlines and sources aloud with the TV's TTS.
    fn digest_play(&mut self) -> Vec<Effect> {
        let text = self.news_digest_text();
        if text.is_empty() {
            return vec![];
        }
        vec![Effect::TtsSpeak(text)]
    }
    /// Stop a running read-aloud immediately.
    fn digest_stop(&mut self) -> Vec<Effect> {
        vec![Effect::TtsStop]
    }
    /// Open the link of the news article currently shown in the reading popup in
    /// the TV's own browser. The native renderer cannot host a cross-origin
    /// iframe (and most sites block `X-Frame-Options`/`CSP` framing anyway),
    /// so the external browser is the fallback surface. Returns the OpenUrl
    /// effect; closes the panel so the browser takes the foreground.
    fn open_news_in_browser(&mut self) -> Vec<Effect> {
        let Some(crate::widgets::Detail::NewsArticle { index }) = self.widget_detail else {
            return vec![];
        };
        let items = self.news_items();
        let Some((_, item)) = items.get(index) else {
            return vec![];
        };
        let link = item.link.trim();
        if !link.starts_with("https://") && !link.starts_with("http://") {
            return vec![];
        }
        // Keep the panel state consistent: close the reading popup (focus returns
        // to Home or the all-news list), then hand the link to the TV browser.
        let link = link.to_owned();
        self.close_widget_detail();
        vec![Effect::OpenUrl(link)]
    }
    fn cycle_news_refresh(&mut self) -> Vec<Effect> {
        let current = self.preferences.widgets.news_refresh_minutes;
        let next = NEWS_REFRESH_CHOICES
            .iter()
            .position(|value| *value == current)
            .map_or(NEWS_REFRESH_CHOICES[0], |index| {
                NEWS_REFRESH_CHOICES[(index + 1) % NEWS_REFRESH_CHOICES.len()]
            });
        self.preferences.widgets.news_refresh_minutes = next;
        self.widget_save()
    }
    fn shift_news_slide(&mut self, delta: isize) {
        let slides = self.news_slide_count();
        if slides == 0 {
            return;
        }
        let next = (self.news_slide as isize + delta).clamp(0, slides as isize - 1) as usize;
        if next != self.news_slide {
            self.news_slide = next;
            self.dirty = true;
        }
    }
    fn focus_news_below(&mut self, controls: &[Control]) {
        let target = self
            .apps()
            .first()
            .map(|app| Target::App(app.id.clone()))
            .unwrap_or(Target::Browse);
        self.focus(target, controls);
    }
    fn news_direction(&mut self, direction: Direction, controls: &[Control]) -> Vec<Effect> {
        let count = self.news_items().len();
        if count == 0 {
            // No cards to step through: the refresh row still has to lead back
            // to the page and down to Favorites.
            match direction {
                Direction::Up => self.focus(Target::Nav(self.page_index()), controls),
                Direction::Down => self.focus_news_below(controls),
                Direction::Left | Direction::Right => {
                    if let Some(next) =
                        nearest_where(controls, &self.focus, direction, is_news_home)
                    {
                        self.focus(next, controls);
                    }
                }
            }
            return vec![];
        }
        let slides = count.div_ceil(NEWS_SLIDE_SIZE);
        self.news_slide = self.news_slide.min(slides - 1);
        let start = self.news_slide * NEWS_SLIDE_SIZE;
        let end = (start + NEWS_SLIDE_SIZE).min(count);
        let order = [
            Target::NewsSlidePrev,
            Target::NewsSlideNext,
            Target::NewsRefreshInterval,
            Target::NewsRefresh,
            Target::NewsExpand,
        ];
        match self.focus.clone() {
            Target::NewsItem(index) => {
                let local = index.saturating_sub(start);
                match direction {
                    Direction::Left if index > start => {
                        self.focus(Target::NewsItem(index - 1), controls)
                    }
                    Direction::Left if self.news_slide > 0 => {
                        self.news_slide -= 1;
                        let last = self.news_slide * NEWS_SLIDE_SIZE + NEWS_SLIDE_SIZE;
                        self.focus(Target::NewsItem(last.min(count) - 1), controls);
                    }
                    Direction::Right if index + 1 < end => {
                        self.focus(Target::NewsItem(index + 1), controls)
                    }
                    Direction::Right if self.news_slide + 1 < slides => {
                        self.news_slide += 1;
                        self.focus(
                            Target::NewsItem(self.news_slide * NEWS_SLIDE_SIZE),
                            controls,
                        );
                    }
                    Direction::Up if local == 0 => {
                        self.focus(Target::Nav(self.page_index()), controls)
                    }
                    Direction::Up => self.focus(Target::NewsItem(index - 1), controls),
                    Direction::Down if index + 1 < end => {
                        self.focus(Target::NewsItem(index + 1), controls)
                    }
                    Direction::Down => self.focus(Target::NewsExpand, controls),
                    _ => {}
                }
            }
            Target::NewsSlidePrev => match direction {
                Direction::Up => self.focus(Target::NewsItem(start), controls),
                Direction::Right => self.focus(Target::NewsSlideNext, controls),
                Direction::Down => self.focus_news_below(controls),
                Direction::Left => {}
            },
            Target::NewsSlideNext => match direction {
                Direction::Up => self.focus(Target::NewsItem(end - 1), controls),
                Direction::Left => self.focus(Target::NewsSlidePrev, controls),
                Direction::Down => self.focus_news_below(controls),
                Direction::Right => {}
            },
            Target::NewsRefreshInterval | Target::NewsRefresh | Target::NewsExpand => {
                match direction {
                    Direction::Left => {
                        if let Some(index) = order.iter().position(|target| target == &self.focus)
                            && index > 0
                        {
                            self.focus(order[index - 1].clone(), controls);
                        }
                    }
                    Direction::Right => {
                        if let Some(index) = order.iter().position(|target| target == &self.focus)
                            && index + 1 < order.len()
                        {
                            self.focus(order[index + 1].clone(), controls);
                        }
                    }
                    Direction::Up => self.focus(Target::NewsItem(end - 1), controls),
                    Direction::Down => self.focus_news_below(controls),
                }
            }
            _ => {}
        }
        vec![]
    }

    pub fn add_rss_feed_url(&mut self, raw_url: &str) -> Vec<Effect> {
        let url = raw_url.trim();
        let title = url::Url::parse(url)
            .ok()
            .and_then(|parsed| parsed.host_str().map(str::to_owned))
            .unwrap_or_default();
        self.save_rss_feed(None, &title, url)
    }

    pub fn save_rss_feed(
        &mut self,
        feed_id: Option<&str>,
        raw_title: &str,
        raw_url: &str,
    ) -> Vec<Effect> {
        let title = raw_title.trim();
        let url = raw_url.trim();
        let parsed = match url::Url::parse(url) {
            Ok(parsed)
                if parsed.scheme() == "https"
                    && parsed.host_str().is_some()
                    && parsed.username().is_empty()
                    && parsed.password().is_none()
                    && url.len() <= 2048
                    && !title.is_empty()
                    && title.chars().count() <= 80
                    && !title.chars().any(char::is_control) =>
            {
                parsed
            }
            _ => {
                self.notify("Enter a feed title and a valid HTTPS URL");
                return vec![];
            }
        };
        let feeds = &mut self.preferences.widgets.rss_feeds;
        if feeds
            .iter()
            .any(|feed| Some(feed.id.as_str()) != feed_id && feed.url.eq_ignore_ascii_case(url))
        {
            self.notify("This RSS feed is already configured");
            return vec![];
        }
        if let Some(feed_id) = feed_id {
            let Some(feed) = feeds.iter_mut().find(|feed| feed.id == feed_id) else {
                self.notify("RSS feed no longer exists");
                return vec![];
            };
            feed.title = title.to_owned();
            feed.url = parsed.to_string();
            self.vn_data.feeds.remove(feed_id);
            self.vn_refresh_requested = true;
            self.notify("RSS feed updated");
            return self.widget_save();
        }
        if feeds.len() >= 8 {
            self.notify("The maximum of eight RSS feeds is already configured");
            return vec![];
        }
        let id = loop {
            let candidate = format!("custom-rss-{}", &crate::phone_link::random_hex()[..16]);
            if !feeds.iter().any(|feed| feed.id == candidate) {
                break candidate;
            }
        };
        feeds.push(crate::widgets_vn::rss::Feed {
            id,
            title: title.to_owned(),
            url: parsed.to_string(),
            enabled: true,
            group: crate::widgets_vn::rss::FeedGroup::News,
        });
        self.notify("RSS feed added");
        self.widget_save()
    }
    pub fn weather_widget_shown(&self) -> bool {
        self.preferences.show_weather && self.preferences.widgets.uses(Kind::Weather)
    }
    /// Put a weather widget back: the largest block that fits, else the text line.
    pub fn restore_weather_widget(&mut self) {
        if self.preferences.widgets.uses(Kind::Weather) {
            return;
        }
        let size = [Size::M, Size::S]
            .into_iter()
            .find(|s| self.widget_add_allowed(Kind::Weather, *s));
        let prefs = &mut self.preferences.widgets;
        match size {
            Some(size) => prefs.blocks.insert(
                0,
                Block {
                    kind: Kind::Weather,
                    size,
                },
            ),
            None if prefs.text.len() < TEXT_MAX => prefs.text.insert(0, Kind::Weather),
            None => prefs.text[0] = Kind::Weather,
        }
        prefs.normalize();
    }
    pub fn widget_page(&self) -> Option<SettingsPage> {
        match self.settings_level {
            SettingsLevel::Widgets(p) if self.page == Page::Settings => Some(p),
            _ => None,
        }
    }
    fn rss_qr_return_row(&self) -> usize {
        let feeds = &self.preferences.widgets.rss_feeds;
        let count = feeds.len();
        let custom: Vec<_> = feeds
            .iter()
            .filter(|feed| feed.id.starts_with("custom-rss-"))
            .collect();
        if let Some(id) = self.rss_qr_feed.as_deref()
            && let Some(index) = custom.iter().position(|feed| feed.id == id)
        {
            return count * 2 + index;
        }
        count * 2 + custom.len() * 2 + 1
    }

    // ------------------------------------------------------------ remote

    /// Arrow keys for widgets, their pages and Settings › Widgets. None hands
    /// the key to the generic route.
    pub fn widget_direction(
        &mut self,
        direction: Direction,
        controls: &[Control],
    ) -> Option<Vec<Effect>> {
        if self.widget_detail.is_some() {
            if let Some(next) = nearest(controls, &self.focus, direction) {
                self.focus(next, controls);
            } else if matches!(direction, Direction::Up)
                && controls.iter().any(|c| c.target == Target::WidgetClose)
            {
                self.focus(Target::WidgetClose, controls);
            }
            return Some(vec![]);
        }
        if let Some(page) = self.widget_page()
            && self.subpage.is_none()
        {
            return Some(self.widget_settings_direction(page, direction, controls));
        }
        if self.page != Page::Home || self.overlay.is_some() {
            return None;
        }
        if self.widget_edit.is_some() {
            return Some(self.widget_edit_direction(direction, controls));
        }
        if is_news_home(&self.focus) {
            return Some(self.news_direction(direction, controls));
        }
        // Up from a Favorites card reaches the widget above it.
        if let Target::App(_) = &self.focus
            && matches!(direction, Direction::Up)
            && let Some(app) = rect_of(controls, &self.focus)
        {
            let cx = app.center().0;
            let above = controls
                .iter()
                .filter(|c| {
                    matches!(c.target, Target::Widget(_) | Target::WidgetTile(..))
                        || is_news_home(&c.target)
                })
                .filter(|c| c.rect.y < app.y && c.rect.x <= cx && cx <= c.rect.x + c.rect.w)
                .max_by(|a, b| a.rect.y.total_cmp(&b.rect.y))
                .map(|c| c.target.clone());
            if let Some(t) = above {
                self.focus(t, controls);
                return Some(vec![]);
            }
            return None;
        }
        if !is_widget(&self.focus) {
            return None;
        }
        match direction {
            Direction::Up => {
                let up = nearest_where(controls, &self.focus, Direction::Up, is_widget);
                let next = up.unwrap_or(Target::Nav(self.page_index()));
                self.focus(next, controls);
                Some(vec![])
            }
            _ => None,
        }
    }

    fn widget_edit_direction(&mut self, direction: Direction, controls: &[Control]) -> Vec<Effect> {
        let horizontal = matches!(direction, Direction::Left | Direction::Right);
        let step = |at: usize, len: usize| -> Option<usize> {
            match direction {
                Direction::Left => at.checked_sub(1),
                _ => (at + 1 < len).then_some(at + 1),
            }
        };
        match self.focus.clone() {
            Target::Widget(i) if horizontal => {
                let len = self.preferences.widgets.blocks.len();
                if let Some(j) = step(i, len) {
                    self.preferences.widgets.blocks.swap(i, j);
                    self.change_focus(Target::Widget(j));
                    return self.widget_save();
                }
                return vec![];
            }
            Target::WidgetText(i) if horizontal => {
                let len = self.preferences.widgets.text.len();
                if let Some(j) = step(i, len) {
                    self.preferences.widgets.text.swap(i, j);
                    self.change_focus(Target::WidgetText(j));
                    return self.widget_save();
                }
                return vec![];
            }
            Target::Widget(i) if matches!(direction, Direction::Up) => {
                self.focus(Target::WidgetRemove(i), controls);
                return vec![];
            }
            Target::Widget(_) if matches!(direction, Direction::Down) => {
                self.focus(Target::WidgetAdd, controls);
                return vec![];
            }
            Target::WidgetRemove(i) if matches!(direction, Direction::Down) => {
                self.focus(Target::Widget(i), controls);
                return vec![];
            }
            Target::WidgetText(i) if matches!(direction, Direction::Up) => {
                self.focus(Target::WidgetTextRemove(i), controls);
                return vec![];
            }
            Target::WidgetTextRemove(i) if matches!(direction, Direction::Down) => {
                self.focus(Target::WidgetText(i), controls);
                return vec![];
            }
            _ => {}
        }
        // Edit mode keeps focus on the widgets and their buttons.
        if let Some(next) = nearest_where(controls, &self.focus, direction, |t| {
            is_widget(t)
                || matches!(
                    t,
                    Target::WidgetRemove(_) | Target::WidgetTextRemove(_) | Target::WidgetAdd
                )
        }) {
            self.focus(next, controls);
        }
        vec![]
    }

    // ---------------------------------------------------------------- OK

    pub fn widget_activate(&mut self) -> Option<Vec<Effect>> {
        if self.page == Page::Settings
            && self.settings_level == SettingsLevel::Root
            && self.focus == Target::Sidebar(WEATHER_SECTION)
        {
            self.section = WEATHER_SECTION;
            self.settings_push(
                SettingsLevel::Widgets(SettingsPage::Root),
                Target::WidgetRow(0),
            );
            return Some(vec![]);
        }
        let editing = self.widget_edit.is_some();
        Some(match self.focus.clone() {
            Target::TodayCard => self.open_widget(Kind::Vietnam, Size::M),
            Target::Widget(i) => {
                let b = *self.preferences.widgets.blocks.get(i)?;
                if editing {
                    return Some(vec![]);
                }
                self.open_widget(b.kind, b.size)
            }
            Target::WidgetText(i) => {
                let k = *self.preferences.widgets.text.get(i)?;
                if editing {
                    return Some(vec![]);
                }
                self.open_widget(k, Size::Text)
            }
            Target::WidgetTile(i, k) => {
                let b = *self.preferences.widgets.blocks.get(i)?;
                match b.kind {
                    Kind::Hdmi => {
                        let id = hdmi_inputs(self).get(k).map(|i| i.id.clone());
                        match id {
                            Some(id) if !self.launching => vec![Effect::Launch(id)],
                            _ => vec![],
                        }
                    }
                    Kind::Smart => {
                        let id = smart_devices(self).get(k).map(|e| e.id.clone());
                        id.map_or_else(Vec::new, |id| self.smart_toggle(&id))
                    }
                    _ => vec![],
                }
            }
            Target::WidgetRemove(i) => {
                if i < self.preferences.widgets.blocks.len() {
                    self.preferences.widgets.blocks.remove(i);
                }
                let n = self.preferences.widgets.blocks.len();
                self.change_focus(if n == 0 {
                    Target::WidgetAdd
                } else {
                    Target::Widget(i.min(n - 1))
                });
                self.widget_save()
            }
            Target::WidgetTextRemove(i) => {
                if i < self.preferences.widgets.text.len() {
                    self.preferences.widgets.text.remove(i);
                }
                let n = self.preferences.widgets.text.len();
                self.change_focus(if n > 0 {
                    Target::WidgetText(i.min(n - 1))
                } else if self.preferences.widgets.blocks.is_empty() {
                    Target::WidgetAdd
                } else {
                    Target::Widget(0)
                });
                self.widget_save()
            }
            Target::WidgetAdd => {
                self.widget_edit = None;
                self.open_settings();
                self.section = WEATHER_SECTION;
                self.settings_level = SettingsLevel::Widgets(SettingsPage::Add);
                self.change_focus(Target::WidgetRow(0));
                vec![]
            }
            Target::WidgetTab(i) => {
                match self.widget_detail.as_mut()? {
                    Detail::Weather { tab } => *tab = i,
                    Detail::Crypto { .. } => {
                        if let Some(p) = Period::ALL.get(i) {
                            self.preferences.widgets.period = *p;
                            return Some(self.widget_save());
                        }
                    }
                    Detail::News { feed } => *feed = i,
                    Detail::NewsAll | Detail::NewsArticle { .. } | Detail::NewsDigest => {}
                    Detail::Vietnam => {}
                }
                vec![]
            }
            Target::WidgetCoin(k) => {
                if let Some(Detail::Crypto { coin }) = self.widget_detail.as_mut() {
                    *coin = k;
                }
                vec![]
            }
            Target::WidgetClose => {
                self.close_widget_detail();
                vec![]
            }
            Target::NetworkStatus => {
                self.network_status_open = true;
                self.focus = Target::NetworkStatusRefresh;
                self.dirty = true;
                vec![]
            }
            Target::NetworkStatusRefresh => {
                self.network_status_open = false;
                self.vn_refresh_requested = true;
                self.notify("Refreshing all enabled market and news feeds");
                self.focus = Target::Nav(0);
                self.dirty = true;
                vec![]
            }
            Target::NetworkStatusClose => {
                self.network_status_open = false;
                self.focus = Target::Nav(0);
                self.dirty = true;
                vec![]
            }
            Target::WidgetRow(i) => {
                let page = self.widget_page()?;
                self.widget_settings_row(page, i)
            }
            Target::WidgetSize(k) => {
                if let Some(size) = Size::ALL.get(k)
                    && self.widget_add_allowed(self.widget_add.0, *size)
                {
                    self.widget_add.1 = *size;
                }
                vec![]
            }
            Target::NewsItem(index) | Target::NewsArticle(index) => self.open_news_article(index),
            Target::NewsOpenBrowser => self.open_news_in_browser(),
            Target::NewsExpand => self.open_news_all(),
            Target::NewsDigest => self.open_news_digest(),
            Target::NewsDigestPlay => self.digest_play(),
            Target::NewsDigestStop => self.digest_stop(),
            Target::NewsRefresh => {
                self.news_refresh_requested = true;
                let message = self.preferences.language.t("newsRefreshing").to_owned();
                self.notify(message);
                vec![]
            }
            Target::NewsRefreshInterval => self.cycle_news_refresh(),
            Target::NewsSlidePrev => {
                self.shift_news_slide(-1);
                vec![]
            }
            Target::NewsSlideNext => {
                self.shift_news_slide(1);
                vec![]
            }
            _ => return None,
        })
    }

    fn smart_toggle(&mut self, id: &str) -> Vec<Effect> {
        if !self.ha_online {
            return vec![];
        }
        let Some(entity) = self.ha_entities.iter_mut().find(|e| e.id == id) else {
            return vec![];
        };
        if !entity.actionable() {
            return vec![];
        }
        let turn_on = !entity.on();
        let service = if entity.domain == "cover" {
            if turn_on { "open_cover" } else { "close_cover" }
        } else if turn_on {
            "turn_on"
        } else {
            "turn_off"
        };
        entity.state = if turn_on { "on".into() } else { "off".into() };
        self.dirty = true;
        vec![Effect::HomeAssistant(crate::smart_home::Command::Call {
            entity_id: id.to_owned(),
            service: service.into(),
            data: serde_json::json!({ "entity_id": id }),
        })]
    }

    fn open_widget(&mut self, kind: Kind, size: Size) -> Vec<Effect> {
        let back = self.focus.clone();
        match kind {
            Kind::Weather => {
                if self.preferences.weather_location.is_none() {
                    self.open_settings();
                    self.section = WEATHER_SECTION;
                    self.settings_level = SettingsLevel::Section;
                    self.change_focus(Target::WeatherLocation);
                    return vec![];
                }
                self.widget_detail = Some(Detail::Weather { tab: 0 });
                self.change_focus(Target::WidgetTab(0));
            }
            Kind::Crypto => {
                self.widget_detail = Some(Detail::Crypto { coin: 0 });
                self.change_focus(Target::WidgetCoin(0));
            }
            Kind::Vietnam => {
                self.widget_detail = Some(Detail::Vietnam);
                self.change_focus(Target::WidgetClose);
            }
            Kind::News => {
                self.widget_detail = Some(Detail::News { feed: 0 });
                self.change_focus(Target::WidgetTab(0));
            }
            Kind::Hdmi => {
                let id = hdmi_inputs(self).first().map(|i| i.id.clone());
                return match id {
                    Some(id) if !self.launching => vec![Effect::Launch(id)],
                    _ => vec![],
                };
            }
            Kind::Smart => match size {
                Size::Text => {
                    self.open(2);
                    return vec![];
                }
                Size::S => {
                    let id = smart_devices(self).first().map(|e| e.id.clone());
                    return id.map_or_else(Vec::new, |id| self.smart_toggle(&id));
                }
                _ => {
                    let Some(id) = smart_camera(self).map(|e| e.id.clone()) else {
                        return vec![];
                    };
                    self.ha_camera = Some(id);
                    self.widget_return = Some(back);
                    self.change_focus(Target::SmartClose);
                    self.dirty = true;
                    return vec![];
                }
            },
        }
        self.widget_return = Some(back);
        self.widget_detail_started = Some(Instant::now());
        self.dirty = true;
        vec![]
    }
    pub fn close_widget_detail(&mut self) {
        self.widget_detail = None;
        self.widget_detail_started = None;
        self.news_all_page = 0;
        self.news_all_scroll = 0.;
        self.news_article_from_home = false;
        let back = self
            .widget_return
            .take()
            .unwrap_or_else(|| self.first_content());
        self.change_focus(back);
        self.dirty = true;
    }
    /// After the camera opened from a widget closes, focus returns to it.
    pub fn widget_camera_closed(&mut self) -> bool {
        if let Some(back) = self.widget_return.take() {
            self.change_focus(back);
            return true;
        }
        false
    }

    // -------------------------------------------------------------- Back

    pub fn widget_back(&mut self) -> Option<Vec<Effect>> {
        if self.network_status_open {
            self.network_status_open = false;
            self.focus = Target::Nav(0);
            self.dirty = true;
            return Some(vec![]);
        }
        if self.widget_detail.is_some() {
            if let Some(Detail::NewsDigest) = self.widget_detail.clone() {
                // The digest opened from the all-news overview: Back returns to
                // that panel (focus lands back on the Read button), not out.
                self.widget_detail = Some(Detail::NewsAll);
                self.change_focus(Target::NewsDigest);
                self.dirty = true;
                return Some(vec![]);
            }
            if let Some(Detail::NewsArticle { index }) = self.widget_detail
                && !self.news_article_from_home
            {
                self.news_all_page = index / NEWS_PAGE_SIZE;
                self.widget_detail = Some(Detail::NewsAll);
                self.news_article_from_home = false;
                self.change_focus(Target::NewsArticle(index));
                self.dirty = true;
                return Some(vec![]);
            }
            self.close_widget_detail();
            return Some(vec![]);
        }
        if self.widget_edit.take().is_some() {
            self.dirty = true;
            if !is_widget(&self.focus) {
                self.change_focus(if self.preferences.widgets.blocks.is_empty() {
                    self.first_content()
                } else {
                    Target::Widget(0)
                });
            }
            return Some(self.widget_save());
        }
        if self.page != Page::Settings || self.subpage.is_some() {
            return None;
        }
        if self.settings_level == SettingsLevel::Section && self.section == WEATHER_SECTION {
            self.settings_pop(
                SettingsLevel::Widgets(SettingsPage::Root),
                Target::WidgetRow(ROOT_SETTINGS_FROM),
            );
            return Some(vec![]);
        }
        let page = self.widget_page()?;
        use SettingsPage as P;
        let (level, row) = match page {
            P::Root => {
                self.settings_pop(SettingsLevel::Root, Target::Sidebar(WEATHER_SECTION));
                return Some(vec![]);
            }
            P::Text => (P::Root, 1),
            P::Add => (P::Root, 2),
            P::Crypto => (P::Root, 4),
            P::Hdmi => (P::Root, 5),
            P::Smart => (P::Root, 6),
            P::Exchange => (P::Crypto, 0),
            P::Coins => (P::Crypto, 1),
            P::MainCoin => (P::Crypto, 2),
            P::Quote => (P::Crypto, 3),
            P::Period => (P::Crypto, 4),
            P::Refresh => (P::Crypto, 5),
            P::HdmiInput => (P::Hdmi, 0),
            P::SmartCamera => (P::Smart, 0),
            P::SmartDevices => (P::Smart, 1),
            P::SmartSensor => (P::Smart, 2),
            P::VnMarket => (P::Root, 7),
            P::NewsSources => (P::Root, 8),
            P::NewsQr => {
                self.settings_pop(
                    SettingsLevel::Widgets(P::NewsSources),
                    Target::WidgetRow(self.rss_qr_return_row()),
                );
                return Some(vec![Effect::RssCancel]);
            }
        };
        self.settings_pop(SettingsLevel::Widgets(level), Target::WidgetRow(row));
        Some(vec![])
    }

    // -------------------------------------------------------------- hold

    /// Holding OK on a widget starts edit mode; the pointer may then carry it.
    pub fn widget_hold(&mut self) -> bool {
        if self.page != Page::Home || self.overlay.is_some() || !is_widget(&self.focus) {
            return false;
        }
        if let Target::WidgetTile(i, _) = self.focus {
            self.change_focus(Target::Widget(i));
        }
        if self.widget_edit.is_none() {
            self.widget_edit = Some(Edit { grab: None });
        }
        self.notice = None;
        self.dirty = true;
        true
    }
    pub fn widget_enter_edit(&mut self) {
        self.open(0);
        self.widget_edit = Some(Edit { grab: None });
        self.change_focus(if self.preferences.widgets.blocks.is_empty() {
            Target::WidgetAdd
        } else {
            Target::Widget(0)
        });
    }
    /// Pick a block up with the pointer at (x, y) inside `rect`.
    pub fn widget_grab(&mut self, index: usize, rect: crate::state::Rect, x: f32, y: f32) {
        if let Some(edit) = self.widget_edit.as_mut() {
            edit.grab = Some(Grab {
                index,
                offset: (x - rect.x, y - rect.y),
                at: (x, y),
            });
            self.change_focus(Target::Widget(index));
            self.dirty = true;
        }
    }
    pub fn widget_grabbed(&self) -> bool {
        self.widget_edit.is_some_and(|e| e.grab.is_some())
    }
    /// Move the carried block; it swaps places as it passes a neighbour's centre.
    pub fn widget_drag_to(&mut self, x: f32, y: f32, controls: &[Control]) -> bool {
        let Some(mut grab) = self.widget_edit.and_then(|e| e.grab) else {
            return false;
        };
        grab.at = (x, y);
        let centre = x - grab.offset.0
            + controls
                .iter()
                .find(|c| c.target == Target::Widget(grab.index))
                .map_or(0., |c| c.rect.w / 2.);
        let slots: Vec<(usize, f32)> = controls
            .iter()
            .filter_map(|c| match c.target {
                Target::Widget(i) => Some((i, c.rect.center().0)),
                _ => None,
            })
            .collect();
        let mut target = grab.index;
        for (i, cx) in &slots {
            if *i < grab.index && centre < *cx {
                target = target.min(*i);
            }
            if *i > grab.index && centre > *cx {
                target = target.max(*i);
            }
        }
        let mut changed = false;
        if target != grab.index && target < self.preferences.widgets.blocks.len() {
            let b = self.preferences.widgets.blocks.remove(grab.index);
            self.preferences.widgets.blocks.insert(target, b);
            grab.index = target;
            self.focus = Target::Widget(target);
            changed = true;
        }
        if let Some(edit) = self.widget_edit.as_mut() {
            edit.grab = Some(grab);
        }
        self.dirty = true;
        changed
    }
    /// Drop the carried block; returns true when one was carried.
    pub fn widget_drop(&mut self) -> Vec<Effect> {
        let carried = self
            .widget_edit
            .as_mut()
            .and_then(|e| e.grab.take())
            .is_some();
        if carried {
            return self.widget_save();
        }
        vec![]
    }

    // ---------------------------------------------- Settings › Widgets

    pub fn widget_add_allowed(&self, kind: Kind, size: Size) -> bool {
        let prefs = &self.preferences.widgets;
        if !kind.sizes().contains(&size) {
            return false;
        }
        if size == Size::Text {
            return prefs.text.contains(&kind) || prefs.text.len() < TEXT_MAX;
        }
        prefs.columns_used() + size.columns() <= ZONE_COLUMNS
    }
    pub fn widget_settings_rows(&self, page: SettingsPage) -> Vec<Row> {
        use SettingsPage as P;
        let prefs = &self.preferences.widgets;
        let check = |label: &str, on: bool| row(label, None, false, on);
        match page {
            P::Root => {
                let layout = if prefs.blocks.is_empty() {
                    "Text only".to_owned()
                } else {
                    prefs
                        .blocks
                        .iter()
                        .map(|b| b.size.label())
                        .collect::<Vec<_>>()
                        .join(" + ")
                };
                let city = self
                    .preferences
                    .weather_location
                    .as_ref()
                    .map_or("Set location".to_owned(), |l| l.name.clone());
                let hdmi = hdmi_inputs(self)
                    .first()
                    .map_or("No inputs".to_owned(), |i| input_name(self, i));
                let smart = if self.preferences.smart_home.server_url.is_empty() {
                    "Not connected".to_owned()
                } else {
                    format!(
                        "{} · {} devices",
                        smart_camera(self).map_or("No camera".to_owned(), |e| e.name.clone()),
                        smart_devices(self).len()
                    )
                };
                vec![
                    row("Edit layout on Home", Some(layout), true, false),
                    row(
                        "Text line",
                        Some(match prefs.text.len() {
                            0 => "Off".to_owned(),
                            1 => "1 widget".to_owned(),
                            n => format!("{n} widgets"),
                        }),
                        true,
                        false,
                    ),
                    row("Add widget", None, true, false),
                    row("Weather", Some(city), true, false),
                    row(
                        "Crypto",
                        Some(format!(
                            "{} · {}",
                            prefs.exchange.short(),
                            prefs.coins.join(", ")
                        )),
                        true,
                        false,
                    ),
                    row("HDMI input", Some(hdmi), true, false),
                    row("Smart Home", Some(smart), true, false),
                    row(
                        "Vietnam market",
                        Some(prefs.vn_watchlist.join(", ")),
                        true,
                        false,
                    ),
                    row(
                        "RSS news",
                        Some(format!(
                            "{} feeds",
                            prefs.rss_feeds.iter().filter(|feed| feed.enabled).count()
                        )),
                        true,
                        false,
                    ),
                ]
            }
            P::Add => {
                let mut rows: Vec<Row> = Kind::ALL
                    .iter()
                    .map(|k| check(k.title(), self.widget_add.0 == *k))
                    .collect();
                rows.push(row("Add to Home", None, false, false));
                rows
            }
            P::Text => [
                Kind::Weather,
                Kind::Crypto,
                Kind::Vietnam,
                Kind::News,
                Kind::Smart,
            ]
            .iter()
            .map(|k| {
                let mut r = check(k.title(), prefs.text.contains(k));
                r.dim = !prefs.text.contains(k) && prefs.text.len() >= TEXT_MAX;
                r
            })
            .collect(),
            P::VnMarket => ["VCB", "FPT", "HPG", "VHM", "VNM", "SSI"]
                .iter()
                .map(|symbol| check(symbol, prefs.vn_watchlist.contains(&symbol.to_string())))
                .collect(),
            P::NewsSources => {
                let mut rows = prefs
                    .rss_feeds
                    .iter()
                    .map(|feed| check(&feed.title, feed.enabled))
                    .collect::<Vec<_>>();
                rows.extend(prefs.rss_feeds.iter().map(|feed| {
                    let group = match feed.group {
                        crate::widgets_vn::rss::FeedGroup::News => "News",
                        crate::widgets_vn::rss::FeedGroup::Football => "Football",
                    };
                    row(
                        format!("Group · {}", feed.title),
                        Some(group.into()),
                        true,
                        false,
                    )
                }));
                let custom_feeds: Vec<_> = prefs
                    .rss_feeds
                    .iter()
                    .filter(|feed| feed.id.starts_with("custom-rss-"))
                    .collect();
                rows.extend(
                    custom_feeds
                        .iter()
                        .map(|feed| row(format!("Edit {}", feed.title), None, true, false)),
                );
                rows.extend(
                    custom_feeds
                        .iter()
                        .map(|feed| row(format!("Remove {}", feed.title), None, false, false)),
                );
                rows.push(row("Add RSS feed URL", None, true, false));
                rows.push(row("Add RSS feed with phone QR", None, true, false));
                rows
            }
            P::NewsQr => vec![row("Close phone link", None, false, false)],
            P::Crypto => vec![
                row("Exchange", Some(prefs.exchange.short().into()), true, false),
                row("Coins", Some(prefs.coins.join(", ")), true, false),
                row("Main coin", Some(prefs.main_coin.clone()), true, false),
                row("Quote currency", Some(prefs.quote.clone()), true, false),
                row(
                    "Change period",
                    Some(prefs.period.long().into()),
                    true,
                    false,
                ),
                row(
                    "Refresh",
                    Some(refresh_label(prefs.refresh_seconds)),
                    true,
                    false,
                ),
            ],
            P::Exchange => Exchange::ALL
                .iter()
                .map(|e| check(e.title(), prefs.exchange == *e))
                .collect(),
            P::Coins => COINS
                .iter()
                .map(|c| {
                    check(
                        &format!("{}  ·  {}", c.0, c.1),
                        prefs.coins.iter().any(|s| s == c.0),
                    )
                })
                .collect(),
            P::MainCoin => prefs
                .coins
                .iter()
                .map(|s| check(s, prefs.main_coin == *s))
                .collect(),
            P::Quote => QUOTES.iter().map(|q| check(q, prefs.quote == *q)).collect(),
            P::Period => Period::ALL
                .iter()
                .map(|p| check(p.long(), prefs.period == *p))
                .collect(),
            P::Refresh => REFRESH_CHOICES
                .iter()
                .map(|s| check(&refresh_label(*s), prefs.refresh_seconds == *s))
                .collect(),
            P::Hdmi => vec![
                row(
                    "Input on M widget",
                    Some(
                        hdmi_inputs(self)
                            .first()
                            .map_or("None".to_owned(), |i| input_name(self, i)),
                    ),
                    true,
                    false,
                ),
                row(
                    "Hide inputs without signal",
                    Some(
                        if prefs.hdmi_hide_no_signal {
                            "On"
                        } else {
                            "Off"
                        }
                        .into(),
                    ),
                    false,
                    false,
                ),
                row(
                    "Names and logos",
                    Some("In Settings › Inputs".into()),
                    true,
                    false,
                ),
            ],
            P::HdmiInput => {
                let mut rows = vec![check("First connected", prefs.hdmi_input.is_empty())];
                rows.extend(
                    self.inventory
                        .inputs
                        .iter()
                        .map(|i| check(&input_name(self, i), prefs.hdmi_input == i.id)),
                );
                rows
            }
            P::Smart => vec![
                row(
                    "Camera",
                    Some(smart_camera(self).map_or("None".to_owned(), |e| e.name.clone())),
                    true,
                    false,
                ),
                row(
                    "Devices (S and L widgets)",
                    Some(if prefs.smart_devices.is_empty() {
                        "Recommended".to_owned()
                    } else {
                        format!("{} selected", prefs.smart_devices.len())
                    }),
                    true,
                    false,
                ),
                row(
                    "Text widget shows",
                    Some(smart_sensor(self).map_or("Lights only".to_owned(), |e| e.name.clone())),
                    true,
                    false,
                ),
                row(
                    "Home Assistant",
                    Some(
                        if self.ha_online {
                            "Connected"
                        } else {
                            "Offline"
                        }
                        .into(),
                    ),
                    true,
                    false,
                ),
            ],
            P::SmartCamera => {
                let mut rows = vec![check("First camera", prefs.smart_camera.is_empty())];
                rows.extend(
                    self.ha_tab(1)
                        .iter()
                        .map(|e| check(&e.name, prefs.smart_camera == e.id)),
                );
                rows
            }
            P::SmartDevices => {
                let mut rows = vec![check("Recommended", prefs.smart_devices.is_empty())];
                rows.extend(
                    self.ha_listed(0)
                        .into_iter()
                        .filter(|e| e.actionable() || e.domain == "lock" || e.domain == "sensor")
                        .map(|e| {
                            let on = prefs.smart_devices.contains(&e.id);
                            let mut r = check(&e.name, on);
                            r.dim = !on && prefs.smart_devices.len() >= 4;
                            r
                        }),
                );
                rows
            }
            P::SmartSensor => {
                let mut rows = vec![check("Lights only", prefs.smart_sensor.is_empty())];
                rows.extend(
                    text_candidates(self)
                        .into_iter()
                        .map(|e| check(&e.name, prefs.smart_sensor == e.id)),
                );
                rows
            }
        }
    }

    fn widget_settings_direction(
        &mut self,
        page: SettingsPage,
        direction: Direction,
        controls: &[Control],
    ) -> Vec<Effect> {
        let n = self.widget_settings_rows(page).len();
        let sizes = page == SettingsPage::Add;
        let next = match (&self.focus, direction) {
            (Target::SettingsBack, Direction::Right | Direction::Down) => {
                Some(Target::WidgetRow(0))
            }
            (Target::SettingsBack, Direction::Up) => Some(Target::Nav(self.settings_nav_index())),
            (Target::SettingsBack, _) => None,
            (Target::WidgetRow(_), Direction::Left) | (Target::WidgetSize(0), Direction::Left) => {
                Some(Target::SettingsBack)
            }
            (Target::WidgetRow(0), Direction::Up) => Some(Target::SettingsBack),
            (Target::WidgetRow(i), Direction::Up) if sizes && *i + 1 == n => {
                Some(Target::WidgetSize(
                    Size::ALL
                        .iter()
                        .position(|s| *s == self.widget_add.1)
                        .unwrap_or(0),
                ))
            }
            (Target::WidgetRow(i), Direction::Up) => Some(Target::WidgetRow(i - 1)),
            (Target::WidgetRow(i), Direction::Down) if sizes && *i + 2 == n => {
                Some(Target::WidgetSize(
                    Size::ALL
                        .iter()
                        .position(|s| *s == self.widget_add.1)
                        .unwrap_or(0),
                ))
            }
            (Target::WidgetRow(i), Direction::Down) => {
                Some(Target::WidgetRow((i + 1).min(n.saturating_sub(1))))
            }
            (Target::WidgetRow(_), Direction::Right) => {
                return self.widget_activate().unwrap_or_default();
            }
            (Target::WidgetSize(_), Direction::Up) => Some(Target::WidgetRow(n.saturating_sub(2))),
            (Target::WidgetSize(_), Direction::Down) => {
                Some(Target::WidgetRow(n.saturating_sub(1)))
            }
            (Target::WidgetSize(k), Direction::Left) => Some(Target::WidgetSize(k - 1)),
            (Target::WidgetSize(k), Direction::Right) => Some(Target::WidgetSize((k + 1).min(3))),
            (Target::Nav(_), Direction::Down) => Some(Target::WidgetRow(0)),
            _ => None,
        };
        if let Some(next) = next {
            self.focus(next, controls);
        }
        vec![]
    }

    fn widget_settings_row(&mut self, page: SettingsPage, i: usize) -> Vec<Effect> {
        use SettingsPage as P;
        let push = |s: &mut Self, p: SettingsPage, row: usize| {
            s.settings_push(SettingsLevel::Widgets(p), Target::WidgetRow(row));
            vec![]
        };
        let prefs = &mut self.preferences.widgets;
        match page {
            P::Root => match i {
                0 => {
                    self.widget_enter_edit();
                    vec![]
                }
                1 => push(self, P::Text, 0),
                2 => {
                    let first = Kind::ALL
                        .iter()
                        .copied()
                        .find(|k| k.sizes().iter().any(|s| self.widget_add_allowed(*k, *s)))
                        .unwrap_or(Kind::Weather);
                    let size = first
                        .sizes()
                        .iter()
                        .copied()
                        .find(|s| *s != Size::Text && self.widget_add_allowed(first, *s))
                        .unwrap_or(Size::Text);
                    self.widget_add = (first, size);
                    push(self, P::Add, 0)
                }
                3 => {
                    self.section = WEATHER_SECTION;
                    self.settings_push(SettingsLevel::Section, Target::WeatherToggle);
                    vec![]
                }
                4 => push(self, P::Crypto, 0),
                5 => push(self, P::Hdmi, 0),
                6 => push(self, P::Smart, 0),
                7 => push(self, P::VnMarket, 0),
                8 => push(self, P::NewsSources, 0),
                _ => vec![],
            },
            P::Add => {
                if let Some(kind) = Kind::ALL.get(i) {
                    self.widget_add.0 = *kind;
                    if !self.widget_add_allowed(*kind, self.widget_add.1) {
                        self.widget_add.1 = kind
                            .sizes()
                            .iter()
                            .copied()
                            .find(|s| self.widget_add_allowed(*kind, *s))
                            .unwrap_or(kind.sizes()[0]);
                    }
                    self.dirty = true;
                    return vec![];
                }
                let (kind, size) = self.widget_add;
                if !self.widget_add_allowed(kind, size) {
                    self.notify("No room: remove a widget or choose a smaller size");
                    return vec![];
                }
                let prefs = &mut self.preferences.widgets;
                if size == Size::Text {
                    if !prefs.text.contains(&kind) {
                        prefs.text.push(kind);
                    }
                } else {
                    prefs.blocks.push(Block { kind, size });
                }
                self.notify(format!("{} {} added to Home", kind.title(), size.label()));
                // Smart Home: straight to choosing what it shows.
                match (kind, size) {
                    (Kind::Smart, Size::Text) => self.settings_push(
                        SettingsLevel::Widgets(P::SmartSensor),
                        Target::WidgetRow(0),
                    ),
                    (Kind::Smart, Size::S | Size::L) => self.settings_push(
                        SettingsLevel::Widgets(P::SmartDevices),
                        Target::WidgetRow(0),
                    ),
                    (Kind::Smart, _) => self.settings_push(
                        SettingsLevel::Widgets(P::SmartCamera),
                        Target::WidgetRow(0),
                    ),
                    _ => self.settings_pop(SettingsLevel::Widgets(P::Root), Target::WidgetRow(2)),
                }
                self.widget_save()
            }
            P::Text => {
                let kind = [
                    Kind::Weather,
                    Kind::Crypto,
                    Kind::Vietnam,
                    Kind::News,
                    Kind::Smart,
                ][i.min(4)];
                if let Some(at) = prefs.text.iter().position(|k| *k == kind) {
                    prefs.text.remove(at);
                } else if prefs.text.len() < TEXT_MAX {
                    prefs.text.push(kind);
                }
                self.widget_save()
            }
            P::VnMarket => {
                let symbol = ["VCB", "FPT", "HPG", "VHM", "VNM", "SSI"][i.min(5)];
                if let Some(at) = prefs.vn_watchlist.iter().position(|saved| saved == symbol) {
                    if prefs.vn_watchlist.len() == 1 {
                        self.notify("Keep at least one stock in the watchlist");
                        return vec![];
                    }
                    prefs.vn_watchlist.remove(at);
                } else {
                    prefs.vn_watchlist.push(symbol.into());
                }
                self.widget_save()
            }
            P::NewsSources => {
                let feed_count = prefs.rss_feeds.len();
                if i < feed_count {
                    if let Some(feed) = prefs.rss_feeds.get_mut(i) {
                        feed.enabled = !feed.enabled;
                    }
                    return self.widget_save();
                }
                let group_start = feed_count;
                let edit_start = feed_count * 2;
                if (group_start..edit_start).contains(&i) {
                    if let Some(feed) = prefs.rss_feeds.get_mut(i - group_start) {
                        feed.group = match feed.group {
                            crate::widgets_vn::rss::FeedGroup::News => {
                                crate::widgets_vn::rss::FeedGroup::Football
                            }
                            crate::widgets_vn::rss::FeedGroup::Football => {
                                crate::widgets_vn::rss::FeedGroup::News
                            }
                        };
                    }
                    return self.widget_save();
                }
                let custom_ids: Vec<_> = prefs
                    .rss_feeds
                    .iter()
                    .filter(|feed| feed.id.starts_with("custom-rss-"))
                    .map(|feed| feed.id.clone())
                    .collect();
                let edit_end = edit_start + custom_ids.len();
                if (edit_start..edit_end).contains(&i) {
                    let id = custom_ids[i - edit_start].clone();
                    self.settings_push(SettingsLevel::Widgets(P::NewsQr), Target::WidgetRow(0));
                    return vec![Effect::RssLink(Some(id))];
                }
                let remove_start = edit_end;
                let remove_end = remove_start + custom_ids.len();
                if (remove_start..remove_end).contains(&i) {
                    let id = &custom_ids[i - remove_start];
                    prefs.rss_feeds.retain(|feed| &feed.id != id);
                    self.vn_data.feeds.remove(id);
                    return self.widget_save();
                }
                if i == remove_end {
                    self.rss_add_pending = true;
                    self.query.clear();
                    self.notify("Enter the HTTPS URL of an RSS or Atom feed");
                    self.open_keyboard(TextField::Apps);
                } else if i == remove_end + 1 {
                    self.settings_push(SettingsLevel::Widgets(P::NewsQr), Target::WidgetRow(0));
                    return vec![Effect::RssLink(None)];
                } else {
                    self.notify("RSS source is unavailable");
                }
                vec![]
            }
            P::NewsQr => {
                self.settings_pop(
                    SettingsLevel::Widgets(P::NewsSources),
                    Target::WidgetRow(self.rss_qr_return_row()),
                );
                vec![Effect::RssCancel]
            }
            P::Crypto => push(
                self,
                [
                    P::Exchange,
                    P::Coins,
                    P::MainCoin,
                    P::Quote,
                    P::Period,
                    P::Refresh,
                ][i.min(5)],
                0,
            ),
            P::Exchange => {
                prefs.exchange = Exchange::ALL[i.min(Exchange::ALL.len() - 1)];
                self.widget_save()
            }
            P::Coins => {
                let symbol = COINS[i.min(COINS.len() - 1)].0.to_owned();
                if let Some(at) = prefs.coins.iter().position(|s| *s == symbol) {
                    if prefs.coins.len() > 1 {
                        prefs.coins.remove(at);
                    }
                } else if prefs.coins.len() < 8 {
                    prefs.coins.push(symbol);
                }
                self.widget_save()
            }
            P::MainCoin => {
                if let Some(s) = prefs.coins.get(i) {
                    prefs.main_coin = s.clone();
                }
                self.widget_save()
            }
            P::Quote => {
                prefs.quote = QUOTES[i.min(QUOTES.len() - 1)].into();
                self.widget_save()
            }
            P::Period => {
                prefs.period = Period::ALL[i.min(3)];
                self.widget_save()
            }
            P::Refresh => {
                prefs.refresh_seconds = REFRESH_CHOICES[i.min(REFRESH_CHOICES.len() - 1)];
                self.widget_save()
            }
            P::Hdmi => match i {
                0 => push(self, P::HdmiInput, 0),
                1 => {
                    prefs.hdmi_hide_no_signal = !prefs.hdmi_hide_no_signal;
                    self.widget_save()
                }
                _ => {
                    self.section = crate::state::INPUTS_SECTION;
                    let target = self
                        .inventory
                        .inputs
                        .first()
                        .map(|input| Target::InputMode(input.id.clone()))
                        .unwrap_or(Target::Setting(3));
                    self.settings_push(SettingsLevel::Section, target);
                    vec![]
                }
            },
            P::HdmiInput => {
                prefs.hdmi_input = if i == 0 {
                    String::new()
                } else {
                    self.inventory
                        .inputs
                        .get(i - 1)
                        .map(|x| x.id.clone())
                        .unwrap_or_default()
                };
                self.widget_save()
            }
            P::Smart => match i {
                0 => push(self, P::SmartCamera, 0),
                1 => push(self, P::SmartDevices, 0),
                2 => push(self, P::SmartSensor, 0),
                _ => {
                    self.section = crate::state::SMARTHOME_SECTION;
                    let target = if self.preferences.smart_home.server_url.is_empty() {
                        Target::SmartConnect
                    } else {
                        Target::SmartShowTab
                    };
                    self.settings_push(SettingsLevel::Section, target);
                    vec![]
                }
            },
            P::SmartCamera => {
                let id = if i == 0 {
                    String::new()
                } else {
                    self.ha_tab(1)
                        .get(i - 1)
                        .map(|e| e.id.clone())
                        .unwrap_or_default()
                };
                self.preferences.widgets.smart_camera = id;
                self.widget_save()
            }
            P::SmartDevices => {
                if i == 0 {
                    self.preferences.widgets.smart_devices.clear();
                    return self.widget_save();
                }
                let id = self
                    .ha_listed(0)
                    .into_iter()
                    .filter(|e| e.actionable() || e.domain == "lock" || e.domain == "sensor")
                    .nth(i - 1)
                    .map(|e| e.id.clone());
                if let Some(id) = id {
                    let list = &mut self.preferences.widgets.smart_devices;
                    if let Some(at) = list.iter().position(|x| *x == id) {
                        list.remove(at);
                    } else if list.len() < 4 {
                        list.push(id);
                    }
                }
                self.widget_save()
            }
            P::SmartSensor => {
                let id = if i == 0 {
                    String::new()
                } else {
                    text_candidates(self)
                        .get(i - 1)
                        .map(|e| e.id.clone())
                        .unwrap_or_default()
                };
                self.preferences.widgets.smart_sensor = id;
                self.widget_save()
            }
        }
    }
}

pub fn refresh_label(seconds: u32) -> String {
    match seconds {
        s if s < 60 => format!("Every {s} s"),
        60 => "Every minute".into(),
        s => format!("Every {} minutes", s / 60),
    }
}
